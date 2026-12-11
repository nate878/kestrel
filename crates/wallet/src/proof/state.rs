//! The state proof (wallet-trust, State proof; S1): a present value or an absence, proved
//! against a QMDB root that scheme 1 binds to a header's `state_root`.
//!
//! | Offset | Size | Field |
//! | --- | --- | --- |
//! | 0 | 1 | `format = 0x01` |
//! | 1 | 2 | `scheme = 0x0001` |
//! | 3 | 1 | `kind`: 0 present, 1 absent |
//! | 4 | 32 | `account` |
//! | 36 | 32 | `qmdb_root` |
//! | 68 | 4 | `body_len` |
//! | 72 | body_len | kind 0: `value_len u32 ‖ value ‖ KeyValueProof`; kind 1: `ExclusionProof` |

use super::{Error, FORMAT, Reader, bounded};
use commonware_codec::{Copying, Decode as _, Encode as _, RangeCfg};
use commonware_cryptography::{Sha256, sha256::Digest};
use kestrel_execution::state::{
    AbsentProof, Encoding, KEY_BYTES, Key, PresentProof, SCHEME_1, VALUE_MAX, VALUE_MIN, Value,
    scheme1,
};

/// The fixed part before the body.
pub const HEAD_BYTES: usize = 72;
/// The body's bound (B1).
pub const BODY_MAX: usize = 16_384;
/// MMR digests in the embedded range proof (B1).
pub const STATE_MAX_DIGESTS: usize = 122;

const PRESENT: u8 = 0;
const ABSENT: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Present { value: Value, proof: PresentProof },
    Absent(AbsentProof),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateProof {
    pub account: Key,
    pub qmdb_root: Digest,
    pub body: Body,
}

fn value_cfg() -> (RangeCfg<usize>, ()) {
    (RangeCfg::new(VALUE_MIN..=VALUE_MAX), ())
}

fn codec(_: commonware_codec::Error) -> Error {
    Error::Malformed("state proof body")
}

impl StateProof {
    /// The encoding, or [`Error::TooLarge`] if the value or body is past B1.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        Err(Error::Malformed("unimplemented"))
    }

    /// Decodes exactly, within B1: the whole input is bounded before any field is read.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let _ = bytes;
        Err(Error::Malformed("unimplemented"))
    }

    /// S1: the account's value (`None` for a proved absence) at the header whose `state_root`
    /// is given. The proof must be for `account`, scheme 1 must bind its root to `state_root`,
    /// and Commonware's verifier must accept it against that root.
    pub fn verify(&self, state_root: &Digest, account: &Key) -> Result<Option<Value>, Error> {
        let _ = (state_root, account);
        Err(Error::Proof)
    }
}
