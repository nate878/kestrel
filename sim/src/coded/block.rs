//! The coded runs' dummy block (PR 5c): a header plus `payments` dummy payments of
//! `payment_bytes` each, so blocks have the size real payments would give them. Nothing is
//! executed. The payments are zero bytes: their content changes no byte count, and CW's coding
//! and hashing see a block of the real size.

use bytes::BufMut;
use commonware_codec::{
    Buf, EncodeSize, Error, FixedSize, MaxEncodeSize, Read, ReadExt as _, Write,
};
use commonware_coding::ReedSolomon;
use commonware_consensus::simplex::types::Context;
use commonware_consensus::types::coding::Commitment;
use commonware_consensus::types::{Height, Round, View};
use commonware_consensus::{Block as _, BoundedBlock, CertifiableBlock, Heightable};
use commonware_cryptography::{Digest as _, Digestible, Hasher as _, Sha256};
use kestrel_consensus::key::ValidatorKey;

use crate::ledger::D;

/// The wire size of a plain transfer whose sender's keys are already in state (design
/// "Transaction format": the fields, then the suite label and the ~2,484-byte composite
/// signature; "a plain transfer is about 2.6 KB").
pub const PAYMENT_BYTES: u32 = 2_600;

/// The same transfer carrying the sender's public keys and recovery fingerprint, as an
/// account's first outgoing transaction does (design "Account state": about 1.35 KB extra).
pub const PAYMENT_WITH_KEYS_BYTES: u32 = PAYMENT_BYTES + 1_350;

/// The largest payment size a block may claim.
pub const MAX_PAYMENT_BYTES: u32 = 4_096;

/// The most payments one block carries: one second at 300 payments/s. A backlog past it waits
/// for the next block.
pub const MAX_PAYMENTS: u32 = 300;

pub type Rs = ReedSolomon<Sha256>;
pub type Commit = Commitment<PayBlock, Rs, Sha256>;
pub type Ctx = Context<Commit, ValidatorKey>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayBlock {
    pub context: Ctx,
    pub parent: D,
    pub height: Height,
    /// When the leader built it, in milliseconds of simulated time.
    pub timestamp: u64,
    /// Payments carried by this block and its ancestors.
    pub cumulative: u64,
    /// Payments in this block.
    pub payments: u32,
    /// Wire bytes per payment.
    pub payment_bytes: u32,
    digest: D,
}

impl PayBlock {
    pub fn new(
        context: Ctx,
        parent: D,
        height: Height,
        timestamp: u64,
        cumulative: u64,
        payments: u32,
        payment_bytes: u32,
    ) -> Self {
        let digest = Sha256::hash(&[
            parent.as_ref(),
            &height.get().to_be_bytes(),
            &commonware_codec::Encode::encode(&context),
            &timestamp.to_be_bytes(),
            &cumulative.to_be_bytes(),
            &payments.to_be_bytes(),
            &payment_bytes.to_be_bytes(),
        ]);
        Self {
            context,
            parent,
            height,
            timestamp,
            cumulative,
            payments,
            payment_bytes,
            digest,
        }
    }

    /// The height-zero block every coded node starts from; `leader` fills its context.
    /// Whether this block may follow `parent`: it carries at most `MAX_PAYMENTS` payments of at
    /// most `MAX_PAYMENT_BYTES`, its payment count continues the parent's without overflow, and
    /// its timestamp does not go back.
    pub fn extends(&self, parent: &Self) -> bool {
        self.payments <= MAX_PAYMENTS
            && self.payment_bytes <= MAX_PAYMENT_BYTES
            && parent.cumulative.checked_add(u64::from(self.payments)) == Some(self.cumulative)
            && self.timestamp >= parent.timestamp
    }

    pub fn genesis(leader: ValidatorKey) -> Self {
        let context = Ctx {
            round: Round::zero(),
            leader,
            parent: (View::zero(), genesis_parent()),
        };
        Self::new(context, D::EMPTY, Height::zero(), 0, 0, 0, 0)
    }

    fn padding(&self) -> usize {
        self.payments as usize * self.payment_bytes as usize
    }
}

/// The commitment genesis names as its parent (CW's coding harness: all zeros, one shard).
fn genesis_parent() -> Commit {
    Commitment::from((D::EMPTY, D::EMPTY, D::EMPTY, crate::coded::GENESIS_CODING))
}

/// A coded payload names its block by the block digest inside the commitment.
impl crate::ledger::Payload for Commit {
    fn block(&self) -> D {
        Commitment::block(self)
    }
}

impl Write for PayBlock {
    fn write(&self, writer: &mut impl BufMut) {
        self.context.write(writer);
        self.parent.write(writer);
        self.height.write(writer);
        self.timestamp.write(writer);
        self.cumulative.write(writer);
        self.payments.write(writer);
        self.payment_bytes.write(writer);
        writer.put_bytes(0, self.padding());
    }
}

impl EncodeSize for PayBlock {
    fn encode_size(&self) -> usize {
        self.context.encode_size()
            + self.parent.encode_size()
            + self.height.encode_size()
            + 8
            + 8
            + 4
            + 4
            + self.padding()
    }
}

