//! T8's TCP-like loss: CW's simulated network drops a lost message for good, where a TCP link
//! delivers it late. With this wrapper on a node's senders, each copy of a message (one per
//! recipient) is lost with the profile's probability and then sent again after the link's
//! retransmission timeout, through the same simulated link, so it arrives one timeout late
//! instead of never. The timeout follows RFC 6298 with Linux's 200 ms floor: the link's mean
//! round trip plus four times its round-trip deviation (√2 times the one-way jitter). Head-of-
//! line blocking (later messages waiting behind a lost one) is not modelled, and the meter
//! counts a retransmitted copy once.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use commonware_actor::{Feedback, Unreliable};
use commonware_p2p::{CheckedSender, LimitedSender, Recipients};
use commonware_runtime::{Clock as _, IoBufs, Spawner as _, Supervisor as _, deterministic};
use commonware_utils::sync::Mutex;
use kestrel_consensus::key::ValidatorKey;
use rand::rngs::StdRng;
use rand::{RngExt as _, SeedableRng as _};

use crate::network::Home;

/// Linux's minimum retransmission timeout.
const MIN_RTO: Duration = Duration::from_millis(200);

/// Sends each copy again after its link's timeout when the copy is lost.
pub struct Retransmit<S> {
    inner: S,
    context: Arc<deterministic::Context>,
    /// Every other member with its link's retransmission timeout.
    peers: Arc<Vec<(ValidatorKey, Duration)>>,
    lost_per_mille: u64,
    rng: Arc<Mutex<StdRng>>,
}

impl<S: Clone> Clone for Retransmit<S> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            context: self.context.clone(),
            peers: self.peers.clone(),
            lost_per_mille: self.lost_per_mille,
            rng: self.rng.clone(),
        }
    }
}

impl<S> Retransmit<S> {
    /// Wraps member `node`'s sender under `profile` (a no-op when it loses nothing).
    pub fn new(
        context: &deterministic::Context,
        profile: &Home,
        keys: &[ValidatorKey],
        node: usize,
        inner: S,
    ) -> Self {
        let peers = keys
            .iter()
            .enumerate()
            .filter(|&(j, _)| j != node)
            .map(|(j, key)| {
                let link = profile.link(node, j);
                let deviation = link.jitter.mul_f64(4.0 * std::f64::consts::SQRT_2);
                (key.clone(), (2 * link.latency + deviation).max(MIN_RTO))
            })
            .collect();
        Self {
            inner,
            context: Arc::new(context.child("retransmit")),
            peers: Arc::new(peers),
            lost_per_mille: profile.retransmit_per_mille,
            rng: Arc::new(Mutex::new(StdRng::seed_from_u64(
                profile.seed ^ (node as u64).rotate_left(48) ^ 0x7c9,
            ))),
        }
    }
}

pub struct RetransmitChecked<'a, S: LimitedSender + 'a> {
    now: Option<S::Checked<'a>>,
    /// Copies lost on their first attempt: recipient and its link's timeout.
    later: Vec<(ValidatorKey, Duration)>,
    resend: Option<(S, Arc<deterministic::Context>)>,
}

impl<S> LimitedSender for Retransmit<S>
where
    S: LimitedSender<PublicKey = ValidatorKey> + Clone + Send + 'static,
{
    type PublicKey = ValidatorKey;
    type Checked<'a>
        = RetransmitChecked<'a, S>
    where
        Self: 'a;

    fn check(
        &mut self,
        recipients: Recipients<ValidatorKey>,
    ) -> Result<Self::Checked<'_>, SystemTime> {
        if self.lost_per_mille == 0 {
            return Ok(RetransmitChecked {
                now: Some(self.inner.check(recipients)?),
                later: Vec::new(),
                resend: None,
            });
        }
        let targets: Vec<(ValidatorKey, Duration)> = match recipients {
            Recipients::All => self.peers.to_vec(),
            Recipients::Some(keys) => self.with_rto(keys),
            Recipients::One(key) => self.with_rto(vec![key]),
        };
        let (mut now, mut later) = (Vec::new(), Vec::new());
        {
            let mut rng = self.rng.lock();
            for target in targets {
                if rng.random_range(0..1000) < self.lost_per_mille {
                    later.push(target);
                } else {
                    now.push(target.0);
                }
            }
        }
        let resend = Some((self.inner.clone(), self.context.clone()));
        let now = if now.is_empty() {
            None
        } else {
            Some(self.inner.check(Recipients::Some(now))?)
        };
        Ok(RetransmitChecked { now, later, resend })
    }
}

impl<S> Retransmit<S> {
    fn with_rto(&self, keys: Vec<ValidatorKey>) -> Vec<(ValidatorKey, Duration)> {
        keys.into_iter()
            .map(|key| {
                let rto = self
                    .peers
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map_or(MIN_RTO, |(_, rto)| *rto);
                (key, rto)
            })
            .collect()
    }
}

impl<S> CheckedSender for RetransmitChecked<'_, S>
where
    S: LimitedSender<PublicKey = ValidatorKey> + Clone + Send + 'static,
{
    type PublicKey = ValidatorKey;

    fn recipients(&self) -> Vec<ValidatorKey> {
        let mut all = self
            .now
            .as_ref()
            .map(|c| c.recipients())
            .unwrap_or_default();
        all.extend(self.later.iter().map(|(k, _)| k.clone()));
        all
    }

    fn send(self, message: impl Into<IoBufs> + Send, priority: bool) -> Unreliable<Feedback> {
        let message: IoBufs = message.into();
        if let Some((sender, context)) = self.resend {
            for (key, rto) in self.later {
                let (mut sender, message) = (sender.clone(), message.clone());
                context.child("copy").spawn(move |context| async move {
                    context.sleep(rto).await;
                    loop {
                        match sender.check(Recipients::One(key.clone())) {
                            Ok(checked) => {
                                let _ = checked.send(message, priority);
                                return;
                            }
                            Err(at) => context.sleep_until(at).await,
                        }
                    }
                });
            }
        }
        match self.now {
            Some(checked) => checked.send(message, priority),
            None => Unreliable::rejected(),
        }
    }
}
