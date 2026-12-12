//! P3, P5: a reply built from a job's copied inputs, in the wallet's format, bounded by B1 and
//! checked as the wallet would check it before it is sent.

use super::Reply;
use kestrel_execution::{
    state::Key,
    store::{ReceiptInputs, StateEvidence, StateInputs},
};
use kestrel_protocol::{header::Header, receipts};
use kestrel_wallet::proof::{Anchor, Body, ReceiptProof, StateProof};

/// A state proof for `account` (P1).
pub(super) fn state(inputs: StateInputs, account: &Key) -> Result<Reply, Refused> {
    let StateInputs {
        anchor,
        qmdb_root,
        evidence,
    } = inputs;
    let body = match evidence {
        StateEvidence::Present(proof, value) => Body::Present { value, proof },
        StateEvidence::Absent(proof) => Body::Absent(proof),
    };
    let proof = StateProof {
        account: account.clone(),
        qmdb_root,
        body,
    };
    // The wallet's encoder refuses anything past B1 (P3).
    let bytes = proof
        .encode()
        .map_err(|e| refuse("encode a state proof", e))?;
    let header = decode_header(&anchor)?;
    StateProof::decode(&bytes)
        .and_then(|p| p.verify(&header.state_root, account))
        .map_err(|e| refuse("self-check a state proof", e))?;
    Ok(Reply::Proof {
        anchor,
        proof: bytes,
    })
}

/// A receipt proof for receipt `index` of the block at `height` (P4).
pub(super) fn receipt(inputs: ReceiptInputs, height: u64, index: u32) -> Result<Reply, Refused> {
    let ReceiptInputs {
        anchor,
        block,
        history,
    } = inputs;
    let Some(&receipt) = block.receipts.get(index as usize) else {
        return Ok(Reply::Invalid);
    };
    let branch = receipts::proof(&block.receipts, index)
        .map_err(|e| Refused(format!("rebuild the receipt branch of block {height}: {e}")))?;
    let header = decode_header(&anchor)?;
    let kind = match history {
        None => Anchor::Itself,
        Some(proof) => Anchor::History {
            anchor_digest: header.digest,
            mmr_leaves: header.height,
            digests: proof.digests,
        },
    };
    let proof = ReceiptProof {
        receipt,
        index,
        branch,
        header: block.header,
        anchor: kind,
    };
    let bytes = proof
        .encode()
        .map_err(|e| refuse("encode a receipt proof", e))?;
    ReceiptProof::decode(&bytes)
        .and_then(|p| p.verify(&header, height, index))
        .map_err(|e| refuse("self-check a receipt proof", e))?;
    Ok(Reply::Proof {
        anchor,
        proof: bytes,
    })
}

/// Why a built proof is not sent: it fails the node's own check, or its reply is over B1's
/// bound. It disables proof serving on this node, not the node (P5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Refused(pub(super) String);

fn decode_header(anchor: &[u8]) -> Result<Header, Refused> {
    Header::decode(anchor).map_err(|e| Refused(format!("decode the anchor header: {e:?}")))
}

/// A proof built from present, consistent inputs that fails here is not sent (P5).
fn refuse(what: &str, e: kestrel_wallet::proof::Error) -> Refused {
    Refused(format!("{what}: {e}"))
}