impl Read for PayBlock {
    type Cfg = ();

    fn read_cfg(reader: &mut impl Buf, _: &()) -> Result<Self, Error> {
        let context = Ctx::read(reader)?;
        let parent = D::read(reader)?;
        let height = Height::read(reader)?;
        let timestamp = u64::read(reader)?;
        let cumulative = u64::read(reader)?;
        let payments = u32::read(reader)?;
        if payments > MAX_PAYMENTS {
            return Err(Error::Invalid("PayBlock", "too many payments"));
        }
        let payment_bytes = u32::read(reader)?;
        if payment_bytes > MAX_PAYMENT_BYTES {
            return Err(Error::Invalid("PayBlock", "payment too large"));
        }
        let padding = payments as usize * payment_bytes as usize;
        if reader.remaining() < padding {
            return Err(Error::EndOfBuffer);
        }
        reader.advance(padding);
        Ok(Self::new(
            context,
            parent,
            height,
            timestamp,
            cumulative,
            payments,
            payment_bytes,
        ))
    }
}

impl Digestible for PayBlock {
    type Digest = D;

    fn digest(&self) -> D {
        self.digest
    }
}

impl Heightable for PayBlock {
    fn height(&self) -> Height {
        self.height
    }
}

impl commonware_consensus::Block for PayBlock {
    fn parent(&self) -> D {
        self.parent
    }
}

impl CertifiableBlock for PayBlock {
    type Context = Ctx;

    fn context(&self) -> Ctx {
        self.context.clone()
    }
}

impl BoundedBlock for PayBlock {
    fn max_encode_size(_: &()) -> usize {
        Ctx::MAX_ENCODE_SIZE
            + D::SIZE
            + Height::MAX_ENCODE_SIZE
            + 8
            + 8
            + 4
            + 4
            + MAX_PAYMENTS as usize * MAX_PAYMENT_BYTES as usize
    }
}

#[cfg(test)]
mod tests {
    use commonware_codec::{DecodeExt as _, Encode as _};

    use super::*;
    use crate::committee::Validators;

    fn child(cumulative: u64, payments: u32, payment_bytes: u32) -> (PayBlock, PayBlock) {
        let leader = Validators::equal(4).keys[0].clone();
        let genesis = PayBlock::genesis(leader.clone());
        let context = Ctx {
            round: Round::new(crate::coded::EPOCH, View::new(1)),
            leader,
            parent: (View::zero(), genesis_parent()),
        };
        let block = PayBlock::new(
            context,
            genesis.digest(),
            Height::new(1),
            250,
            cumulative,
            payments,
            payment_bytes,
        );
        (genesis, block)
    }

    #[test]
    fn round_trips_at_full_size() {
        let (genesis, block) = child(75, 75, PAYMENT_BYTES);
        assert!(block.extends(&genesis));
        let bytes = block.encode();
        assert_eq!(bytes.len(), block.encode_size());
        assert!(bytes.len() >= 75 * PAYMENT_BYTES as usize);
        assert!(bytes.len() <= PayBlock::max_encode_size(&()));
        assert_eq!(PayBlock::decode(bytes).expect("decodes"), block);
        assert_eq!(block.parent(), genesis.digest());
    }

    /// Decoding rejects a truncated block, trailing bytes, and a header claiming more or larger
    /// payments than a block may carry.
    #[test]
    fn rejects_truncated_and_oversized_blocks() {
        let (_, block) = child(75, 75, PAYMENT_BYTES);
        let bytes = block.encode();
        assert!(PayBlock::decode(bytes.slice(..bytes.len() - 1)).is_err());
        let mut long = bytes.to_vec();
        long.push(0);
        assert!(PayBlock::decode(bytes::Bytes::from(long)).is_err());
        for (payments, payment_bytes) in [
            (MAX_PAYMENTS + 1, PAYMENT_BYTES),
            (1, MAX_PAYMENT_BYTES + 1),
        ] {
            let (_, header) = child(1, 0, 0);
            let mut raw = header.encode().to_vec();
            // The header ends with `payments` then `payment_bytes`, each a big-endian u32.
            let at = raw.len() - 8;
            raw[at..at + 4].copy_from_slice(&payments.to_be_bytes());
            raw[at + 4..].copy_from_slice(&payment_bytes.to_be_bytes());
            raw.resize(raw.len() + payments as usize * payment_bytes as usize, 0);
            assert!(
                PayBlock::decode(bytes::Bytes::from(raw)).is_err(),
                "{payments} x {payment_bytes}"
            );
        }
    }

    /// A payment count that would overflow, or that does not continue the parent's, is refused.
    #[test]
    fn refuses_overflowing_counts() {
        let (mut parent, block) = child(u64::MAX, 1, PAYMENT_BYTES);
        parent.cumulative = u64::MAX;
        assert!(!block.extends(&parent));
        let (genesis, skipped) = child(5, 4, PAYMENT_BYTES);
        assert!(!skipped.extends(&genesis));
    }
}
