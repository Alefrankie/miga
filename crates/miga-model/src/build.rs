//! Building the tree from what the scanner read, and the protection rules.

use crate::{
    rules::{self, fold},
    tree::{Map, Node, NodeId, join, name_key},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

/// Folders as the scanner read them: each with its Cargo flag and its files (size, day, name).
/// Only folder paths are kept whole; files keep just their name.
#[derive(Default)]
pub struct Listing {
    dirs: Vec<Folder>,
}

/// A folder's path, its Cargo flag and its files as (size, day it changed, name).
pub type Folder = (String, bool, Vec<(u64, u16, Box<str>)>);

impl Listing {
    /// Adds one folder read by the scanner (see `miga_scan::Sink::directory`).
    pub fn add(&mut self, dir: &Path, cargo: bool, files: &[(u64, PathBuf)], days: &[u16]) {
        let days = days.iter().copied().chain(std::iter::repeat(0));
        let files = files.iter().zip(days).map(|((n, p), day)| (*n, day, p.file_name().map_or_else(|| "".into(), |f| f.to_string_lossy().into()))).collect();
        self.dirs.push((dir.display().to_string(), cargo, files));
    }

    /// Adds a folder given as text, for tests and tools.
    pub fn add_text(&mut self, dir: &str, cargo: bool, files: Vec<(u64, Box<str>)>) {
        self.dirs.push((dir.into(), cargo, files.into_iter().map(|(n, name)| (n, 0, name)).collect()));
    }
}

/// What the build needs to know about the machine.
pub struct Context<'a> {
    /// Install folder → application name.
    pub installed: &'a HashMap<String, String>,
    /// Folders Windows or installers own.
    pub managed: &'a [String],
}

static NO_INSTALLS: std::sync::LazyLock<HashMap<String, String>> = std::sync::LazyLock::new(HashMap::new);

impl Default for Context<'_> {
    /// Nothing installed and nothing managed.
    fn default() -> Self {
        Context { installed: &NO_INSTALLS, managed: &[] }
    }
}

impl Map {
    /// Builds the tree for `root` from a walk's listing.
    pub fn from_listing(listing: Listing, root: &str, ctx: &Context<'_>, warnings: u64, links: u64) -> Map {
        let mut map = Map { root: root.into(), warnings, links, ..Map::default() };
        let mut dirs: Vec<_> = listing.dirs;
        // Parents before children: a folder's path is longer than its parent's.
        dirs.sort_by_key(|d| d.0.len());
        let total = dirs.iter().map(|d| 1 + d.2.len()).sum();
        map.nodes.reserve(total);
        map.index.reserve(total);
        let mut by_path: HashMap<String, u32> = HashMap::with_capacity(dirs.len());
        for (path, cargo, files) in dirs {
            let parent = if rules::same(&path, root) { None } else { rules::parent(&path).and_then(|p| by_path.get(&fold(p)).copied()) };
            if parent.is_none() && !rules::same(&path, root) {
                continue; // Outside the scanned folder.
            }
            let id = map.add(parent, rules::name(&path).into(), true, 0, cargo);
            if parent.is_none() {
                map.root_id = Some(id as NodeId);
            }
            by_path.insert(fold(&path), id);
            for (bytes, day, name) in files {
                let file = map.add(Some(id), name, false, bytes, false);
                map.nodes[file as usize].modified = day;
            }
        }
        drop(by_path);
        for id in map.post_order() {
            if let Some(p) = map.parent(id) {
                map.nodes[p].bytes += map.nodes[id].bytes;
                map.nodes[p].modified = map.nodes[p].modified.max(map.nodes[id].modified);
            }
        }
        map.classify(ctx);
        for id in 0..map.nodes.len() {
            map.check_copy(id, false);
        }
        map
    }

