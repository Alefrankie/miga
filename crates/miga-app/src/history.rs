//! What each analysed folder held the last time, to show what has grown since.
//!
//! Two files per folder in `historial`: the sizes of the latest day and those of the time
//! before. Analysing again on the same day keeps comparing with the time before.

use crate::store;
use chrono::{DateTime, Local, TimeDelta};
use miga_model::{Map, NodeId, rules::fold};
use std::{collections::HashMap, fmt::Write, fs, path::PathBuf};

/// Smaller files and folders are not remembered: they explain nothing and a disk has
/// hundreds of thousands.
const FLOOR: u64 = 1 << 20;

/// The sizes of an earlier analysis, on the nodes of the current one.
pub struct Before {
    pub when: DateTime<Local>,
    sizes: HashMap<NodeId, u64>,
}

impl Before {
    /// How much `id` grew, or shrank when negative.
    pub fn change(&self, map: &Map, id: NodeId) -> i64 {
        let now = map.nodes[id].bytes;
        match self.sizes.get(&id) {
            Some(&before) => now as i64 - before as i64,
            None if now < FLOOR => 0,
            None => now as i64,
        }
    }

    /// What explains the growth of `folder`, largest first: inside a folder that grew because
    /// of one thing, that thing.
    pub fn grown(&self, map: &Map, folder: NodeId) -> Vec<(NodeId, u64)> {
        let mut out = vec![];
        let mut stack: Vec<NodeId> = map.kids(folder).collect();
        while let Some(id) = stack.pop() {
            let grew = self.change(map, id);
            if grew < FLOOR as i64 {
                continue;
            }
            match map.kids(id).find(|&k| self.change(map, k) * 5 >= grew * 4) {
                Some(cause) => stack.push(cause),
                None => out.push((id, grew as u64)),
            }
        }
        out.sort_by_key(|&(id, grew)| (std::cmp::Reverse(grew), id));
        out
    }
}

/// `historial\{hash of the folder}`, without the ending.
fn files(root: &str) -> Option<(PathBuf, String)> {
    let hash = fold(root).bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    Some((store::dir()?.join("historial"), format!("{hash:016x}")))
}

/// The analysis as text: its date, then `bytes<tab>path inside the folder` per line.
fn write(map: &Map, when: DateTime<Local>) -> String {
    let mut text = when.to_rfc3339();
    let mut stack: Vec<(NodeId, String)> = map.root_id.map(|r| (r, String::new())).into_iter().collect();
    while let Some((id, path)) = stack.pop() {
        let _ = write!(text, "\n{}\t{path}", map.nodes[id].bytes);
        for kid in map.kids(id).filter(|&k| map.nodes[k].bytes >= FLOOR) {
            let name = &map.nodes[kid].name;
            stack.push((kid, if path.is_empty() { name.to_string() } else { format!("{path}\\{name}") }));
        }
    }
    text
}

fn date(text: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(text.lines().next()?).ok().map(Into::into)
}

/// Finds in `map` what `text` remembers. What is gone since is left out.
fn read(text: &str, map: &Map) -> Option<Before> {
    let when = date(text)?;
    let root = map.root.trim_end_matches('\\');
    let sizes = text
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (bytes, path) = line.split_once('\t')?;
            let id = if path.is_empty() { map.root_id? } else { map.get(&format!("{root}\\{path}"))? };
            Some((id, bytes.parse().ok()?))
        })
        .collect();
    Some(Before { when, sizes })
}

/// Remembers `map` and returns what to compare it with, if it was analysed before.
pub fn update(map: &Map) -> Option<Before> {
    let (dir, name) = files(&map.root)?;
    let (latest, previous) = (dir.join(format!("{name}.tsv")), dir.join(format!("{name}-antes.tsv")));
    let last = fs::read_to_string(&latest).ok();
    let now = Local::now();
    let same_day = last.as_deref().and_then(date).is_some_and(|d| now - d < TimeDelta::hours(12));
    if same_day {
        return read(&fs::read_to_string(&previous).ok().or(last)?, map);
    }
    if last.is_some() {
        let _ = fs::rename(&latest, &previous);
    }
    if let Err(e) = store::replace(&dir, &format!("{name}.tsv"), &write(map, now)) {
        store::log_error(&format!("historial: {e}"));
    }
    read(&last?, map)
}

/// Forgets what was remembered of every folder.
pub fn forget() {
    if let Some(dir) = store::dir() {
        let _ = fs::remove_dir_all(dir.join("historial"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use miga_model::{Context, Listing};

    fn map(files: &[(&str, u64, &str)]) -> Map {
        let mut l = Listing::default();
        l.add_text("C:\\r", false, vec![]);
        for (dir, mib, name) in files {
            l.add_text(dir, false, vec![(mib << 20, (*name).into())]);
        }
        Map::from_listing(l, "C:\\r", &Context::default(), 0, 0)
    }

    #[test]
    fn growth_points_at_its_cause() {
        let old = map(&[("C:\\r\\a", 10, "x"), ("C:\\r\\b", 50, "y")]);
        let text = write(&old, Local::now());
        let new = map(&[("C:\\r\\a", 40, "x"), ("C:\\r\\b", 20, "y"), ("C:\\r\\c", 5, "nuevo")]);
        let before = read(&text, &new).unwrap();
        let id = |p: &str| new.get(p).unwrap();
        assert_eq!(before.change(&new, id("C:\\r\\b")), -(30 << 20));
        assert_eq!(before.grown(&new, new.root_id.unwrap()), vec![(id("C:\\r\\a\\x"), 30 << 20), (id("C:\\r\\c\\nuevo"), 5 << 20)]);
    }
}
