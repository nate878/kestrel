//! Fixtures the proof-serving tests share: a shared store built from the execution crate's
//! seeded blocks, and the wallet's own checks of a reply.

use super::*;
use commonware_parallel::Sequential;
use commonware_runtime::Supervisor as _;
use commonware_storage::translator::EightCap;
use kestrel_execution::{
    state::{Key, Value},
    store::{Block, Published, testing::*},
};
use kestrel_protocol::{header::Header, receipts::Receipt};
use kestrel_wallet::proof::{ReceiptProof, StateProof};

pub(super) use kestrel_execution::store::testing::{Ctx, account, build, key, linear, run};

pub(super) type TestShared = Shared<Ctx, EightCap, Sequential>;
pub(super) type TestService = Service<Ctx, EightCap, Sequential>;

/// A store committed from genesis through `blocks[to]`, shared as the node shares it.
pub(super) async fn shared(ctx: &Ctx, blocks: &[Block], to: usize) -> TestShared {
    let store = TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
        .await
        .unwrap();
    Arc::new(AsyncRwLock::new(Some(extend(store, &blocks[1..=to]).await)))
}

/// Commits `blocks` the way the node does: exclusively, out of the shared slot and back.
pub(super) async fn commit(store: &TestShared, blocks: &[Block]) {
    let mut slot = store.write().await;
    let taken = slot.take().unwrap();
    *slot = Some(extend(taken, blocks).await);
}

pub(super) async fn published(store: &TestShared) -> Published {
    store.read().await.as_ref().unwrap().published()
}

/// The service and ingress over `store`.
pub(super) async fn service(ctx: &Ctx, store: &TestShared) -> (TestService, Ingress<Ctx>) {
    TestService::new(ctx.child("proofs"), store.clone(), published(store).await)
}

/// The receipt the wallet accepts from `reply` as receipt `index` of block `height` (H1).
pub(super) fn wallet_receipt(reply: &Reply, height: u64, index: u32) -> Option<Receipt> {
    let Reply::Proof { anchor, proof } = reply else {
        return None;
    };
    let anchor = Header::decode(anchor).ok()?;
    let verified = ReceiptProof::decode(proof)
        .ok()?
        .verify(&anchor, height, index)
        .ok()?;
    Some(verified.receipt)
}

/// The value (or absence) the wallet accepts from `reply` for `account` (S1).
pub(super) fn wallet_state(reply: &Reply, account: &Key) -> Option<Option<Value>> {
    let Reply::Proof { anchor, proof } = reply else {
        return None;
    };
    let anchor = Header::decode(anchor).ok()?;
    StateProof::decode(proof)
        .ok()?
        .verify(&anchor.state_root, account)
        .ok()
}

/// The height of the header a reply is anchored at.
pub(super) fn anchor_height(reply: &Reply) -> Option<u64> {
    let Reply::Proof { anchor, .. } = reply else {
        return None;
    };
    Header::decode(anchor).ok().map(|h| h.height)
}
