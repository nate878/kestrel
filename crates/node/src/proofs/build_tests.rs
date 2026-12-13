//! P3, P5: replies built from copied inputs are bounded and checked before they are sent.

use super::{tests::*, *};
use kestrel_protocol::header::HEADER_MAX;
use kestrel_wallet::proof::{BODY_MAX, HEAD_BYTES, RECEIPT_PROOF_MAX};

/// Inputs altered after they are read fail the node's own check, so nothing is built: a
/// receipt that is not in the block's tree, or a state root the header does not bind.
#[test]
fn self_check_rejects_altered_inputs() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let slot = store.read().await;
        let store = slot.as_ref().unwrap();
        for height in [6, 3] {
            let mut inputs = store.receipt_inputs(height).await.unwrap().unwrap();
            inputs.block.receipts[0][1] ^= 1;
            assert!(build::receipt(inputs, height, 0).is_err(), "block {height}");
        }
        for account in [account(1), account(9_999)] {
            let mut inputs = store.state_inputs(&account).await.unwrap();
            let mut root = inputs.qmdb_root.0;
            root[0] ^= 1;
            inputs.qmdb_root = root.into();
            assert!(build::state(inputs, &account).is_err());
        }
    });
}

/// A proof's length; anything but a proof counts as too long.
fn proof_len(reply: &Reply) -> usize {
    match reply {
        Reply::Proof { proof, .. } => proof.len(),
        _ => usize::MAX,
    }
}

/// Every reply is within B1's bound before it is sent; a reply past it (here, a header over
/// its limit) is refused, so it is never sent and proof serving is disabled (P5).
#[test]
fn response_size_bounded() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let slot = store.read().await;
        let store = slot.as_ref().unwrap();
        for height in [6, 3] {
            let inputs = store.receipt_inputs(height).await.unwrap().unwrap();
            let reply = build::receipt(inputs, height, 0).unwrap();
            assert!(proof_len(&reply) <= RECEIPT_PROOF_MAX, "block {height}");
        }
        for account in [account(1), account(9_999)] {
            let inputs = store.state_inputs(&account).await.unwrap();
            let reply = build::state(inputs, &account).unwrap();
            assert!(proof_len(&reply) <= HEAD_BYTES + BODY_MAX);
        }
        let mut inputs = store.receipt_inputs(3).await.unwrap().unwrap();
        inputs.block.header.resize(HEADER_MAX + 1, 0);
        assert!(build::receipt(inputs, 3, 0).is_err());
    });
}
