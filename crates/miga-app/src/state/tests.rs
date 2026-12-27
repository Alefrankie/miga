use super::*;
use miga_model::{Context, Listing};
use std::path::PathBuf;

/// Root `C:\r` with a folder, a library, a duplicate pair and a verified copy.
fn sample() -> Map {
    let mut l = Listing::default();
    l.add_text("C:\\r", false, vec![(5, "x.dll".into()), (4, "a.txt".into()), (4, "a - Copy.txt".into()), (9, "b.bin".into()), (9, "bb.bin".into())]);
    l.add_text("C:\\r\\d", false, vec![(3, "y.bin".into())]);
    let mut m = Map::from_listing(l, "C:\\r", &Context::default(), 0, 0);
    m.apply_duplicates(&[
        (9, vec![vec![PathBuf::from("C:\\r\\b.bin"), PathBuf::from("C:\\r\\bb.bin")]]),
        (4, vec![vec![PathBuf::from("C:\\r\\a.txt"), PathBuf::from("C:\\r\\a - Copy.txt")]]),
    ]);
    m.propagate(&Default::default());
    m
}

fn id(m: &Map, p: &str) -> NodeId {
    m.get(p).unwrap()
}

#[test]
fn states_follow_the_rules() {
    let m = sample();
    let d = Decisions::default();
    assert_eq!(map_state(&m, id(&m, "C:\\r\\d"), &d), State::Keep);
    assert_eq!(map_state(&m, id(&m, "C:\\r\\x.dll"), &d), State::Review);
    assert_eq!(map_state(&m, id(&m, "C:\\r\\a.txt"), &d), State::Keep, "kept original");
    assert_eq!(map_state(&m, id(&m, "C:\\r\\a - Copy.txt"), &d), State::Review);
    assert_eq!(map_state(&m, id(&m, "C:\\r\\b.bin"), &d), State::Review);
}

#[test]
fn duplicate_flow_keep_then_confirm() {
    let m = sample();
    let mut d = Decisions::default();
    let (b, bb) = (id(&m, "C:\\r\\b.bin"), id(&m, "C:\\r\\bb.bin"));
    assert!(!quick_confirm(&m, bb, &d), "nothing kept yet");
    assert_eq!(keeper(&m, m.nodes[b].group.unwrap(), &d), Some(b), "shortest name");
    assert!(bulk_confirmable(&m, bb, &d) && !bulk_confirmable(&m, b, &d));
    toggle(&m, b, &mut d, || None).unwrap();
    assert_eq!(map_state(&m, b, &d), State::Keep);
    toggle(&m, bb, &mut d, || None).unwrap();
    assert_eq!(map_state(&m, bb, &d), State::Safe);
    toggle(&m, b, &mut d, || None).unwrap();
    assert_eq!(map_state(&m, bb, &d), State::Review, "un-keeping clears the group's confirmations");
}

#[test]
fn files_need_a_stamp() {
    let m = sample();
    let mut d = Decisions::default();
    let y = id(&m, "C:\\r\\d\\y.bin");
    assert_eq!(toggle(&m, y, &mut d, || None).err(), Some("El archivo cambió. Vuelve a analizar la carpeta."));
    let Ok(Toggled::File { path, stamp: Some(_) }) = toggle(&m, y, &mut d, || Some("3:1:2".into())) else { panic!() };
    assert_eq!(path, "C:\\r\\d\\y.bin");
    assert_eq!(map_state(&m, y, &d), State::Safe);
    assert!(matches!(toggle(&m, y, &mut d, || Some("3:1:2".into())), Ok(Toggled::File { stamp: None, .. })));
}

#[test]
fn folders_and_root() {
    let m = sample();
    let mut d = Decisions::default();
    let dir = id(&m, "C:\\r\\d");
    assert_eq!(quick_tip(&m, dir, &d), "Confirmo que puedo eliminar toda la carpeta");
    toggle(&m, dir, &mut d, || None).unwrap();
    assert_eq!(map_state(&m, dir, &d), State::Safe);
    assert!(can_recycle(&m, dir, &d));
    let root = m.root_id.unwrap();
    assert!(!can_recycle(&m, root, &d) && !quick_confirm(&m, root, &d));
}

#[test]
fn marks_survive_a_new_analysis_when_the_copies_still_match() {
    let old = sample();
    let mut d = Decisions::default();
    for p in ["C:\\r\\d", "C:\\r\\a - Copy.txt", "C:\\r\\b.bin", "C:\\r\\bb.bin"] {
        toggle(&old, id(&old, p), &mut d, || None).unwrap();
    }
    let marks = || {
        let mut c = Carried::default();
        c.collect(&old, &d);
        c
    };
    let (new, mut again, mut carried) = (sample(), Decisions::default(), marks());
    carried.apply_plain(&new, &mut again, false);
    assert_eq!(again.confirmed.len(), 1, "copies wait until they are checked");
    carried.apply_copies(&new, &mut again);
    assert_eq!((&again.confirmed, &again.keep), (&d.confirmed, &d.keep));

    // The same files, not identical any more: nothing about copies holds.
    let mut l = Listing::default();
    l.add_text("C:\\r", false, vec![(4, "a.txt".into()), (4, "a - Copy.txt".into()), (9, "b.bin".into()), (9, "bb.bin".into())]);
    let (changed, mut none) = (Map::from_listing(l, "C:\\r", &Context::default(), 0, 0), Decisions::default());
    marks().apply_copies(&changed, &mut none);
    assert!(none.confirmed.is_empty() && none.keep.is_empty());
}

#[test]
fn a_saved_mark_does_not_cover_what_changed_since() {
    let map = |size, name: &str| {
        let mut l = Listing::default();
        l.add_text("C:\\r", false, vec![]);
        l.add_text("C:\\r\\d", false, vec![(size, name.into())]);
        Map::from_listing(l, "C:\\r", &Context::default(), 0, 0)
    };
    let old = map(3, "y");
    let mut d = Decisions::default();
    toggle(&old, id(&old, "C:\\r\\d"), &mut d, || None).unwrap();
    let mut saved = Carried::default();
    saved.collect(&old, &d);
    let text = serde_json::to_string(&saved).unwrap();
    let marks = |new: &Map, ours| {
        let mut d = Decisions::default();
        serde_json::from_str::<Carried>(&text).unwrap().apply_plain(new, &mut d, ours);
        d.confirmed.len()
    };
    assert_eq!(marks(&map(3, "y"), false), 1);
    assert_eq!(marks(&map(4, "y"), false), 0, "it holds something else now");
    assert_eq!(marks(&map(4, "y"), true), 1, "Miga took something out of it");
    let (inside, outside) = saved.split("C:\\r2");
    assert_eq!((inside.plain.len(), outside.plain.len()), (0, 1), "marks of other folders are kept");
    assert_eq!(outside.split("c:\\R").0.plain.len(), 1);
}
