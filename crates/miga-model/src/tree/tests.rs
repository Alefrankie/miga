use super::*;
use crate::{Context, Listing};
use proptest::prelude::*;

const ROOT: &str = "C:\\r";

/// Builds a map from `D`/`F`/`C`/`S` lines, the shape of the old scanner protocol.
/// A folder's path, its Cargo flag and its files as (size, name).
type Folder = (String, bool, Vec<(u64, Box<str>)>);

fn from_lines(lines: &[&str], installed: &HashMap<String, String>, managed: &[String]) -> Map {
    let mut dirs: Vec<Folder> = vec![];
    let mut dups: Vec<(u64, Vec<Vec<PathBuf>>)> = vec![];
    let (mut warnings, mut links) = (0, 0);
    for line in lines {
        let f: Vec<&str> = line.splitn(3, '\t').collect();
        match f[..] {
            ["D", c, p] => dirs.push((p.into(), c == "1", vec![])),
            ["F", n, p] => {
                let dir = crate::rules::parent(p).unwrap();
                let entry = dirs.iter_mut().find(|d| d.0 == dir).expect("folder listed before its files");
                entry.2.push((n.parse().unwrap(), crate::rules::name(p).into()));
            }
            ["C", g, p] => {
                let (size, id) = g.split_once('-').unwrap();
                let (size, id): (u64, usize) = (size.parse().unwrap(), id.parse().unwrap());
                if dups.last().is_none_or(|d| d.0 != size) {
                    dups.push((size, vec![]));
                }
                let groups = &mut dups.last_mut().unwrap().1;
                if groups.len() <= id {
                    groups.resize(id + 1, vec![]);
                }
                groups[id].push(PathBuf::from(p));
            }
            ["S", w, l] => (warnings, links) = (w.parse().unwrap(), l.parse().unwrap()),
            _ => panic!("bad line {line}"),
        }
    }
    let mut listing = Listing::default();
    for (p, c, files) in dirs {
        listing.add_text(&p, c, files);
    }
    let mut m = Map::from_listing(listing, ROOT, &Context { installed, managed }, warnings, links);
    m.apply_duplicates(&dups);
    m
}

fn map(lines: &[&str]) -> Map {
    let installed = HashMap::from([("C:\\r\\Apps\\Tool".to_string(), "Tool".to_string())]);
    from_lines(lines, &installed, &["C:\\r\\Win\\".to_string()])
}

fn node<'a>(m: &'a Map, path: &str) -> &'a Node {
    &m.nodes[m.get(path).unwrap_or_else(|| panic!("no node {path}"))]
}

#[test]
fn sizes_add_up_and_flags_follow_rules() {
    let mut m = map(&[
        "D\t0\tC:\\r",
        "D\t0\tC:\\r\\Win",
        "F\t10\tC:\\r\\Win\\k.dll",
        "D\t0\tC:\\r\\Apps",
        "D\t0\tC:\\r\\Apps\\Tool",
        "F\t5\tC:\\r\\Apps\\Tool\\t.exe",
        "D\t1\tC:\\r\\target",
        "F\t7\tC:\\r\\target\\a.exe",
        "F\t3\tC:\\r\\setup-1.exe",
        "F\t2\tC:\\r\\pkg.MSI",
        "F\t4\tC:\\r\\a.txt",
        "F\t4\tC:\\r\\a - Copy.txt",
        "C\t4-0\tC:\\r\\a.txt",
        "C\t4-0\tC:\\r\\a - Copy.txt",
        "S\t2\t1",
    ]);
    assert_eq!(node(&m, ROOT).bytes, 35);
    assert_eq!((m.warnings, m.links), (2, 1));
    assert!(node(&m, "c:\\R\\win\\K.DLL").protected, "case-insensitive lookup");
    let tool = m.get("C:\\r\\Apps\\Tool\\t.exe").unwrap();
    assert_eq!(m.installation(tool), Some("Tool"));
    assert_eq!(m.path(tool), "C:\\r\\Apps\\Tool\\t.exe");
    assert!(node(&m, "C:\\r\\target").build_root);
    assert!(node(&m, "C:\\r\\target\\a.exe").cargo);
    assert_eq!(node(&m, "C:\\r\\setup-1.exe").installer, Some("Posible"));
    assert_eq!(node(&m, "C:\\r\\pkg.MSI").installer, Some("Paquete"));
    assert!(node(&m, "C:\\r\\a - Copy.txt").copy_verified);
    assert!(node(&m, "C:\\r\\a.txt").kept_original);
    assert_eq!(m.get("C:\\r2"), None, "a sibling with a longer name is not inside the root");
    m.propagate(&HashSet::new());
    let root = node(&m, ROOT);
    assert!(root.has_protected && root.has_managed && root.has_review);
    assert_eq!(m.count_files(m.get(ROOT).unwrap()), 7);
}

#[test]
fn removing_a_folder_updates_sizes_and_groups() {
    let mut m = map(&[
        "D\t0\tC:\\r",
        "D\t0\tC:\\r\\d",
        "F\t4\tC:\\r\\d\\a.bin",
        "F\t4\tC:\\r\\b.bin",
        "C\t4-0\tC:\\r\\d\\a.bin",
        "C\t4-0\tC:\\r\\b.bin",
    ]);
    let d = m.get("C:\\r\\d").unwrap();
    let gone = m.remove(d);
    assert_eq!(gone.len(), 2);
    assert_eq!(node(&m, ROOT).bytes, 4);
    assert_eq!(m.get("C:\\r\\d"), None);
    assert_eq!(m.groups[0], vec![m.get("C:\\r\\b.bin").unwrap()]);
    assert_eq!(m.count_files(m.root_id.unwrap()), 1);
}

