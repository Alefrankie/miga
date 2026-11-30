use super::*;
use proptest::prelude::*;

const ROOT: &str = "C:\\r";

fn map(lines: &[&str]) -> Map {
    let installed = HashMap::from([("C:\\r\\Apps\\Tool".to_string(), "Tool".to_string())]);
    Map::build(&lines.join("\n"), ROOT, &installed, &["C:\\r\\Win\\".to_string()])
}

fn node<'a>(m: &'a Map, path: &str) -> &'a Node {
    &m.nodes[m.get(path).unwrap()]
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
    assert_eq!((m.warnings.as_str(), m.links.as_str()), ("2", "1"));
    assert!(node(&m, "c:\\R\\win\\K.DLL").protected, "case-insensitive lookup");
    assert_eq!(node(&m, "C:\\r\\Apps\\Tool\\t.exe").installation.as_deref(), Some("Tool"));
    assert!(node(&m, "C:\\r\\target").build_root);
    assert!(node(&m, "C:\\r\\target\\a.exe").cargo);
    assert_eq!(node(&m, "C:\\r\\setup-1.exe").installer, Some("Posible"));
    assert_eq!(node(&m, "C:\\r\\pkg.MSI").installer, Some("Paquete"));
    assert!(node(&m, "C:\\r\\a - Copy.txt").copy_verified);
    assert!(node(&m, "C:\\r\\a.txt").kept_original);
    m.propagate(&HashSet::new());
    let root = node(&m, ROOT);
    assert!(root.has_protected && root.has_managed && root.has_review);
    assert_eq!(m.count_files(m.get(ROOT).unwrap()), 7);
}

#[test]
fn app_cache_under_appdata_is_reviewable() {
    let mut m = Map::build(
        "D\t0\tC:\\r\nD\t0\tC:\\r\\AppData\nD\t0\tC:\\r\\AppData\\Code\nD\t0\tC:\\r\\AppData\\Code\\GPUCache\nD\t0\tC:\\r\\AppData\\Code\\GPUCache\\Cache\nF\t9\tC:\\r\\AppData\\Code\\GPUCache\\Cache\\x",
        ROOT,
        &HashMap::new(),
        &["C:\\r\\AppData".to_string()],
    );
    let gpu = node(&m, "C:\\r\\AppData\\Code\\GPUCache");
    assert!(gpu.app_cache && !gpu.managed);
    assert!(!node(&m, "C:\\r\\AppData\\Code\\GPUCache\\Cache").app_cache, "nested cache covered by outer");
    assert!(node(&m, "C:\\r\\AppData\\Code").managed);
    m.propagate(&HashSet::new());
    assert!(node(&m, "C:\\r\\AppData\\Code").has_review);
}

#[test]
fn late_duplicates_verify_copies() {
    let mut m = map(&["D\t0\tC:\\r", "F\t4\tC:\\r\\b.txt", "F\t4\tC:\\r\\b Copy (2).txt"]);
    assert!(!node(&m, "C:\\r\\b Copy (2).txt").copy_verified);
    assert_eq!(m.apply_duplicates("C\t4-0\tC:\\r\\b.txt\nC\t4-0\tC:\\r\\b Copy (2).txt\nC\t4-0\tC:\\r\\gone"), 2);
    assert!(node(&m, "C:\\r\\b Copy (2).txt").copy_verified);
    assert_eq!(m.copies["4-0"].len(), 2);
}

#[test]
fn safe_files_do_not_raise_review() {
    let mut m = map(&["D\t0\tC:\\r", "F\t1\tC:\\r\\x.dll"]);
    m.propagate(&HashSet::from([fold("C:\\R\\X.DLL")]));
    assert!(!node(&m, ROOT).has_review, "a library the user marked safe stops asking for review");
    let mut m = map(&["D\t0\tC:\\r", "F\t1\tC:\\r\\x.dll"]);
    m.propagate(&HashSet::new());
    assert!(node(&m, ROOT).has_review, "an unmarked library asks for review");
    let mut m = map(&["D\t0\tC:\\r", "D\t0\tC:\\r\\d", "F\t1\tC:\\r\\d\\y.bin"]);
    m.propagate(&HashSet::new());
    assert!(!node(&m, ROOT).has_review);
}

proptest! {
    /// A folder's size is always the sum of its children, at every level.
    #[test]
    fn folder_size_is_sum_of_children(files in prop::collection::vec((0u8..4, 0u8..4, 0u64..1_000_000), 1..60)) {
        let mut lines = vec!["D\t0\tC:\\r".to_string()];
        for a in 0..4 {
            lines.push(format!("D\t0\tC:\\r\\a{a}"));
            for b in 0..4 {
                lines.push(format!("D\t0\tC:\\r\\a{a}\\b{b}"));
            }
        }
        for (i, (a, b, n)) in files.iter().enumerate() {
            lines.push(format!("F\t{n}\tC:\\r\\a{a}\\b{b}\\f{i}"));
        }
        let m = Map::build(&lines.join("\n"), ROOT, &HashMap::new(), &[]);
        for n in &m.nodes {
            if n.dir {
                let sum: u64 = n.children.iter().map(|&c| m.nodes[c].bytes).sum();
                prop_assert_eq!(n.bytes, sum);
            }
        }
        prop_assert_eq!(m.nodes[m.get(ROOT).unwrap()].bytes, files.iter().map(|f| f.2).sum::<u64>());
    }
}
