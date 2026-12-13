//! State scheme 1's header commitment (wallet-trust, State proof; decision 0014) and its state
//! keys (execution spec A2; decision 0035).

use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};

/// Scheme 1's domain tag and number.
const STATE_TAG: &[u8] = b"KESTREL-STATE";
pub const SCHEME_1: u16 = 0x0001;

/// `scheme1(r) = H("KESTREL-STATE", 0x0001 ‖ r)`, the header's `state_root` for canonical root r.
pub fn scheme1(root: &Digest) -> Digest {
    Sha256::hash(&[STATE_TAG, &SCHEME_1.to_be_bytes(), &root.0])
}

/// The kinds of state record. Every state key is `H(tag, …)` under its kind's own tag; no
/// record sits under a raw key (execution spec A2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record {
    /// An account's balance leaf.
    Balance,
    /// An account's stored keys.
    Keys,
}

impl Record {
    /// Every kind. A kind missing here fails `every_state_key_is_tagged` once it is written.
    pub const ALL: [Self; 2] = [Self::Balance, Self::Keys];

    /// The kind's tag: distinct, and no tag a prefix of another (A2).
    pub const fn tag(self) -> &'static [u8] {
        match self {
            Self::Balance => b"KESTREL-BALANCE",
            Self::Keys => b"KESTREL-KEYS",
        }
    }

    /// The state key of the account's record of this kind: `H(tag, account hash)`.
    pub fn key(self, account: &[u8; 32]) -> [u8; 32] {
        Sha256::hash(&[self.tag(), account]).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every tag, listed: they are distinct and prefix-free, and each key is its tag's hash of
    /// the account hash, never the account hash itself.
    #[test]
    fn state_tags_are_unique() {
        let tags = Record::ALL.map(Record::tag);
        assert_eq!(tags, [b"KESTREL-BALANCE".as_slice(), b"KESTREL-KEYS"]);
        for (i, a) in tags.iter().enumerate() {
            for (j, b) in tags.iter().enumerate() {
                assert!(i == j || !b.starts_with(a), "{i} is a prefix of {j}");
            }
        }
        let account = [0x5a; 32];
        for kind in Record::ALL {
            assert_eq!(kind.key(&account), Sha256::hash(&[kind.tag(), &account]).0);
            assert_ne!(kind.key(&account), account);
        }
        // The alias Codex found in M1 PR 2a: an account whose hash is another's key-record key
        // has its balance leaf elsewhere.
        let alias = Record::Keys.key(&account);
        assert_ne!(Record::Balance.key(&alias), alias);
    }
}
