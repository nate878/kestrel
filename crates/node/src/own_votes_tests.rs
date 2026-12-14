//! K3's wrappers: transparent on the vote channel, and seeing every own vote (decision 0043).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use commonware_actor::{Feedback, Unreliable};
use commonware_codec::Encode as _;
use commonware_consensus::Reporter;
use commonware_consensus::simplex::types::{Activity, Nullify, Vote};
use commonware_consensus::types::{Epoch, Participant, Round, View};
use commonware_cryptography::sha256::Digest;
use commonware_p2p::{CheckedSender, LimitedSender, Recipients, Sender as _};
use commonware_runtime::IoBufs;
use commonware_utils::sync::Mutex;
use kestrel_consensus::committee::{AdmittedCommittee, Member};
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey, PRIVATE_KEY_LEN};
use kestrel_crypto::context::ChainId;

use crate::own_votes::{EpochCell, OwnReported, OwnVotes};

const CHAIN: ChainId = ChainId([0x4b; 32]);

fn signing_key(i: u8) -> CompositeSigningKey {
    CompositeSigningKey::from_bytes(
        &[i + 1; PRIVATE_KEY_LEN],
        CompositePurpose::ValidatorConsensus,
    )
    .unwrap()
}

/// Four members, sorted by key as the committee is; returns each member's scheme and key.
fn committee() -> Vec<(Scheme, ValidatorKey)> {
    let mut seeds: Vec<(u8, ValidatorKey)> = (0..4)
        .map(|i| (i, signing_key(i).public_key().into()))
        .collect();
    seeds.sort_by(|a, b| a.1.cmp(&b.1));
    let members = seeds
        .iter()
        .map(|(_, key)| Member {
            key: key.clone(),
            weight: 1,
        })
        .collect();
    let admitted = AdmittedCommittee::admit(members).unwrap();
    seeds
        .into_iter()
        .map(|(i, key)| (Scheme::new(&CHAIN, &admitted, signing_key(i)).unwrap(), key))
        .collect()
}

/// A real nullify vote of `scheme`'s member, encoded as the voter sends it.
fn nullify(scheme: &Scheme, epoch: u64, view: u64) -> Nullify<Scheme> {
    Nullify::sign::<Digest>(scheme, Round::new(Epoch::new(epoch), View::new(view))).unwrap()
}

type Log = Arc<Mutex<Vec<(Vec<ValidatorKey>, Vec<u8>, bool)>>>;

/// A rate-limited sender: `limited` peers are refused at `check`, as CW's are.
#[derive(Clone)]
struct Fake {
    peers: Vec<ValidatorKey>,
    limited: Vec<ValidatorKey>,
    rejects: bool,
    log: Log,
}

struct FakeChecked {
    to: Vec<ValidatorKey>,
    rejects: bool,
    log: Log,
}

impl LimitedSender for Fake {
    type PublicKey = ValidatorKey;
    type Checked<'a> = FakeChecked;

    fn check(&mut self, recipients: Recipients<ValidatorKey>) -> Result<FakeChecked, SystemTime> {
        let all = match recipients {
            Recipients::All => self.peers.clone(),
            Recipients::Some(keys) => keys,
            Recipients::One(key) => vec![key],
        };
        let to: Vec<_> = all
            .into_iter()
            .filter(|k| !self.limited.contains(k))
            .collect();
        if to.is_empty() {
            return Err(SystemTime::UNIX_EPOCH + Duration::from_secs(7));
        }
        Ok(FakeChecked {
            to,
            rejects: self.rejects,
            log: self.log.clone(),
        })
    }
}

impl CheckedSender for FakeChecked {
    type PublicKey = ValidatorKey;

    fn recipients(&self) -> Vec<ValidatorKey> {
        self.to.clone()
    }

    fn send(self, message: impl Into<IoBufs> + Send, priority: bool) -> Unreliable<Feedback> {
        let bytes = message.into().coalesce().as_ref().to_vec();
        self.log.lock().push((self.to, bytes, priority));
        if self.rejects {
            Unreliable::rejected()
        } else {
            Unreliable::new(Feedback::Ok)
        }
    }
}

