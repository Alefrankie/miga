//! Search by name in the whole analysis.

use miga_model::{Map, NodeId};

/// What a search found.
pub struct Found {
    /// Matches, largest first; what is inside a folder that matches is not listed again.
    pub ids: Vec<NodeId>,
    pub bytes: u64,
    /// Per node: how many matches it holds, itself included, or `INSIDE`.
    hits: Vec<u32>,
}

/// Everything inside a folder that matches.
const INSIDE: u32 = u32::MAX;

impl Found {
    /// Matches in `id`, or `None` when it has nothing to do with the search.
    pub fn hits(&self, id: NodeId) -> Option<u32> {
        match self.hits.get(id) {
            None | Some(0) => None,
            Some(&INSIDE) => Some(1),
            Some(&n) => Some(n),
        }
    }
}

/// Lower case and without accents, so "pelicula" finds "Película".
pub fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

fn matches(name: &str, wanted: &str) -> bool {
    if name.is_ascii() {
        // Most names, without allocating.
        return wanted.len() <= name.len() && name.as_bytes().windows(wanted.len()).any(|w| w.eq_ignore_ascii_case(wanted.as_bytes()));
    }
    plain(name).contains(wanted)
}

/// Finds `query` in every name below the root; `None` for a blank query.
pub fn find(map: &Map, query: &str) -> Option<Found> {
    let wanted = plain(query.trim());
    if wanted.is_empty() {
        return None;
    }
    let mut found = Found { ids: vec![], bytes: 0, hits: vec![0; map.nodes.len()] };
    let mut order: Vec<NodeId> = map.root_id.into_iter().flat_map(|r| map.kids(r)).collect();
    let mut next = 0;
    while let Some(&id) = order.get(next) {
        next += 1;
        if map.parent(id).is_some_and(|p| found.hits[p] == INSIDE) {
            found.hits[id] = INSIDE;
        } else if matches(&map.nodes[id].name, &wanted) {
            found.hits[id] = INSIDE;
            found.ids.push(id);
            found.bytes += map.nodes[id].bytes;
        }
        order.extend(map.kids(id));
    }
    for &id in &found.ids {
        let mut up = map.parent(id);
        while let Some(p) = up {
            found.hits[p] += 1;
            up = map.parent(p);
        }
    }
    found.ids.sort_by_key(|&id| (std::cmp::Reverse(map.nodes[id].bytes), id));
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use miga_model::{Context, Listing};

    #[test]
    fn finds_without_case_or_accents_and_counts_once() {
        let mut l = Listing::default();
        l.add_text("C:\\r", false, vec![(5, "Película.mkv".into())]);
        l.add_text("C:\\r\\d", false, vec![(7, "PELICULA 2.avi".into()), (1, "otra.txt".into())]);
        l.add_text("C:\\r\\peliculas", false, vec![(9, "pelicula 3.avi".into())]);
        let map = Map::from_listing(l, "C:\\r", &Context::default(), 0, 0);
        let id = |p: &str| map.get(p).unwrap();
        let f = find(&map, " película ").unwrap();
        assert_eq!(f.ids, [id("C:\\r\\peliculas"), id("C:\\r\\d\\PELICULA 2.avi"), id("C:\\r\\Película.mkv")]);
        assert_eq!(f.bytes, 21, "the file inside the folder that matches counts once");
        assert_eq!((f.hits(id("C:\\r\\d")), f.hits(id("C:\\r\\d\\otra.txt"))), (Some(1), None));
        assert_eq!(f.hits(id("C:\\r\\peliculas\\pelicula 3.avi")), Some(1));
        assert!(find(&map, "  ").is_none());
    }
}
