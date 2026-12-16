//! K1's startup decision, each step in the spec's order (signer spec K1, K5).

use super::*;
use crate::record::tests::{
    CHAIN, SECRET, binding_value, contains, key_value, raw_blobs, write_raw,
};
use commonware_runtime::{Runner as _, Storage as _, deterministic};
use kestrel_crypto::composite::CompositePurpose;

const OLD: [u8; 64] = SECRET;

/// Runs K1 at `epoch` on a record holding `entries`, with the journal partition of
/// (`CHAIN`, `journal_epoch`) holding a blob when given. Returns the decision and what the
/// record holds afterwards: (has KEY, BINDING, the old secret in either blob).
fn decide(
    entries: Vec<(u64, Vec<u8>)>,
    journal_epoch: Option<u64>,
    epoch: u64,
) -> (Startup, bool, Option<Binding>, bool) {
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(&ctx, &entries).await;
        if let Some(e) = journal_epoch {
            ctx.open(&journal_partition(&CHAIN, e), b"0").await.unwrap();
        }
        let mut record = Record::open(ctx.child("record")).await.unwrap();
        let decision = record.start(CHAIN, epoch).await.unwrap();
        let (key, binding) = (record.has_key(), record.binding());
        drop(record);
        let old = contains(&raw_blobs(&ctx).await, &OLD);
        (decision, key, binding, old)
    })
}

fn voted(epoch: u64) -> Vec<(u64, Vec<u8>)> {
    vec![(1, key_value(&OLD)), (2, binding_value(CHAIN, 1, epoch))]
}

/// Retired: the reason, no KEY, the old secret in neither copy.
fn assert_retired(out: (Startup, bool, Option<Binding>, bool), reason: Reason) {
    let (decision, key, binding, old) = out;
    assert!(
        matches!(&decision, Startup::Retired(r) if *r == reason),
        "{decision:?}"
    );
    assert!(!key && binding.is_some() && !old);
}

fn assert_votes(out: (Startup, bool, Option<Binding>, bool)) {
    let (decision, key, _, _) = out;
    let Startup::Vote(signing) = decision else {
        unreachable!("{decision:?}")
    };
    let expected = CompositeSigningKey::from_bytes(&OLD, CompositePurpose::ValidatorConsensus)
        .unwrap()
        .public_key();
    assert_eq!(signing.public_key(), expected);
    assert!(key);
}

#[test]
fn journal_partition_name() {
    let name = journal_partition(&CHAIN, 41);
    assert_eq!(name, format!("voter-{}-41", "ab".repeat(32)));
    assert_eq!(name.len(), "voter-".len() + 64 + "-41".len());
}

#[test]
fn empty_record_never_votes() {
    // An empty record never reaches K1: `open` refuses it (decision 0040, D-5). No API makes
    // one: K7 writes KEY with UNBOUND in its first write.
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(&ctx, &[]).await;
        assert!(matches!(
            Record::open(ctx.child("open")).await,
            Err(Error::Missing)
        ));
    });
}

#[test]
fn interrupted_retirement_resumes_on_start() {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        write_raw(&ctx, &voted(3)).await;
        let mut record = Record::open(ctx.child("record")).await.unwrap();
        record.retire_one_sync(CHAIN).await.unwrap();
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let mut record = Record::open(ctx.child("reopen")).await.unwrap();
        let decision = record.start(CHAIN, 3).await.unwrap();
        assert!(matches!(decision, Startup::Retired(Reason::Interrupted)));
        drop(record);
        assert!(!contains(&raw_blobs(&ctx).await, &OLD));
    });
}

#[test]
fn retire_on_key_without_binding() {
    let out = decide(vec![(1, key_value(&OLD))], None, 0);
    assert_eq!(out.2, Some(Binding::unvoted(CHAIN)));
    assert_retired(out, Reason::Inconsistent);
}

#[test]
fn retire_on_chain_mismatch() {
    let entries = vec![(1, key_value(&OLD)), (2, binding_value([1; 32], 0, 0))];
    assert_retired(decide(entries, None, 0), Reason::OtherChain);
}

#[test]
fn retire_on_older_epoch() {
    assert_retired(
        decide(voted(3), Some(2), 2),
        Reason::OlderEpoch { last_voted: 3 },
    );
}

