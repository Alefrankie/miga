//! Scans a folder and prints every node, one sorted line each, to compare model versions.
//!
//! Usage: `cargo run --release -p miga-model --example dump -- <folder> [<installed-folder>] [<managed-folder>]`

use miga_model::{Context, Listing, Map, rules::fold};
use miga_scan::{Cache, Sink, verify, walk};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Default)]
struct Collect(Mutex<Listing>);

impl Sink for Collect {
    fn directory(&self, dir: &Path, build: bool, files: &[(u64, PathBuf)], days: &[u16]) {
        self.0.lock().unwrap().add(dir, build, files, days);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(&args[0]);
    let installed: HashMap<String, String> = args.get(1).map(|p| (p.clone(), "App".to_string())).into_iter().collect();
    let managed: Vec<String> = args.get(2).cloned().into_iter().collect();
    let sink = Collect::default();
    let w = walk(&root, Some(&sink)).unwrap();
    let ctx = Context { installed: &installed, managed: &managed };
    let mut m = Map::from_listing(sink.0.into_inner().unwrap(), &root.display().to_string(), &ctx, w.errors, w.links);
    let (groups, _) = verify(w.sizes, &Cache::at(None), None);
    m.apply_duplicates(&groups);
    m.propagate(&HashSet::new());
    let flag = |b: bool| if b { "1" } else { "0" };
    let mut lines: Vec<String> = m
        .post_order_ids()
        .into_iter()
        .map(|id| {
            let n = &m.nodes[id];
            let mut kids: Vec<String> = m.kids(id).map(|c| fold(&m.path(c))).collect();
            kids.sort();
            [
                m.path(id),
                flag(n.dir).into(),
                n.bytes.to_string(),
                flag(n.cargo).into(),
                flag(n.build_root).into(),
                n.installer.unwrap_or("").into(),
                flag(n.protected).into(),
                flag(n.managed).into(),
                m.installation(id).unwrap_or_default().into(),
                flag(n.library).into(),
                flag(n.has_managed).into(),
                flag(n.has_protected).into(),
                flag(n.has_review).into(),
                n.copy_path.as_deref().unwrap_or_default().into(),
                flag(n.copy_verified).into(),
                flag(n.kept_original).into(),
                flag(n.group.is_some()).into(),
                flag(n.app_cache).into(),
                m.count_files(id).to_string(),
                kids.join("|"),
            ]
            .join("\t")
        })
        .collect();
    lines.sort();
    println!("{}\nS\t{}\t{}", lines.join("\n"), m.warnings, m.links);
}
