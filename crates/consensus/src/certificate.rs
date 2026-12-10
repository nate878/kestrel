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
    todo!("red: max_certificate_size")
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
        todo!("red: read_cfg")
    }
}
