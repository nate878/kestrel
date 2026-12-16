//! Anchor acceptance under the genesis committee (wallet-trust E1, E2, E4; M2's single epoch,
//! L = 2⁶³). The pins come from the genesis alone (X1a): its `chain_id`, its committee and the
//! genesis header derived from it.

use commonware_cryptography::sha256::Digest;
use kestrel_consensus::finalization::verify_finalization;
use kestrel_consensus::scheme::CommitteeVerifier;
use kestrel_crypto::context::ChainId;
use kestrel_protocol::genesis::{EPOCH_LENGTH_M1, Genesis, chain_id, committee_hash};
use kestrel_protocol::header::{HeaderError, HeaderM1};

/// What a wallet trusts for one chain: the genesis body's `chain_id` and committee, and the
/// genesis header (X1a).
#[derive(Clone, Debug)]
pub struct Pins {
    chain_id: ChainId,
    verifier: CommitteeVerifier,
    members: usize,
    genesis: HeaderM1,
}

/// Why a genesis cannot be pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PinError {
    /// The body fails protocol P5's checks or consensus W1.
    Genesis(String),
    /// The header does not decode.
    Header(HeaderError),
    /// The header is not this body's genesis header (protocol P5), naming the first field found.
    NotGenesis(&'static str),
}

impl Pins {
    /// Pins the genesis body and its genesis header. Every header field the body fixes without
    /// its state is checked: the chain, height and epoch 0, the genesis time, a zero parent and
    /// context, the empty transaction, receipt and history roots, and the committee record's
    /// hash. The state root comes from the genesis state, which only a store built from the body
    /// derives (protocol P5); the caller derives the header that way.
    pub fn new(body: &[u8], genesis_header: &[u8]) -> Result<Self, PinError> {
        let genesis = Genesis::decode(body).map_err(|e| PinError::Genesis(format!("{e:?}")))?;
        let committee = kestrel_execution::genesis::admit(&genesis)
            .map_err(|e| PinError::Genesis(format!("{e:?}")))?;
        let chain_id = chain_id(body);
        let header = HeaderM1::decode(genesis_header).map_err(PinError::Header)?;
        let zero = Digest::from([0; 32]);
        let checks = [
            ("chain_id", header.chain_id == chain_id),
            ("height", header.height == 0),
            ("epoch", header.epoch == 0),
            ("timestamp_ms", header.timestamp_ms == genesis.time_ms),
            ("parent", header.parent == zero),
            ("context_digest", header.context_digest == zero),
            (
                "tx_root",
                header.tx_root == kestrel_protocol::block::tx_root(&[]),
            ),
            (
                "receipts_root",
                header.receipts_root == kestrel_protocol::receipts::root(&[]),
            ),
            (
                "history_root",
                Some(header.history_root) == empty_history_root(),
            ),
            (
                "next_committee",
                header.next_committee == committee_hash(&genesis.committee_record),
            ),
        ];
        if let Some((field, _)) = checks.iter().find(|(_, ok)| !ok) {
            return Err(PinError::NotGenesis(field));
        }
        Ok(Self {
            verifier: CommitteeVerifier::new(&chain_id, committee.committee()),
            members: committee.committee().members().len(),
            chain_id,
            genesis: header,
        })
    }

    pub fn chain_id(&self) -> &ChainId {
        &self.chain_id
    }

    pub fn genesis(&self) -> &HeaderM1 {
        &self.genesis
    }

    /// The genesis committee's size: the most composite verifications one finalization costs
    /// (B2).
    pub fn committee_size(&self) -> usize {
        self.members
    }
}

/// The history root of no leaves, which every genesis header carries (storage M1).
pub(crate) fn empty_history_root() -> Option<Digest> {
    use commonware_storage::merkle::{Location, hasher::Hasher as _};
    use kestrel_execution::history::{Family, INACTIVE_PEAKS, hasher};
    hasher()
        .root(Location::<Family>::new(0), INACTIVE_PEAKS, &[] as &[Digest])
        .ok()
}

/// The anchor state (A, k): the latest accepted header and its digest. M2 has one epoch, so K is
/// always the genesis committee and k is 0; `origin` is always zero (Definitions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub header: HeaderM1,
    pub digest: Digest,
}

