//! Map layout: a binary split tree, ported from `splitTiles`/`placeTiles` in `miga.ps1`.
//!
//! Items (largest first) are split where the running size is closest to half, across the
//! longer side, recursively. The split tree is kept so that after files are removed the
//! remaining tiles keep their places ([`Split::retain`]) instead of jumping around.

/// One split of the map, or a single item.
#[derive(Debug, Clone, PartialEq)]
pub enum Split {
    Item { index: usize, bytes: f64 },
    Pair { first: Box<Split>, second: Box<Split>, horizontal: bool, bytes: f64 },
}

/// A placed tile in whole pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    pub index: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Split {
    fn bytes(&self) -> f64 {
        match self {
            Split::Item { bytes, .. } | Split::Pair { bytes, .. } => *bytes,
        }
    }

    /// Builds the split tree for `sizes` (largest first) in a `w`×`h` area.
    /// Returns `None` when there is nothing to show.
    pub fn build(sizes: &[u64], w: f64, h: f64) -> Option<Split> {
        let sum = sizes.iter().map(|&b| b as f64).sum();
        split(sizes, 0, sizes.len().checked_sub(1)?, sum, w, h)
    }

    /// Keeps only the items `keep` accepts, renumbered by `keep`, with the same splits.
    pub fn retain(&self, keep: &impl Fn(usize) -> Option<(usize, u64)>) -> Option<Split> {
        match self {
            Split::Item { index, .. } => keep(*index).map(|(index, b)| Split::Item { index, bytes: b as f64 }),
            Split::Pair { first, second, horizontal, .. } => match (first.retain(keep), second.retain(keep)) {
                (None, s) | (s, None) => s,
                (Some(a), Some(b)) => {
                    let bytes = a.bytes() + b.bytes();
                    Some(Split::Pair { first: Box::new(a), second: Box::new(b), horizontal: *horizontal, bytes })
                }
            },
        }
    }

    /// Places every item inside the rectangle; cuts are truncated to whole pixels.
    pub fn place(&self, x: i32, y: i32, w: i32, h: i32, out: &mut Vec<Tile>) {
        if w < 1 || h < 1 {
            return;
        }
        match self {
            Split::Item { index, .. } => out.push(Tile { index: *index, x, y, w, h }),
            Split::Pair { first, second, horizontal, bytes } => {
                let ratio = if *bytes > 0.0 { first.bytes() / bytes } else { 0.5 };
                if *horizontal {
                    let cut = (f64::from(w) * ratio) as i32;
                    first.place(x, y, cut, h, out);
                    second.place(x + cut, y, w - cut, h, out);
                } else {
                    let cut = (f64::from(h) * ratio) as i32;
                    first.place(x, y, w, cut, out);
                    second.place(x, y + cut, w, h - cut, out);
                }
            }
        }
    }
}

fn split(sizes: &[u64], a: usize, b: usize, sum: f64, w: f64, h: f64) -> Option<Split> {
    if a > b || sum <= 0.0 {
        return None;
    }
    if a == b {
        return Some(Split::Item { index: a, bytes: sum });
    }
    let mut mid = a;
    let mut part = sizes[a] as f64;
    let half = sum / 2.0;
    while mid + 1 < b && (half - part - sizes[mid + 1] as f64).abs() < (half - part).abs() {
        mid += 1;
        part += sizes[mid] as f64;
    }
    let horizontal = w >= h;
    let ratio = part / sum;
    let (fw, fh, sw, sh) = if horizontal { (w * ratio, h, w * (1.0 - ratio), h) } else { (w, h * ratio, w, h * (1.0 - ratio)) };
    let first = split(sizes, a, mid, part, fw, fh);
    let second = split(sizes, mid + 1, b, sum - part, sw, sh);
    match (first, second) {
        (None, s) | (s, None) => s,
        (Some(f), Some(s)) => Some(Split::Pair { first: Box::new(f), second: Box::new(s), horizontal, bytes: sum }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn two_equal_items_split_the_long_side() {
        let mut tiles = vec![];
        Split::build(&[5, 5], 100.0, 50.0).unwrap().place(0, 0, 100, 50, &mut tiles);
        assert_eq!(tiles, vec![Tile { index: 0, x: 0, y: 0, w: 50, h: 50 }, Tile { index: 1, x: 50, y: 0, w: 50, h: 50 }]);
    }

    #[test]
    fn retain_keeps_places() {
        let tree = Split::build(&[8, 4, 2, 2], 400.0, 200.0).unwrap();
        let mut before = vec![];
        tree.place(0, 0, 400, 200, &mut before);
        let kept = tree.retain(&|i| (i != 3).then_some((i, [8, 4, 2, 2][i]))).unwrap();
        let mut after = vec![];
        kept.place(0, 0, 400, 200, &mut after);
        assert_eq!(after.len(), 3);
        // Same splits, so tiles keep their corner and order; sizes regrow to fill the gap.
        assert_eq!((after[0].index, after[0].x, after[0].y), (before[0].index, before[0].x, before[0].y));
        assert_eq!(after.iter().map(|t| t.index).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert!(after[0].w * after[0].h >= before[0].w * before[0].h);
    }

    proptest! {
        /// Tiles never overlap, stay inside the map and cover it exactly.
        #[test]
        fn tiles_partition_the_map(mut sizes in prop::collection::vec(1u64..1_000_000, 1..80), w in 1i32..1600, h in 1i32..1000) {
            sizes.sort_unstable_by(|a, b| b.cmp(a));
            let mut tiles = vec![];
            Split::build(&sizes, f64::from(w), f64::from(h)).unwrap().place(0, 0, w, h, &mut tiles);
            let area: i64 = tiles.iter().map(|t| i64::from(t.w) * i64::from(t.h)).sum();
            prop_assert_eq!(area, i64::from(w) * i64::from(h));
            for (i, a) in tiles.iter().enumerate() {
                prop_assert!(a.x >= 0 && a.y >= 0 && a.x + a.w <= w && a.y + a.h <= h);
                for b in &tiles[i + 1..] {
                    let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                    prop_assert!(apart, "{:?} overlaps {:?}", a, b);
                }
            }
        }
    }
}