#[test]
fn retire_on_missing_partition() {
    // Never created.
    assert_retired(
        decide(voted(2), None, 2),
        Reason::MissingJournal { epoch: 2 },
    );
    // Created, then its blobs removed: the partition is still there, holding none.
    let out = deterministic::Runner::default().start(|ctx| async move {
        write_raw(&ctx, &voted(2)).await;
        let partition = journal_partition(&CHAIN, 2);
        ctx.open(&partition, b"0").await.unwrap();
        ctx.remove(&partition, Some(b"0")).await.unwrap();
        let mut record = Record::open(ctx.child("record")).await.unwrap();
        let decision = record.start(CHAIN, 2).await.unwrap();
        let (key, binding) = (record.has_key(), record.binding());
        drop(record);
        (
            decision,
            key,
            binding,
            contains(&raw_blobs(&ctx).await, &OLD),
        )
    });
    assert_retired(out, Reason::MissingJournal { epoch: 2 });
}

#[test]
fn start_on_new_epoch() {
    assert_votes(decide(voted(1), None, 2));
}

#[test]
fn start_with_journal_present() {
    assert_votes(decide(voted(2), Some(2), 2));
}

#[test]
fn start_with_no_vote_yet() {
    let entries = vec![(1, key_value(&OLD)), (2, binding_value(CHAIN, 0, 0))];
    assert_votes(decide(entries, None, 0));
}

#[test]
fn retire_reason_follows_k1_order() {
    // Another chain and an older epoch: step 3 comes first.
    let entries = vec![(1, key_value(&OLD)), (2, binding_value([1; 32], 1, 9))];
    assert_retired(decide(entries, None, 2), Reason::OtherChain);
}

#[test]
fn startup_exits_after_retirement() {
    assert_eq!(
        Reason::MissingJournal { epoch: 41 }.to_string(),
        "Consensus key retired (journal missing for epoch 41). This validator sits out until \
         key rotation arrives in M3, or until a testnet reset."
    );
}

#[test]
fn other_chain_comes_before_missing_journal() {
    let entries = vec![(1, key_value(&OLD)), (2, binding_value([1; 32], 1, 2))];
    assert_retired(decide(entries, None, 2), Reason::OtherChain);
}

#[test]
fn unvoted_key_starts_at_a_later_epoch_without_journal() {
    let entries = vec![(1, key_value(&OLD)), (2, binding_value(CHAIN, 0, 0))];
    assert_votes(decide(entries, None, 5));
}

/// K1 step 6: a non-empty journal for this epoch with an older BINDING means a vote may be
/// durable without its K3 write (a crash before it, and CW replays no vote at or below its
/// floor). BINDING records the epoch, with both syncs, before the key is returned.
#[test]
fn journal_with_older_binding_records_the_vote_at_start() {
    let unvoted = vec![(1, key_value(&OLD)), (2, binding_value(CHAIN, 0, 0))];
    let out = decide(unvoted, Some(0), 0);
    assert_eq!(out.2, Some(bound(1, 0)));
    assert_votes(out);
    let out = decide(voted(1), Some(2), 2);
    assert_eq!(out.2, Some(bound(1, 2)));
    assert_votes(out);
    // Without a journal for the epoch, nothing is written.
    let out = decide(voted(1), None, 2);
    assert_eq!(out.2, Some(bound(1, 1)));
}

/// The sequence the rule closes: the node votes (the journal is durable) and crashes before
/// K3's write; it restarts with a floor above that vote, so replay reports nothing, and stops
/// again before voting; then its journal is lost. Without the rule K1 would see `voted = 0`
/// and start the key, which could sign again in the views it voted in. With it, K1 retires.
#[test]
fn crash_stop_and_lost_journal_never_restart_the_key() {
    let journal = journal_partition(&CHAIN, 0);
    // The vote is durable in the journal; K3's write never landed.
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover({
        let journal = journal.clone();
        |ctx| async move {
            write_raw(
                &ctx,
                &[(1, key_value(&OLD)), (2, binding_value(CHAIN, 0, 0))],
            )
            .await;
            ctx.open(&journal, b"0").await.unwrap();
        }
    });
    // Restart: K1 starts the key, then the node stops before its next vote.
    let (_, checkpoint) =
        deterministic::Runner::from(checkpoint).start_and_recover(|ctx| async move {
            let mut record = Record::open(ctx.child("record")).await.unwrap();
            assert!(matches!(
                record.start(CHAIN, 0).await.unwrap(),
                Startup::Vote(_)
            ));
        });
    // The journal is lost, and the node starts again: the key never votes.
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        ctx.remove(&journal, None).await.unwrap();
        let mut record = Record::open(ctx.child("record")).await.unwrap();
        let decision = record.start(CHAIN, 0).await.unwrap();
        assert!(
            matches!(
                decision,
                Startup::Retired(Reason::MissingJournal { epoch: 0 })
            ),
            "{decision:?}"
        );
    });
}

fn bound(voted: u8, epoch: u64) -> Binding {
    Binding {
        chain_id: CHAIN,
        voted: voted == 1,
        last_voted_epoch: epoch,
    }
}
