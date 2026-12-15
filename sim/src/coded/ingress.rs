//! The run's ingress network (network PS1; decision 0052): a second simulated network, beside
//! the consensus one, that carries only the transaction and proof channels. It tracks the
//! members and the run's clients (`CLIENT_PEERS`, listed as the devnet's configuration lists
//! them), with the run's link profile; the consensus network tracks only the members, so a
//! client reaches no consensus channel.
//!
//! The simulated network models bandwidth per network: a member's ingress traffic does not
//! compete with its consensus traffic for the profile's 50 Mbps up.

use commonware_p2p::simulated::{self, Oracle};
use commonware_p2p::{CheckedSender as _, LimitedSender as _, Recipients};
use commonware_runtime::{Clock as _, Supervisor as _, deterministic};
use kestrel_consensus::key::ValidatorKey;
use kestrel_node::channels::{CLIENT_PEERS, INGRESS, Limits, PROOFS, TRANSACTIONS, quota};
use kestrel_node::clients::Clients;

use crate::committee::{Validators, outsider};
use crate::network::{self, Home};

pub type Channel = (
    simulated::Sender<ValidatorKey, deterministic::Context>,
    simulated::Receiver<ValidatorKey>,
);

/// The run's clients: `CLIENT_PEERS` keys outside the committee. Client 0 is the load's.
pub fn clients() -> Vec<ValidatorKey> {
    (0..CLIENT_PEERS as u8).map(outsider).collect()
}

/// Starts the ingress network for `validators` and the run's clients, at the ingress network's
/// `MAX_MESSAGE`, with `profile`'s links among all of them.
pub async fn start(
    context: &deterministic::Context,
    validators: &Validators,
    profile: &Home,
    limits: &Limits,
) -> Oracle<ValidatorKey, deterministic::Context> {
    let max_size = u32::try_from(limits.max_message_of(&INGRESS)).expect("a frame limit");
    let clients = clients();
    let oracle = network::start_sized(
        &context.child("ingress"),
        &validators.keys,
        &clients,
        max_size,
    )
    .await;
    let everyone: Vec<ValidatorKey> = validators.keys.iter().cloned().chain(clients).collect();
    profile.apply(&oracle, &everyone).await;
    oracle
}

/// `peer`'s two channels on the ingress network.
pub async fn register(
    oracle: &Oracle<ValidatorKey, deterministic::Context>,
    peer: &ValidatorKey,
) -> Clients<
    simulated::Sender<ValidatorKey, deterministic::Context>,
    simulated::Receiver<ValidatorKey>,
> {
    let control = oracle.control(peer.clone());
    let channel =
        async |id| -> Channel { control.register(id, quota(id)).await.expect("register") };
    Clients {
        transactions: channel(TRANSACTIONS).await,
        proofs: channel(PROOFS).await,
    }
}

/// Sends `frame` to each of `to`, as a client sends a transaction to every validator (T1): to
/// each once the channel's quota allows it, since CW's sender skips a recipient over its rate.
pub async fn send_to_each(
    context: &deterministic::Context,
    sender: &mut simulated::Sender<ValidatorKey, deterministic::Context>,
    to: &[ValidatorKey],
    frame: &[u8],
) {
    for peer in to {
        loop {
            match sender.check(Recipients::One(peer.clone())) {
                Ok(checked) => {
                    let _ = checked.send(frame.to_vec(), false);
                    break;
                }
                Err(at) => context.sleep_until(at).await,
            }
        }
    }
}
