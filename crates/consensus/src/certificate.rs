//! The certificate format (spec "Certificate", V7): CW's `Signers` bitmap, then a
//! length-prefixed vector of composite signatures in ascending signer index.

use bytes::BufMut;
use commonware_codec::{Buf, EncodeSize, Error as CodecError, RangeCfg, Read, ReadExt, Write};
use commonware_cryptography::certificate::Signers;
use commonware_utils::Participant;
use kestrel_crypto::composite::SIGNATURE_LEN;

use crate::committee::MAX_RECORD_MEMBERS;
use crate::key::VoteSignature;

/// The bitmap's largest size: one bit per member of the largest record (wallet-trust E3).
const MAX_BITMAP: usize = MAX_RECORD_MEMBERS.div_ceil(8);

/// A certificate: who signed (bit i is member i) and their signatures, in signer order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Certificate {
    pub signers: Signers,
    pub signatures: Vec<VoteSignature>,
}

/// `max_certificate_size(n)` = 8 + ⌈n/8⌉ + 5 + 2,484 × n.
pub const fn max_certificate_size(n: u32) -> usize {
    let n = n as usize;
    8 + n.div_ceil(8) + 5 + SIGNATURE_LEN * n
}

impl Write for Certificate {
    fn write(&self, buf: &mut impl BufMut) {
        self.signers.write(buf);
        self.signatures.write(buf);
    }
}

impl EncodeSize for Certificate {
    fn encode_size(&self) -> usize {
        self.signers.encode_size() + self.signatures.encode_size()
    }
}

impl Read for Certificate {
    /// n, the committee size, at most 128. The bitmap and k are read into fixed-size scratch and
    /// checked (bit_count ≤ n, trailing bits zero, k ≤ n, k = popcount ≥ 1, all k signatures
    /// present) before anything is allocated (V7).
    type Cfg = usize;

    fn read_cfg(buf: &mut impl Buf, n: &usize) -> Result<Self, CodecError> {
        let n = (*n).min(MAX_RECORD_MEMBERS);
        let bit_count = u64::read(buf)?;
        let bits = usize::try_from(bit_count).unwrap_or(usize::MAX);
        if bits > n {
            return Err(CodecError::InvalidLength(bits));
        }
        let mut bitmap = [0u8; MAX_BITMAP];
        let bitmap = &mut bitmap[..bits.div_ceil(8)];
        if buf.remaining() < bitmap.len() {
            return Err(CodecError::EndOfBuffer);
        }
        buf.copy_to_slice(bitmap);
        if bits % 8 != 0 && bitmap.last().is_some_and(|&b| b >> (bits % 8) != 0) {
            return Err(CodecError::Invalid("Certificate", "trailing bits"));
        }
        let popcount = bitmap
            .iter()
            .map(|b| b.count_ones() as usize)
            .sum::<usize>();
        let k = usize::read_cfg(buf, &RangeCfg::new(..=n))?;
        if k == 0 {
            return Err(CodecError::Invalid("Certificate", "no signers"));
        }
        if k != popcount {
            return Err(CodecError::Invalid("Certificate", "signature count"));
        }
        if buf.remaining() < k.saturating_mul(SIGNATURE_LEN) {
            return Err(CodecError::EndOfBuffer);
        }
        let mut signatures = Vec::with_capacity(k);
        for _ in 0..k {
            signatures.push(VoteSignature::read(buf)?);
        }
        let set = (0..bits).filter(|i| bitmap[i / 8] & (1 << (i % 8)) != 0);
        let signers = Signers::new(bits as u32, set.map(Participant::from_usize))
            .map_err(|_| CodecError::Invalid("Certificate", "signers"))?;
        Ok(Self {
            signers,
            signatures,
        })
    }
}
