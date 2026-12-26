//! The tree: nodes, lookups by path, duplicate groups and review propagation.
//!
//! Each node keeps only its name and its parent; full paths are rebuilt on demand with
//! [`Map::path`]. Lookups by path walk down from the root through a child index keyed by
//! the parent and a hash of the case-folded name.

use crate::rules::{self, fold};
use std::{
    collections::{HashMap, HashSet},
    hash::{BuildHasherDefault, DefaultHasher, Hasher},
    path::PathBuf,
};

/// Index of a node in [`Map::nodes`].
pub type NodeId = usize;

/// One file or folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Node {
    pub name: Box<str>,
    /// `None` only for the scanned root.
    pub parent: Option<u32>,
    pub dir: bool,
    /// File size, or the sum of everything inside a folder.
    pub bytes: u64,
    /// Inside a Cargo build folder.
    pub cargo: bool,
    /// Top folder of a Cargo build.
    pub build_root: bool,
    /// `Paquete` for installer packages, `Posible` for executables named like installers.
    pub installer: Option<&'static str>,
    pub protected: bool,
    /// Under a Windows or program folder, or inside an installed application.
    pub managed: bool,
    /// Installed application that owns this path, as an index into [`Map::installations`].
    pub installation: Option<u32>,
    pub library: bool,
    pub has_managed: bool,
    pub has_protected: bool,
    pub has_review: bool,
    /// Where the original would be when this file is named like a copy.
    pub copy_path: Option<Box<str>>,
    /// The original exists and is byte-identical.
    pub copy_verified: bool,
    /// This file is the original of a verified copy, so it is kept.
    pub kept_original: bool,
    /// Duplicate group, as an index into [`Map::groups`].
    pub group: Option<u32>,
    /// Top folder of a Chromium/Electron cache inside AppData.
    pub app_cache: bool,
    /// Day it last changed, counted from 1970; for a folder, its most recent file. 0 when unknown.
    pub modified: u16,
    pub children: Vec<u32>,
}

/// The whole tree plus the duplicate groups and scan counters.
#[derive(Debug, Default)]
pub struct Map {
    pub nodes: Vec<Node>,
    /// (parent, hash of folded name) → child.
    pub(crate) index: HashMap<(u32, u64), u32, BuildHasherDefault<Mixed>>,
    /// Duplicate groups: members of each, in the order the scanner reported them.
    pub groups: Vec<Vec<NodeId>>,
    /// Names of installed applications that own nodes.
    pub installations: Vec<String>,
    /// Entries that could not be read.
    pub warnings: u64,
    /// Links and reparse points skipped.
    pub links: u64,
    /// Full path of the scanned folder, as given.
    pub root: String,
    pub root_id: Option<NodeId>,
}

pub(crate) fn name_key(parent: u32, name: &str) -> (u32, u64) {
    let mut h = DefaultHasher::new();
    let mut buffer = [0; 64];
    match buffer.get_mut(..name.len()) {
        // Most names: folded without allocating.
        Some(folded) if name.is_ascii() => {
            folded.copy_from_slice(name.as_bytes());
            folded.make_ascii_uppercase();
            h.write(folded);
        }
        _ => h.write(fold(name).as_bytes()),
    }
    (parent, h.finish())
}

/// Hasher for [`name_key`]s, whose second half is a hash already.
#[derive(Default)]
pub(crate) struct Mixed(u64);

impl Hasher for Mixed {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.write_u64(b.into()));
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(n.into());
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
}

/// `a` + `\` + `b`, without doubling the separator after a drive root.
pub(crate) fn join(a: &str, b: &str) -> String {
    if a.ends_with('\\') { format!("{a}{b}") } else { format!("{a}\\{b}") }
}

impl Map {
    /// Full path of `id`.
    pub fn path(&self, id: NodeId) -> String {
        let mut names = vec![];
        let mut cur = id;
        while let Some(p) = self.nodes[cur].parent {
            names.push(&*self.nodes[cur].name);
            cur = p as usize;
        }
        names.iter().rev().fold(self.root.clone(), |acc, n| join(&acc, n))
    }

