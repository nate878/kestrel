//! The receipt BMT behind every header's `receipts_root` (storage spec R1–R2, wallet-trust
//! Receipt). The tree is never stored: it is rebuilt from a block's stored receipts.

use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use commonware_storage::bmt;

/// A provisional receipt (wallet-trust, Receipt): 132 bytes, fixed by the execution spec later.
pub const RECEIPT_BYTES: usize = 132;
pub type Receipt = [u8; RECEIPT_BYTES];
pub type Proof = bmt::Proof<Digest>;

const RECEIPT_TAG: &[u8] = b"KESTREL-RECEIPT";
const RECEIPT_VERSION: u8 = 0x01;

/// A receipt's fields (wallet-trust, Receipt; adopted by the execution spec). `sender` and
/// `recipient` are address hashes, zero where there is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fields {
    pub tx_id: [u8; 32],
    pub status: u8,
    pub tx_type: u16,
    pub sender: [u8; 32],
    pub sender_nonce: u64,
    pub fee_paid: u64,
    pub recipient: [u8; 32],
    pub amount: u64,
    pub reference: u64,
}

impl Fields {
    /// `version ‖ tx_id ‖ status ‖ tx_type ‖ sender ‖ sender_nonce ‖ fee_paid ‖ recipient ‖
    /// amount ‖ reference`, 132 bytes.
    pub fn encode(&self) -> Receipt {
        let mut out = [0u8; RECEIPT_BYTES];
        let mut at = 0;
        let mut put = |bytes: &[u8]| {
            out[at..at + bytes.len()].copy_from_slice(bytes);
            at += bytes.len();
        };
        put(&[RECEIPT_VERSION]);
        put(&self.tx_id);
        put(&[self.status]);
        put(&self.tx_type.to_be_bytes());
        put(&self.sender);
        put(&self.sender_nonce.to_be_bytes());
        put(&self.fee_paid.to_be_bytes());
        put(&self.recipient);
        put(&self.amount.to_be_bytes());
        put(&self.reference.to_be_bytes());
        out
    }

    /// The fields of a version-1 receipt; `None` for another version.
    pub fn decode(receipt: &Receipt) -> Option<Self> {
        if receipt[0] != RECEIPT_VERSION {
            return None;
        }
        let array = |at: usize| -> [u8; 32] {
            let mut a = [0u8; 32];
            a.copy_from_slice(&receipt[at..at + 32]);
            a
        };
        let u64_at = |at: usize| {
            let mut a = [0u8; 8];
            a.copy_from_slice(&receipt[at..at + 8]);
            u64::from_be_bytes(a)
        };
        Some(Self {
            tx_id: array(1),
            status: receipt[33],
            tx_type: u16::from_be_bytes([receipt[34], receipt[35]]),
            sender: array(36),
            sender_nonce: u64_at(68),
            fee_paid: u64_at(76),
            recipient: array(84),
            amount: u64_at(116),
            reference: u64_at(124),
        })
    }
}

/// A receipt's leaf digest: `H("KESTREL-RECEIPT", receipt)`.
pub fn leaf(receipt: &Receipt) -> Digest {
    Sha256::hash(&[RECEIPT_TAG, receipt])
}

/// The BMT over a block's receipt leaves, in transaction order. The caller bounds `receipts` by
/// the receipts-per-block limit (R2).
pub fn tree(receipts: &[Receipt]) -> bmt::Tree<Digest> {
    let mut builder = bmt::Builder::<Sha256>::new(receipts.len());
    for receipt in receipts {
        builder.add(&leaf(receipt));
    }
    builder.build()
}

/// The header's `receipts_root` (R1).
pub fn root(receipts: &[Receipt]) -> Digest {
    tree(receipts).root()
}

