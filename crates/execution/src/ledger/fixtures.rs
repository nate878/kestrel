//! Fixtures shared by the ledger's tests: funded wallets on a small state, signed transfers,
//! and readers for accounts and receipts.

use super::execute::{Executed, Invalid, Params, View, execute};
use super::records::{self, Account, BalanceLeaf, key_record_key, leaf_key};
use crate::{
    receipts::Receipt,
    state::{Batch, Changes, Layout, State},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;
use kestrel_crypto::{
    address::Address,
    composite::{CompositePurpose, CompositeSigningKey, SIGNATURE_LEN},
    context::{ChainId, CompositeContext, CompositeRole},
};
use kestrel_protocol::tx::{Keys, Transaction, Transfer};

pub(super) type Ctx = deterministic::Context;
pub(super) type TestState = State<Ctx, EightCap, Sequential>;

pub(super) const CHAIN: ChainId = ChainId([0xc4; 32]);
pub(super) const PARAMS: Params = Params {
    chain_id: CHAIN,
    fee_per_byte: 1_000,
    sig_fee: 100_000,
    creation_fee: 30_000_000,
};
pub(crate) const FUNDS: u64 = 1_000_000_000_000;
pub(super) const HEIGHT: u64 = 7;
/// F2's plain transfer: 2,662 bytes × 1,000 + 100,000.
pub(super) const PLAIN: u64 = 2_762_000;
/// A first send carries 1,378 bytes of keys more.
pub(super) const FIRST: u64 = PLAIN + 1_378_000;

pub(super) fn run<F: Future<Output = ()>>(f: impl FnOnce(Ctx) -> F) {
    deterministic::Runner::default().start(f)
}

pub(crate) struct Wallet {
    pub(crate) key: CompositeSigningKey,
    pub(crate) recovery: [u8; 32],
    pub(crate) address: Address,
}

pub(crate) fn wallet(i: u8) -> Wallet {
    let key =
        CompositeSigningKey::from_bytes(&[i + 1; 64], CompositePurpose::AccountSpending).unwrap();
    let recovery = [0x9a; 32];
    let address = Address::wallet_account_from_fingerprint(&key.public_key(), &recovery);
    Wallet {
        key,
        recovery,
        address,
    }
}

pub(super) fn payout() -> Address {
    Address::from_hash([0xfe; 32])
}

pub(crate) fn fresh(i: u8) -> Address {
    Address::from_hash([i; 32])
}

pub(super) fn leaf(balance: u64, nonce: u64) -> BalanceLeaf {
    BalanceLeaf {
        balance,
        nonce,
        has_keys: false,
    }
}

/// A state with `leaves`, created as genesis under prefix `label`.
pub(super) async fn state_with(
    ctx: &Ctx,
    label: &str,
    leaves: &[(Address, BalanceLeaf)],
) -> TestState {
    let changes: Changes = leaves
        .iter()
        .map(|(a, l)| (leaf_key(a), Some(l.encode())))
        .collect();
    state_raw(ctx, label, &changes).await
}

/// A state holding exactly `changes`, created as genesis under prefix `label`.
pub(super) async fn state_raw(ctx: &Ctx, label: &str, changes: &Changes) -> TestState {
    let layout = Layout {
        prefix: label.into(),
        translator: EightCap,
        strategy: Sequential,
    };
    State::create(ctx.child("state"), &layout, changes)
        .await
        .unwrap()
}

/// Wallets 0–2 funded, without keys yet, and the payout at zero.
pub(super) async fn state(ctx: &Ctx, label: &str) -> TestState {
    let mut leaves: Vec<_> = (0..3)
        .map(|i| (wallet(i).address, leaf(FUNDS, 0)))
        .collect();
    leaves.push((payout(), leaf(0, 0)));
    state_with(ctx, label, &leaves).await
}

pub(crate) fn sign(w: &Wallet, tx: &mut Transaction) {
    let ctx = CompositeContext::new(CompositeRole::Tx, &tx.chain_id);
    tx.signature = w.key.sign(&ctx, &tx.message()).unwrap();
}

/// A signed transfer from `w`; `keys` supplies its first-send keys.
pub(crate) fn tx(
    w: &Wallet,
    nonce: u64,
    to: Address,
    amount: u64,
    tip: u64,
    keys: bool,
) -> Transaction {
    let mut tx = Transaction {
        chain_id: CHAIN,
        sender: w.address,
        nonce,
        recent: Digest::from([0x5e; 32]),
        max_fee_per_byte: PARAMS.fee_per_byte,
        tip,
        keys: keys.then(|| Keys {
            public_key: *w.key.public_key().as_bytes(),
            recovery: w.recovery,
        }),
        transfer: Transfer {
            recipient: to,
            amount,
            reference: 42,
        },
        signature: [0; SIGNATURE_LEN],
    };
    sign(w, &mut tx);
    tx
}

pub(super) async fn exec_to(
    s: &TestState,
    parent: Option<&Batch<Sequential>>,
    txs: &[Transaction],
    to: &Address,
) -> Result<Executed, Invalid> {
    execute(&View { state: s, parent }, &PARAMS, HEIGHT, txs, to)
        .await
        .unwrap()
}

pub(super) async fn exec(s: &TestState, txs: &[Transaction]) -> Result<Executed, Invalid> {
    exec_to(s, None, txs, &payout()).await
}

pub(super) fn refused(result: Result<Executed, Invalid>) -> Invalid {
    result.expect_err("the block is invalid")
}

/// `a`'s records after the block (the block staged on the applied state), or before it.
pub(super) async fn read(s: &TestState, after: Option<&Executed>, a: &Address) -> Option<Account> {
    let batch = match after {
        Some(ex) => Some(s.stage(None, &ex.changes).await.unwrap()),
        None => None,
    };
    let leaf = s.get_at(batch.as_ref(), &leaf_key(a)).await.unwrap();
    let keys = s.get_at(batch.as_ref(), &key_record_key(a)).await.unwrap();
    records::account(a, leaf.as_deref(), keys.as_deref()).unwrap()
}

pub(super) async fn balance(s: &TestState, after: Option<&Executed>, a: &Address) -> u64 {
    read(s, after, a).await.map_or(0, |acc| acc.leaf.balance)
}

pub(super) fn u64_at(r: &Receipt, at: usize) -> u64 {
    u64::from_be_bytes(r[at..at + 8].try_into().unwrap())
}
pub(super) fn sender_of(r: &Receipt) -> &[u8] {
    &r[36..68]
}
pub(super) fn recipient_of(r: &Receipt) -> &[u8] {
    &r[84..116]
}
pub(super) fn fee_of(r: &Receipt) -> u64 {
    u64_at(r, 76)
}
