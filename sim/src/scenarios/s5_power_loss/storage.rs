//! S5 part 1's storage under a power cut: the tears P1 builds, each partition's synced contents,
//! and what the voter's journal replays from them.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use commonware_codec::Encode as _;
use commonware_consensus::Viewable as _;
use commonware_consensus::simplex::types::Artifact;
use commonware_consensus::types::View;
use commonware_cryptography::certificate::Verifier as _;
use commonware_runtime::buffer::paged::CacheRef;
use commonware_runtime::{Blob as _, ReadOptions, Storage as _, Supervisor as _, WriteOptions};
use commonware_storage::journal::segmented::variable::{Config as JConfig, Journal};
use commonware_utils::{NZU16, NZUsize};
use kestrel_consensus::scheme::Scheme;

use super::WRITE_BUFFER;
use crate::harness::{EPOCH, Sim};
use crate::ledger::D;
use crate::node;

/// What a power cut leaves of a write in flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Tear {
    Lost,
    Prefix,
    Subset,
}

/// A storage partition, blob by blob.
pub(super) type Blobs = Vec<(Vec<u8>, Vec<u8>)>;

/// `old` with the write that made `new` from it torn as `tear` leaves it. The write spans from
/// the first byte where they differ to the end of `new`. A prefix keeps its first half, and a
/// subset keeps its even bytes; every other byte stays as `old` had it, or zero past its end.
pub(super) fn torn(old: &[u8], new: &[u8], tear: Tear) -> Vec<u8> {
    let start = old
        .iter()
        .zip(new)
        .position(|(a, b)| a != b)
        .unwrap_or(old.len().min(new.len()));
    let half = start + (new.len().saturating_sub(start)) / 2;
    // A subset ends at its last kept byte, as CW's crash retention leaves a file.
    let last_even = start + (new.len().saturating_sub(start + 1)) / 2 * 2 + 1;
    let (len, kept): (usize, &dyn Fn(usize) -> bool) = match tear {
        Tear::Lost => (old.len(), &|_| false),
        Tear::Prefix => (old.len().max(half), &|i| i < half),
        Tear::Subset => (old.len().max(last_even), &|i| (i - start) % 2 == 0),
    };
    (0..len)
        .map(|i| {
            if i >= start && i < new.len() && kept(i) {
                new[i]
            } else {
                old.get(i).copied().unwrap_or(0)
            }
        })
        .collect()
}

/// Every blob of `old` and `new`, with the write between them torn as `tear` leaves it.
pub(super) fn torn_blobs(old: &Blobs, new: &Blobs, tear: Tear) -> Blobs {
    let names: BTreeSet<&Vec<u8>> = old.iter().chain(new).map(|(n, _)| n).collect();
    let find = |set: &Blobs, name: &Vec<u8>| {
        set.iter()
            .find(|(n, _)| n == name)
            .map(|(_, b)| b.clone())
            .unwrap_or_default()
    };
    names
        .into_iter()
        .map(|name| (name.clone(), torn(&find(old, name), &find(new, name), tear)))
        .collect()
}

/// A partition's synced contents, blob by blob; empty if the partition is missing.
pub(super) async fn durable(sim: &Sim, partition: &str) -> Blobs {
    let names = sim.context.scan(partition).await.unwrap_or_default();
    names
        .into_iter()
        .map(|name| {
            let bytes = sim
                .context
                .logical_blob(partition, &name)
                .unwrap_or_default();
            (name, bytes)
        })
        .collect()
}

/// Replaces a stopped member's `partition` with `blobs`, each written and synced.
pub(super) async fn install(sim: &Sim, partition: &str, blobs: &Blobs) {
    let _ = sim.context.remove(partition, None).await;
    for (name, bytes) in blobs {
        let (blob, _) = sim.context.open(partition, name).await.expect("open blob");
        blob.write_at(0, bytes.clone(), WriteOptions::default())
            .await
            .expect("write blob");
        blob.sync().await.expect("sync blob");
    }
}

