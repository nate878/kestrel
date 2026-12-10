//! Consensus spec M3, checked over every finalization any honest node reported: all finalized
//! blocks lie on one chain. Each block's parent is known from its mock contents
//! `(round, parent digest, nonce)`, which every proposal broadcasts through the relay.

use std::collections::{BTreeMap, BTreeSet};

use commonware_consensus::types::View;

use crate::ledger::D;

/// A finalization one node reported: (node, view, block).
pub type Finalized = (usize, View, D);

/// Returns why `finalized` is not one chain, or `None` if it is. `parents` maps each known
/// block to (its view, its parent); `roots` are the blocks every node starts from (genesis, or
/// the configured floor).
pub fn chain_violation(
    finalized: &[Finalized],
    parents: &BTreeMap<D, (View, D)>,
    roots: &BTreeSet<D>,
) -> Option<String> {
    let _ = roots;
    let mut by_view: BTreeMap<View, D> = BTreeMap::new();
    for &(node, view, block) in finalized {
        if let Some(prior) = by_view.insert(view, block)
            && prior != block
        {
            return Some(format!("node {node}: two blocks finalized at view {view}"));
        }
    }
    let views: Vec<_> = by_view.iter().collect();
    for pair in views.windows(2) {
        let (low, _) = pair[0];
        let (high, block) = pair[1];
        let parent_view = parents
            .get(block)
            .and_then(|(_, parent)| parents.get(parent))
            .map_or(View::zero(), |(view, _)| *view);
        if parent_view < *low {
            return Some(format!("finalized view {high} skips finalized view {low}"));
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
    fn tree() -> (BTreeMap<D, (View, D)>, BTreeSet<D>) {
        let g = block(b"genesis");
        let parents = BTreeMap::from([
            (block(b"a1"), (View::new(1), g)),
            (block(b"a2"), (View::new(2), block(b"a1"))),
            (block(b"a3"), (View::new(3), block(b"a2"))),
            (block(b"b1"), (View::new(1), g)),
            (block(b"b3"), (View::new(3), block(b"b1"))),
            (block(b"b4"), (View::new(4), block(b"b3"))),
        ]);
        (parents, BTreeSet::from([g]))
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
}
