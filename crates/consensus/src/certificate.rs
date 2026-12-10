//! The certificate format (spec "Certificate", V7): CW's `Signers` bitmap, then a
//! length-prefixed vector of composite signatures in ascending signer index.

use bytes::BufMut;
use commonware_codec::{Buf, EncodeSize, Error as CodecError, Read, ReadRangeExt, Write};
use commonware_cryptography::certificate::Signers;
use kestrel_crypto::composite::SIGNATURE_LEN;

use crate::key::VoteSignature;

/// A certificate: who signed (bit i is member i) and their signatures, in signer order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Certificate {
    pub signers: Signers,
    pub signatures: Vec<VoteSignature>,
}

/// `max_certificate_size(n)` = 8 + ⌈n/8⌉ + 5 + 2,484 × n.
pub fn max_certificate_size(n: u32) -> usize {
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
    /// n, the committee size: `bit_count` > n or k > n is rejected before allocating.
    type Cfg = usize;

    fn read_cfg(buf: &mut impl Buf, n: &usize) -> Result<Self, CodecError> {
        let signers = Signers::read_cfg(buf, n)?;
        if signers.count() == 0 {
            return Err(CodecError::Invalid("Certificate", "no signers"));
        }
        let signatures = Vec::<VoteSignature>::read_range(buf, ..=*n)?;
        if signatures.len() != signers.count() {
            return Err(CodecError::Invalid("Certificate", "signature count"));
        }
        Ok(Self {
            signers,
            signatures,
        })
    }
}