    /// Parent of `id`, if it is not the root.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].parent.map(|p| p as usize)
    }

    /// Child of `parent` called `name`, compared case-insensitively.
    pub fn child(&self, parent: NodeId, name: &str) -> Option<NodeId> {
        let hit = self.index.get(&name_key(parent as u32, name)).map(|&c| c as usize);
        match hit {
            Some(c) if rules::same(&self.nodes[c].name, name) => Some(c),
            // Hash collision: fall back to scanning the children.
            Some(_) => self.nodes[parent].children.iter().map(|&c| c as usize).find(|&c| rules::same(&self.nodes[c].name, name)),
            None => None,
        }
    }

    /// Node for a full `path`, compared case-insensitively.
    pub fn get(&self, path: &str) -> Option<NodeId> {
        let root = self.root_id?;
        let rest = strip_prefix_ci(path, &self.root)?;
        // "C:\dev2" is not inside "C:\dev": after the root comes a separator or nothing.
        let rest = if self.root.ends_with('\\') || rest.is_empty() { rest } else { rest.strip_prefix('\\')? };
        rest.split('\\').filter(|s| !s.is_empty()).try_fold(root, |id, name| self.child(id, name))
    }

    /// Children of `id` as indexes.
    pub fn kids(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.nodes[id].children.iter().map(|&c| c as usize)
    }

    /// Name of the installed application owning `id`.
    pub fn installation(&self, id: NodeId) -> Option<&str> {
        self.nodes[id].installation.map(|i| self.installations[i as usize].as_str())
    }

    /// Applies verified duplicate groups (largest size first, as the scanner returns them).
    /// Returns how many files joined a group.
    pub fn apply_duplicates(&mut self, groups: &[(u64, Vec<Vec<PathBuf>>)]) -> usize {
        let mut found = 0;
        for (_, gs) in groups {
            for g in gs {
                let members: Vec<NodeId> = g.iter().filter_map(|p| self.get(&p.display().to_string())).collect();
                if members.is_empty() {
                    continue;
                }
                let index = self.groups.len() as u32;
                for &m in &members {
                    self.nodes[m].group = Some(index);
                }
                found += members.len();
                self.groups.push(members);
            }
        }
        if found > 0 {
            for id in 0..self.nodes.len() {
                self.check_copy(id, true);
            }
        }
        found
    }

    /// Marks `id` as a verified copy when its original is in the same duplicate group.
    pub(crate) fn check_copy(&mut self, id: NodeId, need_group: bool) {
        let n = &self.nodes[id];
        if n.dir || (need_group && n.group.is_none()) || !rules::maybe_copy(&n.name) {
            return;
        }
        let Some(parent) = n.parent else { return };
        let copy = rules::original_copy_path(&self.path(id));
        self.nodes[id].copy_path = copy.as_deref().map(Box::from);
        let (Some(copy), Some(group)) = (copy, self.nodes[id].group) else { return };
        if let Some(original) = self.child(parent as usize, rules::name(&copy))
            && self.nodes[original].group == Some(group)
        {
            self.nodes[id].copy_verified = true;
            self.nodes[original].kept_original = true;
        }
    }

    /// Detaches `id` and everything inside it after it left the disk: its size comes off
    /// every ancestor and its files leave their duplicate groups. Returns the detached ids.
    /// Detached nodes stay in [`Map::nodes`] but nothing reachable refers to them.
    pub fn remove(&mut self, id: NodeId) -> Vec<NodeId> {
        let Some(parent) = self.parent(id) else { return vec![] };
        let bytes = self.nodes[id].bytes;
        let mut up = Some(parent);
        while let Some(a) = up {
            self.nodes[a].bytes -= bytes;
            up = self.parent(a);
        }
        let key = name_key(parent as u32, &self.nodes[id].name);
        if self.index.get(&key) == Some(&(id as u32)) {
            self.index.remove(&key);
        }
        self.nodes[parent].children.retain(|&c| c as usize != id);
        let mut gone = vec![];
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            gone.push(n);
            stack.extend(self.kids(n));
        }
        let set: HashSet<NodeId> = gone.iter().copied().collect();
        for g in &mut self.groups {
            g.retain(|m| !set.contains(m));
        }
        self.nodes[id].parent = None;
        gone
    }

    /// Number of files inside `id`, or 1 for a file.
    pub fn count_files(&self, id: NodeId) -> u64 {
        let mut count = 0;
        let mut stack = vec![id];
        while let Some(item) = stack.pop() {
            if self.nodes[item].dir {
                stack.extend(self.kids(item));
            } else {
                count += 1;
            }
        }
        count
    }

    /// True when `id` itself is worth reviewing, as the map shows right after a scan.
    /// `safe` holds nodes the user already confirmed as files they can do without.
    pub fn review(&self, id: NodeId, safe: &HashSet<NodeId>) -> bool {
        let n = &self.nodes[id];
        if n.protected || n.has_managed || n.kept_original {
            return false;
        }
        if n.copy_path.is_some() {
            return n.copy_verified;
        }
        if n.group.is_some() {
            return true;
        }
        if safe.contains(&id) {
            return false;
        }
        n.build_root || n.app_cache || n.installer.is_some() || n.library || n.has_review
    }

    /// Carries protected, managed and review flags up to every ancestor.
    pub fn propagate(&mut self, safe: &HashSet<NodeId>) {
        for n in &mut self.nodes {
            (n.has_protected, n.has_managed, n.has_review) = (false, false, false);
        }
        for id in self.post_order() {
            let Some(p) = self.parent(id) else { continue };
            let review = self.review(id, safe);
            let n = &self.nodes[id];
            let (prot, managed) = (n.protected || n.has_protected, n.managed || n.has_managed);
            let parent = &mut self.nodes[p];
            parent.has_protected |= prot;
            parent.has_managed |= managed;
            parent.has_review |= review;
        }
    }

    /// Every node reachable from the root, children before their parent.
    pub fn post_order_ids(&self) -> Vec<NodeId> {
        self.post_order()
    }

    pub(crate) fn post_order(&self) -> Vec<NodeId> {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut stack: Vec<(NodeId, bool)> = self.root_id.map(|r| (r, false)).into_iter().collect();
        while let Some((id, done)) = stack.pop() {
            if done {
                out.push(id);
            } else {
                stack.push((id, true));
                stack.extend(self.kids(id).map(|c| (c, false)));
            }
        }
        out
    }
}

/// `s` without a case-insensitive `prefix`.
fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    rules::same(head, prefix).then(|| &s[prefix.len()..])
}

#[cfg(test)]
mod tests;
