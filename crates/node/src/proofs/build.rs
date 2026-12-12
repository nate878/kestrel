//! P3, P5: a reply built from a job's copied inputs, in the wallet's format, bounded by B1 and
//! checked as the wallet would check it before it is sent.

use super::{Halt, Reply};
use kestrel_execution::{
    receipts,
    state::Key,
    store::{Header, ReceiptInputs, StateEvidence, StateInputs},
};
use kestrel_wallet::proof::{Anchor, Body, ReceiptProof, StateProof};

/// A state proof for `account` (P1).
pub(super) fn state(inputs: StateInputs, account: &Key) -> Result<Reply, Halt> {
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
        .map_err(|e| halt("encode a state proof", e))?;
    let header = decode_header(&anchor)?;
    StateProof::decode(&bytes)
        .and_then(|p| p.verify(&header.state_root, account))
        .map_err(|e| halt("self-check a state proof", e))?;
    Ok(Reply::Proof {
        anchor,
        proof: bytes,
    })
}

/// A receipt proof for receipt `index` of the block at `height` (P4).
pub(super) fn receipt(inputs: ReceiptInputs, height: u64, index: u32) -> Result<Reply, Halt> {
    let ReceiptInputs {
        anchor,
        block,
        history,
    } = inputs;
    let Some(&receipt) = block.receipts.get(index as usize) else {
        return Ok(Reply::Invalid);
    };
    let branch = receipts::proof(&block.receipts, index)
        .map_err(|e| Halt(format!("rebuild the receipt branch of block {height}: {e}")))?;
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
        .map_err(|e| halt("encode a receipt proof", e))?;
    ReceiptProof::decode(&bytes)
        .and_then(|p| p.verify(&header, height))
        .map_err(|e| halt("self-check a receipt proof", e))?;
    Ok(Reply::Proof {
        anchor,
        proof: bytes,
    })
}

fn decode_header(anchor: &[u8]) -> Result<Header, Halt> {
    Header::decode(anchor).map_err(|e| Halt(format!("decode the anchor header: {e:?}")))
}

/// Proofs built from present, consistent inputs that fail here mean the store is corrupt (P5).
fn halt(what: &str, e: kestrel_wallet::proof::Error) -> Halt {
    Halt(format!("{what}: {e}"))
}
