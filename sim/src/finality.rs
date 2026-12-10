//! Consensus spec M3, checked over every finalization any honest node reported: all finalized
//! blocks lie on one chain. Each block's parent is known from its mock contents
//! `(round, parent digest, nonce)`, which every proposal broadcasts through the relay.

use std::collections::BTreeMap;

use commonware_consensus::types::View;

use crate::ledger::D;

/// A finalization one node reported: (node, view, payload). `chain_violation` reads the
/// payload's block digest.
pub type Finalized<P = D> = (usize, View, P);

/// Returns why `finalized` is not one chain, or `None` if it is. `parents` maps each known
/// block to (its view, its parent); `roots` maps the blocks every node starts from (genesis at
/// view 0, or the configured floor) to their views. A root reported at another view fails.
pub fn chain_violation(
    finalized: &[Finalized],
    parents: &BTreeMap<D, (View, D)>,
    roots: &BTreeMap<D, View>,
) -> Option<String> {
    // One block per view, across every node and every report.
    let mut by_view: BTreeMap<View, D> = BTreeMap::new();
    for &(node, view, block) in finalized {
        if let Some(prior) = by_view.insert(view, block)
            && prior != block
        {
            return Some(format!("node {node}: two blocks finalized at view {view}"));
        }
    }

    // The highest finalized block's ancestry, followed by parent digest down to a root.
    let (&top_view, &top) = by_view.last_key_value()?;
    let mut ancestry: BTreeMap<D, Option<View>> = BTreeMap::new();
    let mut cursor = top;
    while !roots.contains_key(&cursor) {
        let Some(&(view, parent)) = parents.get(&cursor) else {
            return Some(format!(
                "the ancestry of the block finalized at view {top_view} reaches an unknown block"
            ));
        };
        // Parents are hashes over contents that name their parent, so the walk cannot cycle;
        // the bound only guards a harness bug.
        if ancestry.insert(cursor, Some(view)).is_some() || ancestry.len() > parents.len() {
            return Some(format!("the ancestry of view {top_view} cycles"));
        }
        cursor = parent;
    }
    ancestry.insert(cursor, roots.get(&cursor).copied());

    // Every finalized block is on it, at the view its contents name.
    for (view, block) in by_view {
        match ancestry.get(&block) {
            None => {
                return Some(format!(
                    "the block finalized at view {view} is not an ancestor of the block \
                     finalized at view {top_view}"
                ));
            }
            Some(Some(named)) if *named != view => {
                return Some(format!(
                    "the block finalized at view {view} names view {named}"
                ));
            }
            Some(_) => {}
        }
    }
    None
}

mod tests {
    use commonware_cryptography::{Hasher as _, Sha256};

    use super::*;

    fn block(tag: &[u8]) -> D {
        Sha256::hash(&[tag])
    }

    /// genesis ← a1 ← a2 ← a3, and a fork genesis ← b1 ← b3 ← b4 that shares no finalized block.
    fn tree() -> (BTreeMap<D, (View, D)>, BTreeMap<D, View>) {
        let g = block(b"genesis");
        let parents = BTreeMap::from([
            (block(b"a1"), (View::new(1), g)),
            (block(b"a2"), (View::new(2), block(b"a1"))),
            (block(b"a3"), (View::new(3), block(b"a2"))),
            (block(b"b1"), (View::new(1), g)),
            (block(b"b3"), (View::new(3), block(b"b1"))),
            (block(b"b4"), (View::new(4), block(b"b3"))),
        ]);
        (parents, BTreeMap::from([(g, View::zero())]))
    }

    #[test]
    fn one_chain_passes() {
        let (parents, roots) = tree();
        let finalized = [
            (0, View::new(1), block(b"a1")),
            (1, View::new(3), block(b"a3")),
            (2, View::new(3), block(b"a3")),
        ];
        assert_eq!(chain_violation(&finalized, &parents, &roots), None);
    }

    #[test]
    fn two_blocks_at_one_view_fail() {
        let (parents, roots) = tree();
        let finalized = [
            (0, View::new(1), block(b"a1")),
            (1, View::new(1), block(b"b1")),
        ];
        assert!(chain_violation(&finalized, &parents, &roots).is_some());
    }

    /// a2 at view 2, then b4 at view 4 on the other branch: b4's parent (view 3) is above
    /// view 2, so comparing views alone misses the fork.
    #[test]
    fn cross_view_fork_fails() {
        let (parents, roots) = tree();
        let finalized = [
            (0, View::new(2), block(b"a2")),
            (1, View::new(4), block(b"b4")),
        ];
        assert!(chain_violation(&finalized, &parents, &roots).is_some());
    }

    /// A finalized block whose ancestry cannot be followed to a root is not proven.
    #[test]
    fn unknown_ancestry_fails() {
        let (parents, roots) = tree();
        let finalized = [(0, View::new(5), block(b"unknown"))];
        assert!(chain_violation(&finalized, &parents, &roots).is_some());
    }

    /// A configured floor at view 5 holds only at view 5: the same block reported as finalized
    /// at view 6 fails.
    #[test]
    fn floor_root_at_another_view_fails() {
        let floor = block(b"floor");
        let parents = BTreeMap::from([(block(b"c6"), (View::new(6), floor))]);
        let roots = BTreeMap::from([(floor, View::new(5))]);
        let at_floor = [(0, View::new(5), floor), (1, View::new(6), block(b"c6"))];
        assert_eq!(chain_violation(&at_floor, &parents, &roots), None);
        let elsewhere = [(0, View::new(7), floor)];
        assert!(chain_violation(&elsewhere, &parents, &roots).is_some());
    }
}