fn fake(peers: &[ValidatorKey], limited: &[ValidatorKey], rejects: bool) -> Fake {
    Fake {
        peers: peers.to_vec(),
        limited: limited.to_vec(),
        rejects,
        log: Log::default(),
    }
}

/// Every case through `Sender::send`, the voter's only call: the wrapper returns what the bare
/// sender returns, and the inner sender gets the same recipients, bytes and priority.
#[test]
fn own_votes_wrapper_is_transparent() {
    let members = committee();
    let keys: Vec<ValidatorKey> = members.iter().map(|(_, k)| k.clone()).collect();
    let peers = &keys[1..];
    let vote = Vote::<Scheme, Digest>::Nullify(nullify(&members[0].0, 3, 9)).encode();
    let other = b"not a vote".to_vec();
    let limits: [&[ValidatorKey]; 3] = [&[], &keys[1..2], peers];
    for limited in limits {
        for rejects in [false, true] {
            for recipients in [
                Recipients::All,
                Recipients::Some(peers.to_vec()),
                Recipients::One(keys[2].clone()),
            ] {
                for message in [vote.to_vec(), other.clone()] {
                    for priority in [false, true] {
                        let mut bare = fake(peers, limited, rejects);
                        let cell = EpochCell::default();
                        let mut own =
                            OwnVotes::<_, Digest>::new(fake(peers, limited, rejects), cell.clone());
                        let want = bare.send(recipients.clone(), message.clone(), priority);
                        let got = own.send(recipients.clone(), message.clone(), priority);
                        assert_eq!(got, want, "returned recipients, limited {limited:?}");
                        assert_eq!(*own.inner().log.lock(), *bare.log.lock(), "what was sent");
                        let expected = (message == vote.to_vec()).then_some(3);
                        assert_eq!(cell.get(), expected);
                    }
                }
            }
        }
    }
}

/// Review Focus 2: every peer rate-limited. Nothing is sent, as without the wrapper, but the
/// vote is seen, so BINDING is still written.
#[test]
fn own_votes_seen_before_rate_limits() {
    let members = committee();
    let keys: Vec<ValidatorKey> = members.iter().map(|(_, k)| k.clone()).collect();
    let cell = EpochCell::default();
    let mut own = OwnVotes::<_, Digest>::new(fake(&keys[1..], &keys[1..], false), cell.clone());
    let mut watch = cell.subscribe();
    let vote = Vote::<Scheme, Digest>::Nullify(nullify(&members[0].0, 5, 1)).encode();
    assert!(own.send(Recipients::All, vote, true).is_empty());
    assert!(own.inner().log.lock().is_empty());
    assert_eq!(cell.get(), Some(5));
    assert!(watch.has_changed().unwrap());

    // The cell keeps the highest epoch: an older vote neither lowers nor wakes it.
    watch.mark_unchanged();
    let older = Vote::<Scheme, Digest>::Nullify(nullify(&members[0].0, 4, 2)).encode();
    own.send(Recipients::All, older, true);
    assert_eq!(cell.get(), Some(5));
    assert!(!watch.has_changed().unwrap());
}

#[derive(Clone, Default)]
struct Recording(Arc<Mutex<usize>>);

impl Reporter for Recording {
    type Activity = Activity<Scheme, Digest>;

    fn report(&mut self, _: Self::Activity) -> Feedback {
        *self.0.lock() += 1;
        Feedback::Ok
    }
}

/// At restart the voter reports its replayed own votes to the reporter: they raise the cell,
/// other members' votes do not, and every activity is passed on.
#[test]
fn replayed_own_vote_raises_the_cell() {
    let members = committee();
    let cell = EpochCell::default();
    let inner = Recording::default();
    let mut reporter = OwnReported::new(inner.clone(), Participant::new(0), cell.clone());
    reporter.report(Activity::Nullify(nullify(&members[1].0, 8, 1)));
    assert_eq!(cell.get(), None, "another member's vote");
    reporter.report(Activity::Nullify(nullify(&members[0].0, 6, 3)));
    assert_eq!(cell.get(), Some(6));
    assert_eq!(*inner.0.lock(), 2);
}
