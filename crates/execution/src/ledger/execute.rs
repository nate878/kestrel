//! Transfer validity, effects, fees and receipts (execution spec V1, V3–V6, E1–E5, F1). V2's
//! `recent` window needs the block's ancestry and is checked by the store (`store::recent`).
//!
//! A block's transactions run in order on an overlay of its parent's state, so each check sees
//! the state the transactions before it left. The overlay is the block's changes: the final
//! value of every key it touched, each once (E5).

use super::records::{
    self, Account, BalanceLeaf, KeyRecord, RecordError, key_record_key, leaf_key,
};
use crate::{
    receipts::{Fields, Receipt},
    state::{self, Batch, Changes, Key, State, Value},
};
use commonware_cryptography::{Hasher as _, Sha256};
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use kestrel_crypto::{
    address::Address,
    composite::CompositePublicKey,
    context::{ChainId, CompositeContext, CompositeRole},
};
use kestrel_protocol::{
    genesis::{Genesis, chain_id},
    tx::{TRANSFER, Transaction},
};

const TIPS_TAG: &[u8] = b"KESTREL-TIPS";

/// The chain's parameters, all from its genesis (execution spec F2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    pub chain_id: ChainId,
    pub fee_per_byte: u64,
    pub sig_fee: u64,
    pub creation_fee: u64,
}

impl Params {
    pub fn of(genesis: &Genesis) -> Self {
        Self {
            chain_id: chain_id(&genesis.encode()),
            fee_per_byte: genesis.fee_per_byte,
            sig_fee: genesis.sig_fee,
            creation_fee: genesis.creation_fee,
        }
    }
}

/// A block's executed results: its changes (one batch, Q2) and its receipts in order (E4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Executed {
    pub changes: Changes,
    pub receipts: Vec<Receipt>,
}

/// Why a transaction is invalid, which makes its block invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// V1: another chain's transaction.
    ChainId,
    /// V3: the sender has no balance leaf.
    NoSender,
    /// V3: the nonce is not the sender's.
    Nonce { expected: u64 },
    /// V3: the sender's nonce is 2⁶⁴ − 1.
    NonceExhausted,
    /// V4: no keys are stored and none are supplied.
    KeysMissing,
    /// V4: keys are stored and more are supplied.
    KeysStored,
    /// V4: the supplied composite key does not decode.
    KeyInvalid,
    /// V4: the supplied keys do not hash to the sender (crypto A1).
    KeysNotSender,
    /// V5: the signature does not verify, both halves, under the sender's keys.
    Signature,
    /// V6: `max_fee_per_byte` is below the chain's rate.
    FeeCap { max: u64 },
    /// V6: the cost or the amount plus the cost overflows, or the recipient's balance would.
    Overflow,
    /// V6: the amount plus the cost exceeds the sender's balance.
    Insufficient { balance: u64, needed: u64 },
}

/// The transaction at `index` is invalid; `index` equal to the transaction count is the
/// block's tip credit, whose overflow makes the block invalid too (E3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub index: usize,
    pub reason: Reason,
}

/// A storage fault, or stored records that are corrupt: either stops the node.
#[derive(Debug)]
pub enum Error {
    State(state::Error),
    /// A1: `account`'s stored records are malformed or disagree.
    Corrupt {
        account: Address,
        error: RecordError,
    },
    /// The block's payout has no balance leaf, though genesis creates every payout's.
    PayoutMissing(Address),
}

/// The state a block runs on: its parent's staged batch, read through to the applied state,
/// or the applied state itself when the parent is the committed block.
pub struct View<'a, E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    pub state: &'a State<E, T, S>,
    pub parent: Option<&'a Batch<S>>,
}