/// The branch proving receipt `index` against [`root`] (R2).
pub fn proof(receipts: &[Receipt], index: u32) -> Result<Proof, bmt::Error> {
    tree(receipts).proof(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_round_trip() {
        let f = Fields {
            tx_id: [1; 32],
            status: 2,
            tx_type: 3,
            sender: [4; 32],
            sender_nonce: 5,
            fee_paid: 6,
            recipient: [7; 32],
            amount: 8,
            reference: 9,
        };
        assert_eq!(Fields::decode(&f.encode()), Some(f));
        let mut other = f.encode();
        other[0] = 2;
        assert_eq!(Fields::decode(&other), None);
    }

    use serde_json::{Value as Json, json};

    const VECTOR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/receipts-root.json");
    const VECTOR_SIZES: [usize; 5] = [0, 1, 2, 3, 1_000];

    /// Receipt `i`: every byte from SHA-256("receipt" || i as u64 BE), repeated.
    fn receipt(i: u64) -> Receipt {
        let seed = Sha256::hash(&[b"receipt".as_slice(), &i.to_be_bytes()]);
        core::array::from_fn(|j| seed.0[j % 32])
    }

    fn receipts(n: usize) -> Vec<Receipt> {
        (0..n as u64).map(receipt).collect()
    }

    /// Each field at the wallet-trust table's offset.
    #[test]
    fn fields_at_their_offsets() {
        let r = Fields {
            tx_id: [1; 32],
            status: 2,
            tx_type: 0x0304,
            sender: [5; 32],
            sender_nonce: 6,
            fee_paid: 7,
            recipient: [8; 32],
            amount: 9,
            reference: 10,
        }
        .encode();
        assert_eq!(r[0], 1);
        assert_eq!(&r[1..33], &[1; 32]);
        assert_eq!(r[33], 2);
        assert_eq!(&r[34..36], &[3, 4]);
        assert_eq!(&r[36..68], &[5; 32]);
        assert_eq!(&r[68..76], &6u64.to_be_bytes());
        assert_eq!(&r[76..84], &7u64.to_be_bytes());
        assert_eq!(&r[84..116], &[8; 32]);
        assert_eq!(&r[116..124], &9u64.to_be_bytes());
        assert_eq!(&r[124..132], &10u64.to_be_bytes());
    }

    fn hex(d: &Digest) -> String {
        d.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn receipts_vector() -> Json {
        json!({
            "description": "Receipt BMT roots (storage spec R1): CW bmt over leaf digests \
                H(\"KESTREL-RECEIPT\", receipt) in order; receipt i is 132 bytes, byte j = \
                SHA-256(\"receipt\" || i as u64 BE)[j mod 32].",
            "roots": VECTOR_SIZES.iter().map(|&n| json!({
                "leaves": n,
                "root": hex(&root(&receipts(n))),
            })).collect::<Vec<_>>(),
        })
    }

    #[test]
    fn receipts_root_vector() {
        let stored: Json = serde_json::from_str(&std::fs::read_to_string(VECTOR).unwrap()).unwrap();
        assert_eq!(stored, receipts_vector());
    }

    #[test]
    #[ignore = "regenerates vectors/receipts-root.json; run only with a spec change"]
    fn regenerate_vectors() {
        std::fs::write(
            VECTOR,
            serde_json::to_string_pretty(&receipts_vector()).unwrap() + "\n",
        )
        .unwrap();
    }

    /// The leaf digest is the tagged hash of the 132 bytes, and order matters.
    #[test]
    fn receipt_leaf_is_tagged_hash() {
        let r = receipt(7);
        let mut tagged = b"KESTREL-RECEIPT".to_vec();
        tagged.extend_from_slice(&r);
        assert_eq!(leaf(&r), Sha256::hash(&[tagged.as_slice()]));
        // One leaf: H(1 as u32 BE || H(0 as u32 BE || leaf)), the wallet-trust formula.
        let tree_root = Sha256::hash(&[&0u32.to_be_bytes(), &leaf(&r).0]);
        let expected = Sha256::hash(&[&1u32.to_be_bytes(), &tree_root.0]);
        assert_eq!(root(&[r]), expected);
        let (a, b) = (receipt(1), receipt(2));
        assert_ne!(root(&[a, b]), root(&[b, a]));
        assert_ne!(root(&[a]), root(&[]));
    }

    /// An empty block has the BMT root of zero leaves.
    #[test]
    fn empty_block_receipts_root() {
        assert_eq!(root(&[]), bmt::Builder::<Sha256>::new(0).build().root());
    }

    /// Every receipt's rebuilt branch verifies with CW's verifier; another leaf, index or root
    /// does not.
    #[test]
    fn receipt_proof_verifies() {
        for n in [1usize, 2, 3, 1_000] {
            let rs = receipts(n);
            let r = root(&rs);
            for i in [0, n / 2, n - 1] {
                let p = proof(&rs, i as u32).unwrap();
                let idx = i as u32;
                assert!(
                    p.verify_element_inclusion::<Sha256>(idx, &leaf(&rs[i]), &r)
                        .is_ok()
                );
                let other = leaf(&receipt(n as u64 + 1));
                assert!(
                    p.verify_element_inclusion::<Sha256>(idx, &other, &r)
                        .is_err()
                );
                assert!(
                    p.verify_element_inclusion::<Sha256>(idx, &leaf(&rs[i]), &root(&[]))
                        .is_err()
                );
                if n > 1 {
                    let j = (idx + 1) % n as u32;
                    assert!(
                        p.verify_element_inclusion::<Sha256>(j, &leaf(&rs[i]), &r)
                            .is_err()
                    );
                }
            }
            assert!(proof(&rs, n as u32).is_err());
        }
    }
}
