//! The genesis state and header (execution spec, Genesis state; protocol spec, Genesis), and
//! the genesis committee's admission for consensus (consensus W1, protocol P5).

use crate::{
    ledger::records::{BalanceLeaf, KeyRecord, key_record_key, leaf_key},
    receipts,
    state::Changes,
};
use commonware_cryptography::sha256::Digest;
use kestrel_consensus::{
    committee::{AdmittedCommittee, CommitteeError, Member},
    key::ValidatorKey,
};
use kestrel_crypto::context::Suite;
use kestrel_protocol::{
    block::tx_root,
    genesis::{self as body, Genesis},
    header::HeaderM1,
};

/// Why a genesis is refused: its body fails [`Genesis::decode`], or its committee cannot run
/// consensus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenesisError {
    /// The body fails P5's body checks or P2's bounds.
    Body(body::GenesisError),
    /// The committee record's head fails, or its members do not fill it.
    Record(body::GenesisError),
    /// The member at `index` has a suite other than `0x0001`.
    MemberSuite { index: usize, suite: u16 },
    /// The member at `index` has a composite key that does not decode.
    MemberKey { index: usize },
    /// The committee fails W1.
    Committee(CommitteeError),
}

/// Admits the genesis committee for consensus (W1, P5).
pub fn admit(genesis: &Genesis) -> Result<AdmittedCommittee, GenesisError> {
    AdmittedCommittee::admit(members(genesis)?).map_err(GenesisError::Committee)
}

/// The committee record's members as consensus keys, in record order.
pub(crate) fn members(genesis: &Genesis) -> Result<Vec<Member>, GenesisError> {
    genesis
        .members()
        .map_err(GenesisError::Record)?
        .into_iter()
        .enumerate()
        .map(|(index, m)| {
            if m.suite != Suite::Composite.id() {
                return Err(GenesisError::MemberSuite {
                    index,
                    suite: m.suite,
                });
            }
            let key = ValidatorKey::from_bytes(&m.public_key)
                .map_err(|_| GenesisError::MemberKey { index })?;
            Ok(Member {
                key,
                weight: m.weight,
            })
        })
        .collect()
}

/// The genesis state: each account's balance leaf with nonce 0 and, where its entry carries
/// keys, its key record; a payout absent from the accounts gets a leaf with balance 0.
pub fn changes(genesis: &Genesis) -> Changes {
    let mut changes = Changes::new();
    for account in &genesis.accounts {
        let leaf = BalanceLeaf {
            balance: account.balance,
            nonce: 0,
            has_keys: account.keys.is_some(),
        };
        changes.insert(leaf_key(&account.address), Some(leaf.encode()));
        if let Some(keys) = &account.keys {
            let record = KeyRecord {
                public_key: keys.public_key,
                recovery: keys.recovery,
            };
            changes.insert(key_record_key(&account.address), Some(record.encode()));
        }
    }
    let empty = BalanceLeaf {
        balance: 0,
        nonce: 0,
        has_keys: false,
    };
    for payout in &genesis.payouts {
        changes
            .entry(leaf_key(payout))
            .or_insert_with(|| Some(empty.encode()));
    }
    changes
}

/// The genesis header (protocol spec, Genesis): height 0, epoch 0, the genesis time, a zero
/// parent, empty transaction and receipt roots, `state_root` (scheme 1 of the genesis state's
/// root), the history root of zero leaves, the committee record's hash and a zero
/// `context_digest`.
pub fn header(genesis: &Genesis, state_root: Digest, history_root: Digest) -> HeaderM1 {
    let zero = Digest::from([0; 32]);
    HeaderM1 {
        chain_id: body::chain_id(&genesis.encode()),
        height: 0,
        epoch: 0,
        timestamp_ms: genesis.time_ms,
        parent: zero,
        tx_root: tx_root(&[]),
        receipts_root: receipts::root(&[]),
        state_root,
        history_root,
        next_committee: body::committee_hash(&genesis.committee_record),
        context_digest: zero,
    }
}
