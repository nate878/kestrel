//! Simulated committees: deterministic composite keys, frozen weights and one Kestrel `Scheme`
//! per member (consensus spec W1, V1, V2).

use kestrel_consensus::committee::{AdmittedCommittee, Committee, Member};
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::{CommitteeVerifier, Scheme};
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey, PRIVATE_KEY_LEN};
use kestrel_crypto::context::ChainId;

/// The simulated chain's ID.
pub const CHAIN: ChainId = ChainId([0x53; 32]);

/// An admitted committee with every member's vote key. Index `i` is the member's position in
/// the committee record (ascending keys), which is also its Commonware signer index.
pub struct Validators {
    seeds: Vec<[u8; PRIVATE_KEY_LEN]>,
    pub keys: Vec<ValidatorKey>,
    pub weights: Vec<u64>,
    committee: AdmittedCommittee,
}

impl Validators {
    /// Admits `weights.len()` members; `weights[i]` goes to the member with the i-th smallest
    /// key. `key_salt` picks a different key set (an epoch's changed key, T7).
    pub fn new(weights: &[u64], key_salt: u8) -> Self {
        let mut pairs: Vec<([u8; PRIVATE_KEY_LEN], ValidatorKey)> = (0..weights.len())
            .map(|i| {
                let mut seed = [key_salt; PRIVATE_KEY_LEN];
                seed[..8].copy_from_slice(&(i as u64 + 1).to_be_bytes());
                let key = signing_key(&seed).public_key().into();
                (seed, key)
            })
            .collect();
        pairs.sort_by(|a, b| a.1.cmp(&b.1));
        let (seeds, keys): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
        let members = keys
            .iter()
            .zip(weights)
            .map(|(key, &weight)| Member {
                key: key.clone(),
                weight,
            })
            .collect();
        let committee = AdmittedCommittee::admit(members).expect("committee passes W1");
        Self {
            seeds,
            keys,
            weights: weights.to_vec(),
            committee,
        }
    }

    /// Equal weights.
    pub fn equal(n: usize) -> Self {
        Self::new(&vec![1; n], 0)
    }

    pub fn n(&self) -> usize {
        self.keys.len()
    }

    /// f = ⌊(n − 1)/3⌋.
    pub fn f(&self) -> usize {
        (self.n() - 1) / 3
    }

    /// Member `i`'s consensus scheme, which signs with its key.
    pub fn scheme(&self, i: usize) -> Scheme {
        Scheme::new(&CHAIN, &self.committee, signing_key(&self.seeds[i])).expect("vote key")
    }

    /// Member `i`'s vote key.
    pub fn signing_key(&self, i: usize) -> CompositeSigningKey {
        signing_key(&self.seeds[i])
    }

    /// Member `i`'s scheme on chain `chain` (the coded runs' real genesis).
    pub fn scheme_on(&self, i: usize, chain: &ChainId) -> Scheme {
        Scheme::new(chain, &self.committee, signing_key(&self.seeds[i])).expect("vote key")
    }

    /// The weighted verifier wallets and validators share (V1).
    pub fn verifier(&self) -> CommitteeVerifier {
        CommitteeVerifier::new(&CHAIN, self.committee())
    }

    pub fn committee(&self) -> &Committee {
        self.committee.committee()
    }

    /// Member indices ordered by weight, heaviest first; ties by index.
    pub fn by_weight_desc(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.n()).collect();
        order.sort_by(|&a, &b| self.weights[b].cmp(&self.weights[a]).then(a.cmp(&b)));
        order
    }

    /// Summed weight of `members`.
    pub fn weight_of(&self, members: impl IntoIterator<Item = usize>) -> u128 {
        members
            .into_iter()
            .map(|i| u128::from(self.weights[i]))
            .sum()
    }
}

/// A key outside every simulated committee (T14's injectors).
pub fn outsider(i: u8) -> ValidatorKey {
    signing_key(&[0xee - i; PRIVATE_KEY_LEN])
        .public_key()
        .into()
}

fn signing_key(seed: &[u8; PRIVATE_KEY_LEN]) -> CompositeSigningKey {
    CompositeSigningKey::from_bytes(seed, CompositePurpose::ValidatorConsensus).expect("seed")
}
