//! What the map says about each node: keep, review, or safe after confirmation.

use miga_model::{Map, Node, rules::fold};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Safe,
    Review,
    Keep,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Safe => "Seguro tras confirmar",
            State::Review => "Revisar",
            State::Keep => "Conservar",
        }
    }
}

/// The user's decisions and what Windows has in use. Filled in by later phases
/// (confirmations, Windows usage); empty means nothing is confirmed or in use.
#[derive(Default)]
pub struct Decisions {
    /// Folded path → confirmation: `None` for a plain confirmation, or the path it depends on
    /// (the original of a copy, the kept copy of a duplicate group).
    pub confirmed: HashMap<String, Option<String>>,
    /// Duplicate group → path the user keeps.
    pub keep: HashMap<String, String>,
    /// Folded path → file stamp confirmed for that file.
    pub files: HashMap<String, String>,
    /// Current stamps of nodes, by folded path.
    pub stamps: HashMap<String, String>,
    /// Folded paths Windows has in use.
    pub usage: HashSet<String>,
}

/// `mapState` from ui_spec.md, first match wins.
pub fn map_state(node: &Node, d: &Decisions) -> State {
    let key = fold(&node.path);
    if node.protected || node.has_managed || d.usage.contains(&key) || node.kept_original {
        return State::Keep;
    }
    if let Some(copy) = &node.copy_path {
        if !node.copy_verified {
            return State::Keep;
        }
        let confirmed = matches!(d.confirmed.get(&key), Some(Some(p)) if p.eq_ignore_ascii_case(copy));
        return if confirmed { State::Safe } else { State::Review };
    }
    if let Some(group) = &node.group {
        let kept = d.keep.get(group);
        return match kept {
            Some(k) if k.eq_ignore_ascii_case(&node.path) => State::Keep,
            Some(k) if matches!(d.confirmed.get(&key), Some(Some(p)) if p.eq_ignore_ascii_case(k)) => State::Safe,
            _ => State::Review,
        };
    }
    if let (Some(stamp), Some(saved)) = (d.stamps.get(&key), d.files.get(&key))
        && stamp == saved
    {
        return State::Safe;
    }
    if d.confirmed.contains_key(&key) {
        return State::Safe;
    }
    if node.build_root || node.app_cache || node.installer.is_some() || node.library || node.has_review {
        return State::Review;
    }
    State::Keep
}

/// Children of `id` with bytes, largest first.
pub fn items(map: &Map, id: usize) -> Vec<usize> {
    let mut kids: Vec<usize> = map.nodes[id].children.iter().copied().filter(|&c| map.nodes[c].bytes > 0).collect();
    kids.sort_by(|&a, &b| map.nodes[b].bytes.cmp(&map.nodes[a].bytes).then_with(|| map.nodes[a].name.cmp(&map.nodes[b].name)));
    kids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(f: impl FnOnce(&mut Node)) -> Node {
        let mut n = Node { path: "C:\\r\\x".into(), name: "x".into(), ..Node::default() };
        f(&mut n);
        n
    }

    #[test]
    fn rules_in_order() {
        let d = Decisions::default();
        assert_eq!(map_state(&node(|_| {}), &d), State::Keep);
        assert_eq!(map_state(&node(|n| n.library = true), &d), State::Review);
        assert_eq!(map_state(&node(|n| (n.library, n.protected) = (true, true)), &d), State::Keep);
        assert_eq!(map_state(&node(|n| n.copy_path = Some("C:\\r\\o".into())), &d), State::Keep);
        assert_eq!(map_state(&node(|n| (n.copy_path, n.copy_verified) = (Some("o".into()), true)), &d), State::Review);
        assert_eq!(map_state(&node(|n| n.group = Some("1-0".into())), &d), State::Review);
        let mut d = Decisions::default();
        d.confirmed.insert(fold("C:\\r\\x"), None);
        assert_eq!(map_state(&node(|_| {}), &d), State::Safe);
    }
}