/// One replayed journal artifact: its view, its signer and kind if it is a vote (with the
/// proposal's encoding, empty for a nullify), and its encoding.
pub(super) type Entry = (View, Option<(u32, Kind, Vec<u8>)>, Vec<u8>);

/// A vote's kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Notarize,
    Finalize,
    Nullify,
}

/// What the voter's journal replays from `blobs`, through CW's journal with the voter's
/// configuration, to the end of its recovery. It runs on a scratch copy, because replay repairs
/// a torn tail in place.
pub(super) async fn replayed(sim: &Sim, blobs: &Blobs) -> Vec<Entry> {
    static COPIES: AtomicUsize = AtomicUsize::new(0);
    let n = COPIES.fetch_add(1, Ordering::Relaxed);
    let partition = format!("s5-replay-{n}");
    install(sim, &partition, blobs).await;
    let label: &'static str = Box::leak(format!("s5_replay_{n}").into_boxed_str());
    let scheme: Scheme = sim.validators.scheme(0);
    let mut replay = Journal::<_, Artifact<Scheme, D>>::init(
        sim.context.child(label),
        JConfig {
            partition: partition.clone(),
            compression: None,
            codec_config: scheme.certificate_codec_config(),
            page_cache: CacheRef::new(NZU16!(1024), NZUsize!(10)),
            write_buffer: WRITE_BUFFER,
            replay_buffer: NZUsize!(1024 * 1024),
        },
        ReadOptions::DONT_CACHE,
    )
    .await
    .expect("open the journal copy");
    let mut out = Vec::new();
    while let Some(item) = replay.next().await {
        let (_, _, _, artifact) = item.expect("replay the journal copy");
        let vote = match &artifact {
            Artifact::Notarize(v) => Some((
                v.attestation.signer.get(),
                Kind::Notarize,
                v.proposal.encode().to_vec(),
            )),
            Artifact::Finalize(v) => Some((
                v.attestation.signer.get(),
                Kind::Finalize,
                v.proposal.encode().to_vec(),
            )),
            Artifact::Nullify(v) => Some((v.attestation.signer.get(), Kind::Nullify, Vec::new())),
            _ => None,
        };
        out.push((artifact.view(), vote, artifact.encode().to_vec()));
    }
    drop(replay.finish().expect("finish the journal copy's recovery"));
    let _ = sim.context.remove(&partition, None).await;
    out
}

/// The latest view in `node`'s durable journal: a vote there, sent again after a restart, is
/// not a new one.
pub(super) async fn journaled_view(sim: &Sim, node: usize) -> View {
    let blobs = durable(sim, &journal(node)).await;
    let entries = replayed(sim, &blobs).await;
    entries.iter().map(|(v, _, _)| *v).max().unwrap_or_default()
}

/// The earliest section an image of the voter's journal holds: the voter journals each view in
/// its own section and prunes whole sections, so no vote below it is expected.
pub(super) fn earliest_section(image: &Blobs) -> View {
    image
        .iter()
        .filter(|(_, bytes)| !bytes.is_empty())
        .filter_map(|(name, _)| <[u8; 8]>::try_from(name.as_slice()).ok())
        .map(|name| View::new(u64::from_be_bytes(name)))
        .min()
        .unwrap_or_default()
}

pub(super) fn blocks(node: usize) -> String {
    format!("blocks-{node}")
}

pub(super) fn journal(node: usize) -> String {
    node::partition(node, EPOCH)
}

/// The blocks `node`'s store holds whole: each blob that holds its own digest.
pub(super) async fn whole_blocks(sim: &Sim, node: usize) -> BTreeSet<D> {
    durable(sim, &blocks(node))
        .await
        .into_iter()
        .filter(|(name, bytes)| name == bytes)
        .filter_map(|(name, _)| <[u8; 32]>::try_from(name.as_slice()).ok().map(D::from))
        .collect()
}
