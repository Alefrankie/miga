//! Dumps the tree built from scanner output, one sorted line per node, for A/B parity
//! against `mapbuilder.cs` (see `migration/model_parity.ps1`).
//!
//! Usage: `miga-model-dump <map.tsv> <root> <installed.tsv> <managed.txt> [<dups.tsv>]`

use miga_model::{Map, rules::fold};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    process::ExitCode,
};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let [map, root, installed, managed, rest @ ..] = &args[..] else {
        eprintln!("Uso: miga-model-dump <map.tsv> <root> <installed.tsv> <managed.txt> [<dups.tsv>]");
        return ExitCode::from(2);
    };
    let read = |p: &str| fs::read_to_string(p).unwrap_or_default();
    let installed: HashMap<String, String> =
        read(installed).lines().filter_map(|l| l.split_once('\t')).map(|(k, v)| (k.into(), v.into())).collect();
    let managed: Vec<String> = read(managed).lines().map(String::from).collect();
    let mut m = Map::build(&read(map), root, &installed, &managed);
    if let Some(dups) = rest.first() {
        m.apply_duplicates(&read(dups));
    }
    m.propagate(&HashSet::<String>::new());
    let flag = |b: bool| if b { "1" } else { "0" };
    let mut lines: Vec<String> = m
        .nodes
        .iter()
        .enumerate()
        .map(|(id, n)| {
            let mut kids: Vec<String> = n.children.iter().map(|&c| fold(&m.nodes[c].path)).collect();
            kids.sort();
            [
                n.path.clone(),
                flag(n.dir).into(),
                n.bytes.to_string(),
                flag(n.cargo).into(),
                flag(n.build_root).into(),
                n.installer.unwrap_or("").into(),
                flag(n.protected).into(),
                flag(n.managed).into(),
                n.installation.clone().unwrap_or_default(),
                flag(n.library).into(),
                flag(n.has_managed).into(),
                flag(n.has_protected).into(),
                flag(n.has_review).into(),
                n.copy_path.clone().unwrap_or_default(),
                flag(n.copy_verified).into(),
                flag(n.kept_original).into(),
                n.group.clone().unwrap_or_default(),
                flag(n.app_cache).into(),
                m.count_files(id).to_string(),
                kids.join("|"),
            ]
            .join("\t")
        })
        .collect();
    lines.sort();
    println!("{}\nS\t{}\t{}", lines.join("\n"), m.warnings, m.links);
    ExitCode::SUCCESS
}