#[test]
fn drive_root_paths() {
    let mut listing = Listing::default();
    listing.add_text("C:\\", false, vec![(1, "a".into())]);
    listing.add_text("C:\\d", false, vec![(2, "b".into())]);
    let m = Map::from_listing(listing, "C:\\", &Context::default(), 0, 0);
    let b = m.get("C:\\d\\b").unwrap();
    assert_eq!(m.path(b), "C:\\d\\b");
    assert_eq!(m.nodes[m.root_id.unwrap()].bytes, 3);
}

#[test]
fn app_cache_under_appdata_is_reviewable() {
    let mut m = from_lines(
        &[
            "D\t0\tC:\\r",
            "D\t0\tC:\\r\\AppData",
            "D\t0\tC:\\r\\AppData\\Code",
            "D\t0\tC:\\r\\AppData\\Code\\GPUCache",
            "D\t0\tC:\\r\\AppData\\Code\\GPUCache\\Cache",
            "F\t9\tC:\\r\\AppData\\Code\\GPUCache\\Cache\\x",
        ],
        &HashMap::new(),
        &["C:\\r\\AppData".to_string()],
    );
    let gpu = node(&m, "C:\\r\\AppData\\Code\\GPUCache");
    assert!(gpu.app_cache && !gpu.managed);
    let inner = node(&m, "C:\\r\\AppData\\Code\\GPUCache\\Cache");
    assert!(!inner.app_cache && !inner.managed, "nested cache covered by outer");
    assert!(node(&m, "C:\\r\\AppData\\Code").managed);
    m.propagate(&HashSet::new());
    assert!(node(&m, "C:\\r\\AppData\\Code").has_review);
}

#[test]
fn late_duplicates_verify_copies() {
    let mut m = map(&["D\t0\tC:\\r", "F\t4\tC:\\r\\b.txt", "F\t4\tC:\\r\\b Copy (2).txt"]);
    assert!(!node(&m, "C:\\r\\b Copy (2).txt").copy_verified);
    let found = m.apply_duplicates(&[(4, vec![vec!["C:\\r\\b.txt".into(), "C:\\r\\b Copy (2).txt".into(), "C:\\r\\gone".into()]])]);
    assert_eq!(found, 2);
    assert!(node(&m, "C:\\r\\b Copy (2).txt").copy_verified);
    assert_eq!(m.groups[0].len(), 2);
}

#[test]
fn safe_files_do_not_raise_review() {
    let mut m = map(&["D\t0\tC:\\r", "F\t1\tC:\\r\\x.dll"]);
    let x = m.get("C:\\R\\X.DLL").unwrap();
    m.propagate(&HashSet::from([x]));
    assert!(!node(&m, ROOT).has_review, "a library the user marked safe stops asking for review");
    m.propagate(&HashSet::new());
    assert!(node(&m, ROOT).has_review, "unmarking it asks again");
    let mut m = map(&["D\t0\tC:\\r", "D\t0\tC:\\r\\d", "F\t1\tC:\\r\\d\\y.bin"]);
    m.propagate(&HashSet::new());
    assert!(!node(&m, ROOT).has_review);
}

proptest! {
    /// A folder's size is always the sum of its children, at every level.
    #[test]
    fn folder_size_is_sum_of_children(files in prop::collection::vec((0u8..4, 0u8..4, 0u64..1_000_000), 1..60)) {
        let mut listing = Listing::default();
        listing.add_text(ROOT, false, vec![]);
        for a in 0..4 {
            listing.add_text(&format!("C:\\r\\a{a}"), false, vec![]);
            for b in 0..4 {
                let mine = files.iter().enumerate().filter(|(_, f)| f.0 == a && f.1 == b).map(|(i, f)| (f.2, format!("f{i}").into())).collect();
                listing.add_text(&format!("C:\\r\\a{a}\\b{b}"), false, mine);
            }
        }
        let m = Map::from_listing(listing, ROOT, &Context::default(), 0, 0);
        for n in &m.nodes {
            if n.dir {
                let sum: u64 = n.children.iter().map(|&c| m.nodes[c as usize].bytes).sum();
                prop_assert_eq!(n.bytes, sum);
            }
        }
        prop_assert_eq!(m.nodes[m.root_id.unwrap()].bytes, files.iter().map(|f| f.2).sum::<u64>());
    }
}

/// The shortcuts that avoid building a path per file change nothing that shows.
#[test]
fn shortcuts_keep_odd_files_right() {
    let long = "Ñ".repeat(3) + &"x".repeat(80);
    let mut l = Listing::default();
    let file = |n: &str| (1, n.into());
    l.add_text(ROOT, false, vec![file("tool.exe"), file("other.exe"), file("Año.txt"), file(&long), file("a.txt"), file("a - COPIA.txt")]);
    // An installation can be registered as a file, not only as a folder.
    let installed = HashMap::from([("c:\\R\\TOOL.exe".to_string(), "Tool".to_string())]);
    let m = Map::from_listing(l, ROOT, &Context { installed: &installed, managed: &["C:\\r\\Other.EXE".into()] }, 0, 0);
    assert_eq!(m.installation(m.get("C:\\r\\tool.exe").unwrap()), Some("Tool"));
    assert!(node(&m, "C:\\r\\other.exe").managed);
    assert!(!node(&m, "C:\\r\\a.txt").managed);
    assert!(m.get("c:\\R\\AÑO.TXT").is_some() && m.get(&format!("C:\\r\\{}", long.to_lowercase())).is_some());
    assert_eq!(node(&m, "C:\\r\\a - COPIA.txt").copy_path.as_deref(), Some("C:\\r\\a.txt"));
}
