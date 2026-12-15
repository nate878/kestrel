//! The checks every coded scenario ends with (split from `run.rs`, M1 PR 7b): M1–M3 over every
//! member (`harness::check_run`) once every finalized block has been delivered somewhere,
//! archive repair, and the measured window's report.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use commonware_consensus::types::View;
use commonware_runtime::Clock as _;

use crate::coded::node::CodedNode;
use crate::coded::run::{Coded, Report};
use crate::harness::check_run;
use crate::ledger::D;
use crate::meter::ms;

/// How long `check_repair` waits for lagging members to store what they missed.
const REPAIR: Duration = Duration::from_secs(120);

impl Coded {
    /// Closes the meter's window `[from, now)`, waits `tail` for its last blocks to finalize
    /// everywhere, runs the checks and reports the window.
    pub async fn finish(&mut self, from: u64, tail: Duration) -> Report {
        let to = ms(self.context.current());
        self.meter.close(self.context.current());
        self.context.sleep(tail).await;
        self.check().await;
        self.check_repair(to).await;
        self.report(from, to)
    }

    /// Waits, up to 5 s, for a moment when every finalized block has been delivered by some
    /// member. M3 (`check`) walks parents the probe records at marshal's delivery, which can
    /// come a few ms after Simplex reports the finalization; a block still undelivered after
    /// 5 s fails M3 as before.
    async fn settle(&self) {
        let step = Duration::from_millis(10);
        let mut waited = Duration::ZERO;
        while waited < Duration::from_secs(5) {
            let parents = self.ledger.parents();
            let undelivered = self
                .ledger
                .finalized()
                .iter()
                .any(|(_, _, payload)| !parents.contains_key(&payload.block()));
            if !undelivered {
                return;
            }
            self.context.sleep(step).await;
            waited += step;
        }
    }

    /// Archive repair, apart from B3: every live member, lagging ones included, has had every
    /// block finalized anywhere and built before `until` (ms) delivered by marshal, which
    /// delivers a finalized block only once it is stored. Waits up to `REPAIR` for members
    /// still catching up, then asserts.
    pub async fn check_repair(&self, until: u64) {
        let mut waited = Duration::ZERO;
        while !self.unrepaired(until).is_empty() && waited < REPAIR {
            self.context.sleep(Duration::from_millis(100)).await;
            waited += Duration::from_millis(100);
        }
        let missing = self.unrepaired(until);
        assert!(
            missing.is_empty(),
            "finalized blocks never stored, (member, views): {missing:?}"
        );
    }

    /// Per live member, the views of finalized blocks built before `until` it has not stored.
    fn unrepaired(&self, until: u64) -> Vec<(usize, Vec<u64>)> {
        let finalized: BTreeSet<D> = self
            .ledger
            .finalized()
            .into_iter()
            .map(|(_, _, payload)| payload.block())
            .collect();
        let built = self.meter.built_between(0, until);
        (0..self.nodes.len())
            .filter(|&i| self.nodes[i].is_some())
            .map(|i| {
                let views = built
                    .iter()
                    .filter(|(block, _)| finalized.contains(block))
                    .filter(|(block, _)| self.meter.delivered_at(i, block).is_none())
                    .map(|(_, b)| b.view)
                    .collect::<Vec<_>>();
                (i, views)
            })
            .filter(|(_, views)| !views.is_empty())
            .collect()
    }

    /// The checks every scenario ends with (`harness::check_run`), every node honest, once
    /// every finalized block has been delivered somewhere (`settle`).
    pub async fn check(&mut self) {
        self.settle().await;
        for (i, node) in self.nodes.iter().enumerate() {
            if let Some(stop) = node.as_ref().and_then(CodedNode::stopped) {
                unreachable!("node {i} stopped during the run: {stop}");
            }
        }
        let roots = BTreeMap::from([(self.genesis_digest, View::zero())]);
        check_run(
            self.reporters.iter().flatten(),
            &self.ledger,
            |_| true,
            &roots,
        );
    }
}