/// Why a candidate is not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    /// Not a HeaderV1 of M1 (E1).
    Header(HeaderError),
    /// Another chain's header (E1, X1): its node is skipped.
    OtherChain,
    /// E1's epoch mapping or committee boundary fails, naming which.
    Shape(&'static str),
    /// Not above the anchor's height or time (E4 step 2): its node is behind.
    Lower,
    /// The evidence fails E2: a bad certificate, another block, or another epoch than k's.
    Evidence,
    /// A terminal header, whose handoff is M3's (E3, E5).
    Terminal,
    /// A verified second digest at the anchor's height (C5): commit nothing, stop.
    Alarm,
}

impl Anchor {
    /// The anchor a chain starts from: its pinned genesis header.
    pub fn genesis(pins: &Pins) -> Self {
        Self {
            header: pins.genesis,
            digest: pins.genesis.digest(),
        }
    }

    /// E4 for finalization evidence under the genesis committee (k = 0): `Some` higher anchor,
    /// which the caller commits (W2) before using it, or `None` for the anchor itself (a no-op,
    /// E4 step 2). The anchor is always usable in M2 (no window before M3, no suspension without trust updates; E4 step 0).
    /// Cheap checks run first. A candidate at the anchor's height alarms only once its evidence
    /// verifies, so no node can raise the alarm without a quorum's signatures.
    pub fn accept(
        &self,
        pins: &Pins,
        header: &[u8],
        finalization: &[u8],
    ) -> Result<Option<Anchor>, Reject> {
        let candidate = HeaderM1::decode(header).map_err(Reject::Header)?;
        well_formed(pins, &candidate)?;
        let digest = candidate.digest();
        if candidate.height < self.header.height {
            return Err(Reject::Lower);
        }
        if candidate.height == self.header.height && digest == self.digest {
            return Ok(None);
        }
        let higher = candidate.height > self.header.height;
        if higher && candidate.timestamp_ms <= self.header.timestamp_ms {
            return Err(Reject::Lower);
        }
        evidence(pins, &candidate, &digest, finalization)?;
        if !higher {
            return Err(Reject::Alarm);
        }
        if candidate.height == last_of_epoch(candidate.epoch) {
            return Err(Reject::Terminal);
        }
        Ok(Some(Self {
            header: candidate,
            digest,
        }))
    }
}

/// The last height of epoch `e` under L = 2⁶³: last(e) = (e + 1)·L − 1.
fn last_of_epoch(e: u64) -> u64 {
    (u128::from(e) + 1)
        .saturating_mul(u128::from(EPOCH_LENGTH_M1))
        .saturating_sub(1)
        .try_into()
        .unwrap_or(u64::MAX)
}

/// E1: the pinned chain, the canonical epoch, and a committee exactly at a boundary. (M1's
/// decoder already fixes version 1 and the length.)
fn well_formed(pins: &Pins, h: &HeaderM1) -> Result<(), Reject> {
    if h.chain_id != pins.chain_id {
        return Err(Reject::OtherChain);
    }
    if h.epoch != h.height / EPOCH_LENGTH_M1 {
        return Err(Reject::Shape("epoch"));
    }
    let boundary = h.height == 0 || h.height == last_of_epoch(h.epoch);
    if (h.next_committee != Digest::from([0; 32])) != boundary {
        return Err(Reject::Shape("next_committee"));
    }
    Ok(())
}

/// E2 under the genesis committee: H's epoch is k = 0, the round's epoch is k, the payload's
/// block is H's digest, and the certificate verifies (Patch 2's weighted check).
fn evidence(pins: &Pins, h: &HeaderM1, digest: &Digest, finalization: &[u8]) -> Result<(), Reject> {
    if h.epoch != 0 {
        return Err(Reject::Evidence);
    }
    match verify_finalization(finalization, &pins.verifier) {
        Some(f) if f.epoch == 0 && f.block == *digest => Ok(()),
        _ => Err(Reject::Evidence),
    }
}

#[cfg(test)]
#[path = "anchor_tests.rs"]
pub(crate) mod tests;
