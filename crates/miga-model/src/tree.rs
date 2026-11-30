//! Building the tree and the protection/review rules.

use crate::rules::{self, fold, parent, same};
use std::collections::{HashMap, HashSet};

/// Index of a node in [`Map::nodes`].
pub type NodeId = usize;

/// One file or folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Node {
    pub path: String,
    pub name: String,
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
    /// Name of the installed application that owns this path.
    pub installation: Option<String>,
    pub library: bool,
    pub has_managed: bool,
    pub has_protected: bool,
    pub has_review: bool,
    /// Where the original would be when this file is named like a copy.
    pub copy_path: Option<String>,
    /// The original exists and is byte-identical.
    pub copy_verified: bool,
    /// This file is the original of a verified copy, so it is kept.
    pub kept_original: bool,
    /// Duplicate group id from the scanner (`<size>-<n>`).
    pub group: Option<String>,
    /// Top folder of a Chromium/Electron cache inside AppData.
    pub app_cache: bool,
    pub children: Vec<NodeId>,
}

/// The whole tree plus the duplicate groups and scan counters.
#[derive(Debug, Default)]
pub struct Map {
    pub nodes: Vec<Node>,
    index: HashMap<String, NodeId>,
    /// Members of each duplicate group, in the order the scanner reported them.
    pub copies: HashMap<String, Vec<String>>,
    pub warnings: String,
    pub links: String,
    pub root: String,
}

impl Map {
    /// Node for `path`, compared case-insensitively.
    pub fn get(&self, path: &str) -> Option<NodeId> {
        self.index.get(&fold(path)).copied()
    }

    fn parent_of(&self, id: NodeId) -> Option<NodeId> {
        parent(&self.nodes[id].path).and_then(|p| self.get(p))
    }

    /// Deepest paths first, so children are handled before their parents.
    fn by_depth(&self) -> Vec<NodeId> {
        let mut ids: Vec<NodeId> = (0..self.nodes.len()).collect();
        ids.sort_by_key(|&i| std::cmp::Reverse(self.nodes[i].path.encode_utf16().count()));
        ids
    }

    fn insert(&mut self, node: Node) {
        let key = fold(&node.path);
        if let Some(&id) = self.index.get(&key) {
            self.nodes[id] = node;
        } else {
            self.index.insert(key, self.nodes.len());
            self.nodes.push(node);
        }
    }

    /// Builds the tree from the scanner's `--map` output.
    ///
    /// `installed` maps install folders to application names; `managed_roots` are folders
    /// Windows or installers own (Windows, Program Files, ProgramData, AppData).
    pub fn build(text: &str, root: &str, installed: &HashMap<String, String>, managed_roots: &[String]) -> Map {
        let mut map = Map { warnings: "0".into(), links: "0".into(), root: root.into(), ..Map::default() };
        for raw in text.split('\n') {
            let f: Vec<&str> = raw.trim_end_matches('\r').splitn(3, '\t').collect();
            let [kind, value, path] = f[..] else { continue };
            match kind {
                "D" | "F" => {
                    let dir = kind == "D";
                    map.insert(Node {
                        path: path.into(),
                        name: rules::name(path).into(),
                        dir,
                        bytes: if dir { 0 } else { value.parse().unwrap_or(0) },
                        cargo: dir && value == "1",
                        ..Node::default()
                    });
                }
                "C" => {
                    if let Some(id) = map.get(path) {
                        map.nodes[id].group = Some(value.into());
                    }
                    map.copies.entry(value.into()).or_default().push(path.into());
                }
                "S" => {
                    map.warnings = value.into();
                    map.links = path.into();
                }
                _ => {}
            }
        }
        let order = map.by_depth();
        for &id in &order {
            if same(&map.nodes[id].path, root) {
                continue;
            }
            let Some(p) = map.parent_of(id) else { continue };
            map.nodes[p].children.push(id);
            map.nodes[p].bytes += map.nodes[id].bytes;
        }
        map.classify(&order, installed, managed_roots);
        for &id in &order {
            map.check_copy(id, false);
        }
        map.mark_app_caches();
        map
    }

    fn classify(&mut self, order: &[NodeId], installed: &HashMap<String, String>, managed_roots: &[String]) {
        let installs: HashMap<String, &String> = installed.iter().map(|(k, v)| (fold(k), v)).collect();
        let bases: Vec<String> =
            managed_roots.iter().filter(|m| !m.is_empty()).map(|m| fold(&format!("{}\\", m.trim_end_matches('\\')))).collect();
        let mut owners: HashMap<String, Option<String>> = HashMap::new();
        for &id in order {
            if !self.nodes[id].dir {
                let cargo = self.parent_of(id).is_some_and(|p| self.nodes[p].cargo);
                self.nodes[id].cargo = cargo;
            }
            let path = self.nodes[id].path.clone();
            let installation = owner(&path, &installs, &mut owners);
            let folded = fold(&path);
            let under_base = bases.iter().any(|b| format!("{folded}\\") == *b || folded.starts_with(b.as_str()));
            let parent_cargo = self.parent_of(id).map(|p| self.nodes[p].cargo);
            let n = &mut self.nodes[id];
            n.installation = installation;
            n.managed = under_base || n.installation.is_some();
            n.library = !n.dir && rules::is_library(&n.name);
            n.protected = n.managed || (!n.dir && rules::is_driver(&n.name));
            if !n.dir && !n.cargo && !n.protected {
                if rules::is_package(&n.name) {
                    n.installer = Some("Paquete");
                } else if rules::extension(&n.name).eq_ignore_ascii_case(".exe") && rules::installer_name(&n.name) {
                    n.installer = Some("Posible");
                }
            }
            if n.dir && n.cargo {
                n.build_root = same(&n.path, &self.root) || parent_cargo != Some(true);
            }
        }
    }