impl<E, T, S> View<'_, E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// `address`'s records on this view, read together so that any disagreement is caught
    /// (A1): pool admission's read at the published tip (network T2).
    pub async fn account(&self, address: &Address) -> Result<Option<Account>, Error> {
        let (leaf, keys) = (leaf_key(address), key_record_key(address));
        let leaf = self
            .state
            .get_at(self.parent, &leaf)
            .await
            .map_err(Error::State)?;
        let keys = self
            .state
            .get_at(self.parent, &keys)
            .await
            .map_err(Error::State)?;
        records::account(address, leaf.as_deref(), keys.as_deref()).map_err(|error| {
            Error::Corrupt {
                account: *address,
                error,
            }
        })
    }
}

/// The block's own writes on top of its [`View`].
struct Overlay<'a, E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    view: &'a View<'a, E, T, S>,
    writes: Changes,
}

impl<E, T, S> Overlay<'_, E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    async fn get(&self, key: &Key) -> Result<Option<Value>, Error> {
        match self.writes.get(key) {
            Some(value) => Ok(value.clone()),
            None => (self.view.state)
                .get_at(self.view.parent, key)
                .await
                .map_err(Error::State),
        }
    }

    /// The account's records, read together so that any disagreement is caught (A1).
    async fn account(&self, address: &Address) -> Result<Option<Account>, Error> {
        let leaf = self.get(&leaf_key(address)).await?;
        let keys = self.get(&key_record_key(address)).await?;
        records::account(address, leaf.as_deref(), keys.as_deref()).map_err(|error| {
            Error::Corrupt {
                account: *address,
                error,
            }
        })
    }

    fn put_leaf(&mut self, address: &Address, leaf: BalanceLeaf) {
        self.writes.insert(leaf_key(address), Some(leaf.encode()));
    }
}

/// F1: `tx_len × fee_per_byte + sig_fee + tip`, plus `creation_fee` when the recipient has no
/// balance leaf. `None` on overflow.
pub fn cost(params: &Params, tx: &Transaction, creates_recipient: bool) -> Option<u64> {
    let bytes = u64::try_from(tx.encoded_len()).ok()?;
    let cost = bytes
        .checked_mul(params.fee_per_byte)?
        .checked_add(params.sig_fee)?
        .checked_add(tx.tip)?;
    if creates_recipient {
        cost.checked_add(params.creation_fee)
    } else {
        Some(cost)
    }
}

/// Executes a block's transactions at `height` on `view`, and credits the block's tips to
/// `payout`. The outer error stops the node; the inner one makes the block invalid.
pub async fn execute<E, T, S>(
    view: &View<'_, E, T, S>,
    params: &Params,
    height: u64,
    txs: &[Transaction],
    payout: &Address,
) -> Result<Result<Executed, Invalid>, Error>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    let mut execution = Execution::new(view, params, height, payout).await?;
    for (index, tx) in txs.iter().enumerate() {
        if let Err(reason) = execution.push(tx).await? {
            return Ok(Err(Invalid { index, reason }));
        }
    }
    execution.finish().await
}

/// A block's execution one transaction at a time, on the running state: [`execute`] refuses
/// the block at the first invalid transaction, and the builder skips it (BP2).
pub struct Execution<'a, E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    overlay: Overlay<'a, E, T, S>,
    params: &'a Params,
    height: u64,
    payout: &'a Address,
    receipts: Vec<Receipt>,
    tips: u64,
}

