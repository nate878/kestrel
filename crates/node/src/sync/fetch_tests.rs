//! The consumer's routing (decision 0053, D-1): each delivery reaches the request waiting for
//! its key, and its verdict is the resolver's `Outcome`.

use super::*;
use commonware_runtime::{Runner as _, deterministic};
use commonware_utils::vec::NonEmptyVec;

fn delivery(key: Key, subscriber: u64) -> Delivery<Key, u64> {
    Delivery {
        key,
        subscribers: NonEmptyVec::new((subscriber, tracing::Span::none())),
    }
}

fn wait(routes: &Routes, key: Key, id: u64) -> mpsc::Receiver<Reply> {
    let (sender, replies) = mpsc::channel(1);
    routes.0.lock().insert(key, (id, sender));
    replies
}

/// A reply reaches its key's request; accepting completes it, refusing blames the peer, and
/// dropping it unjudged asks again. A delivery for no waiting request, or only for an earlier
/// request's subscriber, has its verdict dropped: CW retires just those subscribers. With an
/// earlier reply still unread, the new one is asked again. Accepting closes the request's route;
/// closing the routes ends every wait.
#[test]
fn routes_hand_each_reply_to_its_request() {
    deterministic::Runner::default().start(|_| async move {
        let mut routes = Routes::default();
        let none = routes.deliver(delivery(Key::Pins(1), 0), Bytes::from_static(b"x"));
        assert!(none.await.is_err());

        let mut replies = wait(&routes, Key::Pins(2), 7);
        let stale = routes.deliver(delivery(Key::Pins(2), 6), Bytes::new());
        assert!(stale.await.is_err());
        let verdicts: Vec<_> = (0..3)
            .map(|i| routes.deliver(delivery(Key::Pins(2), 7), Bytes::from(vec![i])))
            .collect();
        let [first, second, third] = <[_; 3]>::try_from(verdicts).ok().unwrap();
        // The channel holds one reply: the second and third are asked again.
        assert_eq!(second.await.unwrap(), Outcome::Unresolved);
        assert_eq!(third.await.unwrap(), Outcome::Unresolved);
        let reply = replies.recv().await.unwrap();
        assert_eq!(reply.value, Bytes::from(vec![0]));
        reply.refuse();
        assert_eq!(first.await.unwrap(), Outcome::Invalid);

        let dropped = routes.deliver(delivery(Key::Pins(2), 7), Bytes::new());
        drop(replies.recv().await.unwrap());
        assert_eq!(dropped.await.unwrap(), Outcome::Unresolved);

        // Accepting closes the request's route: its `next()` ends, and the key is free.
        let accepted = routes.deliver(delivery(Key::Pins(2), 7), Bytes::new());
        replies.recv().await.unwrap().accept();
        assert_eq!(
            accepted.await.unwrap(),
            Outcome::Resolved(Resolution::Complete)
        );
        assert!(replies.recv().await.is_none());
        assert!(routes.0.lock().is_empty());

        let mut later = wait(&routes, Key::Pins(3), 8);
        routes.close();
        assert!(later.recv().await.is_none());
    });
}