    /// Marks `id` as a verified copy when its original is in the same duplicate group.
    fn check_copy(&mut self, id: NodeId, need_group: bool) {
        let n = &self.nodes[id];
        if n.dir || !n.name.contains(' ') || (need_group && n.group.is_none()) {
            return;
        }
        let copy = rules::original_copy_path(&n.path);
        self.nodes[id].copy_path = copy.clone();
        let (Some(copy), Some(group)) = (copy, self.nodes[id].group.clone()) else { return };
        if let Some(original) = self.get(&copy)
            && self.nodes[original].group.as_deref() == Some(group.as_str())
        {
            self.nodes[id].copy_verified = true;
            self.nodes[original].kept_original = true;
        }
    }

    /// Cache folders under AppData stop being managed so Miga can offer them for review.
    fn mark_app_caches(&mut self) {
        for id in 0..self.nodes.len() {
            let n = &self.nodes[id];
            if !n.dir || n.installation.is_some() || !rules::is_cache_name(&n.name) || !fold(&n.path).contains("\\APPDATA\\") {
                continue;
            }
            // A cache folder nested in another cache is covered by the outer one.
            if self.parent_of(id).is_some_and(|p| self.nodes[p].app_cache) {
                continue;
            }
            self.nodes[id].app_cache = true;
            let mut stack = vec![id];
            while let Some(item) = stack.pop() {
                let it = &mut self.nodes[item];
                it.managed = false;
                it.protected = !it.dir && rules::is_driver(&it.name);
                if item != id {
                    it.app_cache = false;
                }
                stack.extend(it.children.iter().copied());
            }
        }
    }

    /// Applies duplicate groups that arrive after the map (`C` lines from `--dups`).
    /// Returns how many files joined a group.
    pub fn apply_duplicates(&mut self, text: &str) -> usize {
        let mut found = 0;
        for raw in text.split('\n') {
            let f: Vec<&str> = raw.trim_end_matches('\r').splitn(3, '\t').collect();
            let ["C", group, path] = f[..] else { continue };
            let Some(id) = self.get(path) else { continue };
            self.nodes[id].group = Some(group.into());
            self.copies.entry(group.into()).or_default().push(path.into());
            found += 1;
        }
        if found > 0 {
            for id in 0..self.nodes.len() {
                self.check_copy(id, true);
            }
        }
        found
    }

    /// Number of files inside `id`, or 1 for a file.
    pub fn count_files(&self, id: NodeId) -> u64 {
        let mut count = 0;
        let mut stack = vec![id];
        while let Some(item) = stack.pop() {
            let n = &self.nodes[item];
            if n.dir {
                stack.extend(n.children.iter().copied());
            } else {
                count += 1;
            }
        }
        count
    }

    /// True when `id` itself is worth reviewing, as the map shows right after a scan.
    /// `safe` holds paths (case-folded with [`fold`]) the user already marked as kept.
    pub fn review(&self, id: NodeId, safe: &HashSet<String>) -> bool {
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
        if safe.contains(&fold(&n.path)) {
            return false;
        }
        n.build_root || n.app_cache || n.installer.is_some() || n.library || n.has_review
    }

    /// Carries protected, managed and review flags up to every ancestor.
    pub fn propagate(&mut self, safe: &HashSet<String>) {
        for id in self.by_depth() {
            if same(&self.nodes[id].path, &self.root) {
                continue;
            }
            let Some(p) = self.parent_of(id) else { continue };
            let review = self.review(id, safe);
            let n = &self.nodes[id];
            let (prot, managed) = (n.protected || n.has_protected, n.managed || n.has_managed);
            let parent = &mut self.nodes[p];
            parent.has_protected |= prot;
            parent.has_managed |= managed;
            parent.has_review |= review;
        }
    }
}

/// Installed application that owns `path` or one of its parents, memoised per folder.
fn owner(path: &str, installs: &HashMap<String, &String>, memo: &mut HashMap<String, Option<String>>) -> Option<String> {
    let mut chain = vec![];
    let mut current = Some(path);
    let found = loop {
        let Some(p) = current else { break None };
        let key = fold(p);
        if let Some(known) = memo.get(&key) {
            break known.clone();
        }
        if let Some(name) = installs.get(&key) {
            chain.push(key);
            break Some((*name).clone());
        }
        chain.push(key);
        current = parent(p);
    };
    for key in chain {
        memo.insert(key, found.clone());
    }
    found
}

#[cfg(test)]
mod tests;