impl<'a, E, T, S> Execution<'a, E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Starts a block at `height` on `view`, whose tips go to `payout`.
    pub async fn new(
        view: &'a View<'a, E, T, S>,
        params: &'a Params,
        height: u64,
        payout: &'a Address,
    ) -> Result<Self, Error> {
        let overlay = Overlay {
            view,
            writes: Changes::new(),
        };
        // Genesis creates every payout's leaf and M1 never deletes one. It is checked first, so
        // that no transfer to it can recreate a missing one and hide the corruption.
        if overlay.account(payout).await?.is_none() {
            return Err(Error::PayoutMissing(*payout));
        }
        Ok(Self {
            overlay,
            params,
            height,
            payout,
            receipts: Vec::new(),
            tips: 0,
        })
    }

    /// Runs `tx` on the running state. On `Err` nothing changes. A tip that would overflow
    /// the block's tip sum is `Overflow`, after the transfer's own reads and checks.
    pub async fn push(&mut self, tx: &Transaction) -> Result<Result<(), Reason>, Error> {
        match apply(&mut self.overlay, self.params, tx, self.tips).await? {
            Ok((receipt, tips)) => {
                self.receipts.push(receipt);
                self.tips = tips;
                Ok(Ok(()))
            }
            Err(reason) => Ok(Err(reason)),
        }
    }

    /// Credits the tips to the payout once, after the last transaction (E3), and ends with the
    /// tip receipt when any was paid (E4). An overflow there is `Invalid` at the transaction
    /// count.
    pub async fn finish(mut self) -> Result<Result<Executed, Invalid>, Error> {
        if self.tips > 0 {
            let mut leaf = match self.overlay.account(self.payout).await? {
                Some(account) => account.leaf,
                None => return Err(Error::PayoutMissing(*self.payout)),
            };
            leaf.balance = match leaf.balance.checked_add(self.tips) {
                Some(balance) => balance,
                None => {
                    return Ok(Err(Invalid {
                        index: self.receipts.len(),
                        reason: Reason::Overflow,
                    }));
                }
            };
            self.overlay.put_leaf(self.payout, leaf);
            self.receipts
                .push(tip_receipt(self.height, self.payout, self.tips));
        }
        Ok(Ok(Executed {
            changes: self.overlay.writes,
            receipts: self.receipts,
        }))
    }
}

/// One transfer's checks (V1, V3–V6) and effects (E1, E2) on the running state, and its
/// receipt (E4), with the block's tip sum after it. Writes nothing unless every check passes,
/// the tip sum's included: a tip that overflows `tips` is `Overflow` (E3).
async fn apply<E, T, S>(
    overlay: &mut Overlay<'_, E, T, S>,
    params: &Params,
    tx: &Transaction,
    tips: u64,
) -> Result<Result<(Receipt, u64), Reason>, Error>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    if tx.chain_id != params.chain_id {
        return Ok(Err(Reason::ChainId));
    }
    let Some(sender) = overlay.account(&tx.sender).await? else {
        return Ok(Err(Reason::NoSender));
    };
    if tx.nonce != sender.leaf.nonce {
        return Ok(Err(Reason::Nonce {
            expected: sender.leaf.nonce,
        }));
    }
    // V3: the nonce must be below 2⁶⁴ − 1, so that it can rise.
    let Some(next_nonce) = tx.nonce.checked_add(1) else {
        return Ok(Err(Reason::NonceExhausted));
    };
    if let Err(reason) = authorize(params, &sender, tx)? {
        return Ok(Err(reason));
    }
    if tx.max_fee_per_byte < params.fee_per_byte {
        return Ok(Err(Reason::FeeCap {
            max: tx.max_fee_per_byte,
        }));
    }
    let recipient = tx.transfer.recipient;
    let existing = if recipient == tx.sender {
        Some(sender.leaf)
    } else {
        overlay
            .account(&recipient)
            .await?
            .map(|account| account.leaf)
    };
    let Some(cost) = cost(params, tx, existing.is_none()) else {
        return Ok(Err(Reason::Overflow));
    };
    let Some(needed) = tx.transfer.amount.checked_add(cost) else {
        return Ok(Err(Reason::Overflow));
    };
    let Some(balance) = sender.leaf.balance.checked_sub(needed) else {
        return Ok(Err(Reason::Insufficient {
            balance: sender.leaf.balance,
            needed,
        }));
    };
    // After a valid transfer the sender's keys are stored, whether they were already or were
    // supplied now (V4, E1). The recipient starts from the sender's new leaf when they are the
    // same account, so a transfer to oneself changes only the fee and the nonce (E2).
    let sender_leaf = BalanceLeaf {
        balance,
        nonce: next_nonce,
        has_keys: true,
    };
    let mut credited = match existing {
        _ if recipient == tx.sender => sender_leaf,
        Some(leaf) => leaf,
        None => BalanceLeaf {
            balance: 0,
            nonce: 0,
            has_keys: false,
        },
    };
    let Some(credit) = credited.balance.checked_add(tx.transfer.amount) else {
        return Ok(Err(Reason::Overflow));
    };
    credited.balance = credit;
    let Some(tips) = tips.checked_add(tx.tip) else {
        return Ok(Err(Reason::Overflow));
    };
    overlay.put_leaf(&tx.sender, sender_leaf);
    if let Some(keys) = &tx.keys {
        let record = KeyRecord {
            public_key: keys.public_key,
            recovery: keys.recovery,
        };
        overlay
            .writes
            .insert(key_record_key(&tx.sender), Some(record.encode()));
    }
    overlay.put_leaf(&recipient, credited);
    let receipt = Fields {
        tx_id: tx.id(),
        status: 0,
        tx_type: TRANSFER,
        sender: *tx.sender.hash(),
        sender_nonce: tx.nonce,
        fee_paid: cost,
        recipient: *recipient.hash(),
        amount: tx.transfer.amount,
        reference: tx.transfer.reference,
    }
    .encode();
    Ok(Ok((receipt, tips)))
}