    fn add(&mut self, parent: Option<u32>, name: Box<str>, dir: bool, bytes: u64, cargo: bool) -> u32 {
        let id = self.nodes.len() as u32;
        if let Some(p) = parent {
            self.index.insert(name_key(p, &name), id);
            self.nodes[p as usize].children.push(id);
        }
        self.nodes.push(Node { name, parent, dir, bytes, cargo, children: if dir { Vec::new() } else { Vec::with_capacity(0) }, ..Node::default() });
        id
    }

    /// Ownership, protection, installers and Cargo builds, walking down from the root with
    /// each folder's case-folded path, then the AppData cache exception.
    fn classify(&mut self, ctx: &Context<'_>) {
        let Some(root) = self.root_id else { return };
        let installs: HashMap<String, &String> = ctx.installed.iter().map(|(k, v)| (fold(k), v)).collect();
        let bases: Vec<String> =
            ctx.managed.iter().filter(|m| !m.is_empty()).map(|m| fold(&format!("{}\\", m.trim_end_matches('\\')))).collect();
        // Folders with an install or a managed root right inside. Elsewhere a file's own path
        // decides nothing, so it is not built: there can be millions.
        let special: HashSet<&str> = installs.keys().map(String::as_str).chain(bases.iter().map(|b| &b[..b.len() - 1])).filter_map(rules::parent).collect();
        let mut names: HashMap<&String, u32> = HashMap::new();
        let root_path = fold(&self.root);
        let root_owner = owner_above(&self.root, &installs);
        let root_under = bases.iter().any(|b| format!("{root_path}\\") == *b || root_path.starts_with(b.as_str()));
        // (node, folded path, inherited owner, under a managed root, inside an app cache)
        let mut stack: Vec<(NodeId, String, Option<&String>, bool, bool)> = vec![(root, root_path, root_owner, root_under, false)];
        while let Some((id, path, inherited, under_parent, in_cache)) = stack.pop() {
            let own = if path.is_empty() { None } else { installs.get(&path).copied() };
            let owner = own.or(inherited);
            let under = under_parent || bases.iter().any(|b| b.len() == path.len() + 1 && b.starts_with(path.as_str()));
            let parent_cargo = self.parent(id).map(|p| self.nodes[p].cargo);
            let installation = owner.map(|o| {
                let next = names.len() as u32;
                *names.entry(o).or_insert(next)
            });
            let n = &mut self.nodes[id];
            if !n.dir {
                n.cargo = parent_cargo == Some(true);
            }
            n.installation = installation;
            n.managed = under || n.installation.is_some();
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
                n.build_root = parent_cargo != Some(true);
            }
            // Chromium/Electron caches under AppData stop being managed so Miga can offer
            // them for review; everything inside loses protection except drivers. A cache
            // directly inside another one is covered by the outer one.
            let parent_cache = self.parent(id).is_some_and(|p| self.nodes[p].app_cache);
            let n = &mut self.nodes[id];
            let top_cache =
                n.dir && n.installation.is_none() && rules::is_cache_name(&n.name) && path.contains("\\APPDATA\\") && !parent_cache;
            if in_cache || top_cache {
                n.managed = false;
                n.protected = !n.dir && rules::is_driver(&n.name);
                n.app_cache = top_cache;
            }
            let special = special.contains(path.as_str());
            for c in self.nodes[id].children.iter().rev() {
                let c = *c as usize;
                let n = &self.nodes[c];
                let child_path = if n.dir || special { join(&path, &fold(&n.name)) } else { String::new() };
                stack.push((c, child_path, owner, under, in_cache || top_cache));
            }
        }
        let mut list: Vec<(&String, u32)> = names.into_iter().collect();
        list.sort_by_key(|(_, i)| *i);
        self.installations = list.into_iter().map(|(n, _)| n.clone()).collect();
    }
}

/// Installed application owning `path` or one of its ancestors.
fn owner_above<'a>(path: &str, installs: &HashMap<String, &'a String>) -> Option<&'a String> {
    let mut current = Some(path);
    while let Some(p) = current {
        if let Some(name) = installs.get(&fold(p)) {
            return Some(name);
        }
        current = rules::parent(p);
    }
    None
}
