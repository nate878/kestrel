//! Artifacts a scenario makes itself, as any member, since the simulation holds every key:
//! proposals, votes, certificates, and artifacts planted in a member's voter journal.

use commonware_consensus::simplex::types::{
    Artifact, Finalization, Finalize, Notarization, Notarize, Proposal,
};
use commonware_consensus::types::{Epoch, Round, View};
use commonware_cryptography::certificate::Verifier as _;
use commonware_cryptography::{Hasher as _, Sha256};
use commonware_parallel::Sequential;
use commonware_runtime::buffer::paged::CacheRef;
use commonware_runtime::{ReadOptions, Supervisor as _, deterministic};
use commonware_storage::journal::segmented::variable::{Config as JournalConfig, Journal};
use commonware_utils::{NZU16, NZUsize, non_empty};
use kestrel_consensus::scheme::Scheme;

use crate::committee::Validators;
use crate::ledger::D;
use crate::node;

/// A proposal for `view` on `parent` whose payload is the hash of `tag`.
pub fn proposal(epoch: Epoch, view: u64, parent: u64, tag: &[u8]) -> Proposal<D> {
    Proposal::new(
        Round::new(epoch, View::new(view)),
        View::new(parent),
        Sha256::hash(&[tag]),
    )
}

pub fn notarize(
    validators: &Validators,
    signer: usize,
    proposal: &Proposal<D>,
) -> Notarize<Scheme, D> {
    Notarize::sign(&validators.scheme(signer), proposal.clone()).expect("member signs")
}

pub fn finalize(
    validators: &Validators,
    signer: usize,
    proposal: &Proposal<D>,
) -> Finalize<Scheme, D> {
    Finalize::sign(&validators.scheme(signer), proposal.clone()).expect("member signs")
}

/// A notarization of `proposal` signed by `signers`.
pub fn notarization(
    validators: &Validators,
    signers: impl IntoIterator<Item = usize>,
    proposal: &Proposal<D>,
) -> Notarization<Scheme, D> {
    let votes: Vec<_> = signers
        .into_iter()
        .map(|i| notarize(validators, i, proposal))
        .collect();
    Notarization::from_notarizes(
        &validators.scheme(0),
        non_empty![@votes.iter()],
        &Sequential,
    )
    .expect("assembles")
}

/// A finalization of `proposal` signed by `signers`.
pub fn finalization(
    validators: &Validators,
    signers: impl IntoIterator<Item = usize>,
    proposal: &Proposal<D>,
) -> Finalization<Scheme, D> {
    let votes: Vec<_> = signers
        .into_iter()
        .map(|i| finalize(validators, i, proposal))
        .collect();
    Finalization::from_finalizes(
        &validators.scheme(0),
        non_empty![@votes.iter()],
        &Sequential,
    )
    .expect("assembles")
}

/// Appends `artifacts` to member `index`'s voter journal for `epoch`, with the configuration
/// the voter opens it with (CW `voter/actor.rs:1071-1084`), and syncs it.
pub async fn plant(
    context: &deterministic::Context,
    validators: &Validators,
    index: usize,
    epoch: Epoch,
    artifacts: &[Artifact<Scheme, D>],
) {
    let codec_config = validators.scheme(index).certificate_codec_config();
    let mut journal = Journal::<_, Artifact<Scheme, D>>::init(
        context.child("plant"),
        JournalConfig {
            partition: node::partition(index, epoch),
            compression: None,
            codec_config,
            page_cache: CacheRef::new(NZU16!(1024), NZUsize!(10)),
            write_buffer: NZUsize!(1024 * 1024),
            replay_buffer: NZUsize!(1024 * 1024),
        },
        ReadOptions::DONT_CACHE,
    )
    .await
    .expect("open journal")
    .finish()
    .expect("replay journal");
    for artifact in artifacts {
        let view = artifact_view(artifact);
        (journal, _, _) = journal.append(view, artifact).await.expect("append");
    }
    journal.sync_all().await.expect("sync journal");
}

fn artifact_view(artifact: &Artifact<Scheme, D>) -> u64 {
    use commonware_consensus::Viewable as _;
    artifact.view().get()
}