/// V4 and V5: `tx`'s signature verifies, both halves, under `sender`'s stored keys or the keys
/// it supplies, which must hash to the sender. Block execution and pool admission (network T3)
/// share it. Stored keys that no longer decode are corruption.
pub fn authorize(
    params: &Params,
    sender: &Account,
    tx: &Transaction,
) -> Result<Result<(), Reason>, Error> {
    let key = match spending_key(sender, tx) {
        Ok(key) => key,
        Err(Some(reason)) => return Ok(Err(reason)),
        Err(None) => {
            return Err(Error::Corrupt {
                account: tx.sender,
                error: RecordError::KeyInvalid,
            });
        }
    };
    let ctx = CompositeContext::new(CompositeRole::Tx, &params.chain_id);
    if key.verify(&ctx, &tx.message(), &tx.signature).is_err() {
        return Ok(Err(Reason::Signature));
    }
    Ok(Ok(()))
}

/// V4: the key the signature must verify under: the stored one, or the supplied one that
/// hashes to the sender. `Err(None)` means stored keys that no longer decode: corruption.
fn spending_key(sender: &Account, tx: &Transaction) -> Result<CompositePublicKey, Option<Reason>> {
    match (&sender.keys, &tx.keys) {
        (Some(stored), None) => {
            CompositePublicKey::from_bytes(&stored.public_key).map_err(|_| None)
        }
        (Some(_), Some(_)) => Err(Some(Reason::KeysStored)),
        (None, None) => Err(Some(Reason::KeysMissing)),
        (None, Some(keys)) => {
            let key = CompositePublicKey::from_bytes(&keys.public_key)
                .map_err(|_| Some(Reason::KeyInvalid))?;
            if Address::wallet_account_from_fingerprint(&key, &keys.recovery) != tx.sender {
                return Err(Some(Reason::KeysNotSender));
            }
            Ok(key)
        }
    }
}

/// The block's tip receipt (execution spec, Receipt): `H("KESTREL-TIPS", height)`, type 0, no
/// sender, the payout as recipient and the tips as amount.
fn tip_receipt(height: u64, payout: &Address, tips: u64) -> Receipt {
    Fields {
        tx_id: Sha256::hash(&[TIPS_TAG, &height.to_be_bytes()]).0,
        status: 0,
        tx_type: 0,
        sender: [0; 32],
        sender_nonce: 0,
        fee_paid: 0,
        recipient: *payout.hash(),
        amount: tips,
        reference: 0,
    }
    .encode()
}
