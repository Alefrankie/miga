//! "I need 20 GiB": the smallest prudent set of things that frees that much.

use crate::state::{self, Decisions, State};
use miga_model::{Map, NodeId};
use std::collections::HashMap;

/// Why something can go, from the most prudent reason to the least.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    Regenerates,
    Copy,
    Installer,
}

impl Reason {
    pub fn text(self) -> &'static str {
        match self {
            Reason::Regenerates => "se vuelve a crear solo",
            Reason::Copy => "copia idéntica",
            Reason::Installer => "instalador",
        }
    }
}

/// One thing that could go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub reason: Reason,
    pub bytes: u64,
    pub id: NodeId,
}

/// Everything with a good reason to go in the whole analysis, never one inside another.
pub fn options(map: &Map, d: &Decisions) -> Vec<Candidate> {
    let mut out = vec![];
    // Going through a group finds the copy it keeps, so once per group.
    let mut keepers = HashMap::new();
    let mut stack: Vec<NodeId> = map.root_id.into_iter().flat_map(|r| map.kids(r)).collect();
    while let Some(id) = stack.pop() {
        let n = &map.nodes[id];
        let reason = if n.build_root || n.app_cache {
            Some(Reason::Regenerates)
        } else if n.copy_verified || n.group.is_some_and(|g| *keepers.entry(g).or_insert_with(|| state::keeper(map, g, d)) != Some(id)) {
            Some(Reason::Copy)
        } else if n.installer.is_some() && n.group.is_none() {
            Some(Reason::Installer)
        } else {
            None
        };
        match reason {
            Some(reason) if n.bytes > 0 && state::can_recycle(map, id, d) && state::map_state(map, id, d) != State::Keep => {
                out.push(Candidate { reason, bytes: n.bytes, id });
            }
            _ => stack.extend(map.kids(id)),
        }
    }
    out
}

/// As few of `all` as reach `target`, using a less prudent reason only when the others fall
/// short. Everything, when not even that is enough.
pub fn choose(mut all: Vec<Candidate>, target: u64) -> Vec<Candidate> {
    all.sort_by_key(|o| (o.reason, std::cmp::Reverse(o.bytes), o.id));
    let mut picked: Vec<Candidate> = vec![];
    let mut missing = target;
    for same in all.chunk_by(|a, b| a.reason == b.reason) {
        for (i, o) in same.iter().enumerate() {
            if missing == 0 {
                break;
            }
            // The last one is the smallest that is enough.
            let enough = same[i..].iter().take_while(|o| o.bytes >= missing).last();
            let o = enough.unwrap_or(o);
            picked.push(*o);
            missing = missing.saturating_sub(o.bytes);
        }
    }
    // A large one near the end can make earlier ones unnecessary: spare the least prudent.
    let mut total: u64 = picked.iter().map(|o| o.bytes).sum();
    for i in (0..picked.len()).rev() {
        if total - picked[i].bytes >= target {
            total -= picked.remove(i).bytes;
        }
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn few_things_and_the_prudent_ones_first() {
        use Reason::*;
        let all = |list: &[(Reason, u64)]| list.iter().enumerate().map(|(id, &(reason, bytes))| Candidate { reason, bytes, id }).collect::<Vec<_>>();
        let ids = |list: &[(Reason, u64)], target| choose(all(list), target).iter().map(|o| o.id).collect::<Vec<_>>();
        assert_eq!(ids(&[(Regenerates, 30), (Regenerates, 12), (Regenerates, 9)], 10), [1], "the smallest that is enough");
        assert_eq!(ids(&[(Regenerates, 8), (Regenerates, 5), (Regenerates, 3)], 10), [0, 2]);
        assert_eq!(ids(&[(Installer, 100), (Regenerates, 10)], 10), [1], "prudent before large");
        assert_eq!(ids(&[(Regenerates, 1), (Installer, 100)], 50), [1], "what stopped being needed is spared");
        assert_eq!(ids(&[(Regenerates, 1), (Copy, 2)], 50), [0, 1], "all there is");
        assert!(ids(&[(Copy, 2)], 0).is_empty());
    }
}
