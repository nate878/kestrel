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
        let (kind, body) = match &self.body {
            Body::Present { value, proof } => {
                if !(VALUE_MIN..=VALUE_MAX).contains(&value.len()) {
                    return Err(Error::TooLarge {
                        what: "value",
                        len: value.len(),
                        max: VALUE_MAX,
                    });
                }
                let mut body = (value.len() as u32).to_be_bytes().to_vec();
                body.extend_from_slice(value);
                body.extend_from_slice(&proof.encode());
                (PRESENT, body)
            }
            Body::Absent(proof) => (ABSENT, proof.encode().to_vec()),
        };
        let len = bounded(body.len(), BODY_MAX, "state proof body")?;
        let mut out = Vec::with_capacity(HEAD_BYTES + len);
        out.push(FORMAT);
        out.extend_from_slice(&SCHEME_1.to_be_bytes());
        out.push(kind);
        out.extend_from_slice(self.account.as_ref());
        out.extend_from_slice(self.qmdb_root.as_ref());
        out.extend_from_slice(&(len as u32).to_be_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// Decodes exactly, within B1: the whole input is bounded before any field is read.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        bounded(bytes.len(), HEAD_BYTES + BODY_MAX, "state proof")?;
        let mut r = Reader::new(bytes);
        if r.u8("format")? != FORMAT {
            return Err(Error::Malformed("format"));
        }
        let scheme = r.u16("scheme")?;
        if scheme != SCHEME_1 {
            return Err(Error::Scheme(scheme));
        }
        let kind = r.u8("kind")?;
        let account = Key::new(r.array::<KEY_BYTES>("account")?);
        let qmdb_root = Digest::from(r.array::<32>("qmdb_root")?);
        let len = bounded(r.u32("body_len")? as usize, BODY_MAX, "state proof body")?;
        let mut b = Reader::new(r.take(len, "body")?);
        r.finish()?;
        let body = match kind {
            PRESENT => {
                let n = b.u32("value_len")? as usize;
                if !(VALUE_MIN..=VALUE_MAX).contains(&n) {
                    return Err(Error::Malformed("value_len"));
                }
                let value = b.take(n, "value")?.to_vec();
                let proof = PresentProof::decode_cfg(Copying(b.rest()), &(STATE_MAX_DIGESTS, ()))
                    .map_err(codec)?;
                Body::Present { value, proof }
            }
            ABSENT => {
                let cfg = (STATE_MAX_DIGESTS, ((), value_cfg()), value_cfg());
                Body::Absent(AbsentProof::decode_cfg(Copying(b.rest()), &cfg).map_err(codec)?)
            }
            _ => return Err(Error::Malformed("kind")),
        };
        Ok(Self {
            account,
            qmdb_root,
            body,
        })
    }

    /// S1: the account's value (`None` for a proved absence) at the header whose `state_root`
    /// is given. The proof must be for `account`, scheme 1 must bind its root to `state_root`,
    /// and Commonware's verifier must accept it against that root.
    pub fn verify(&self, state_root: &Digest, account: &Key) -> Result<Option<Value>, Error> {
        if self.account != *account {
            return Err(Error::Account);
        }
        if scheme1(&self.qmdb_root) != *state_root {
            return Err(Error::StateRoot);
        }
        let ok = match &self.body {
            Body::Present { value, proof } => {
                proof.verify::<Sha256, Encoding>(account.clone(), value.clone(), &self.qmdb_root)
            }
            Body::Absent(proof) => proof.verify::<Sha256>(account, &self.qmdb_root),
        };
        if !ok {
            return Err(Error::Proof);
        }
        Ok(match &self.body {
            Body::Present { value, .. } => Some(value.clone()),
            Body::Absent(_) => None,
        })
    }
}
