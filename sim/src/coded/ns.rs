//! One coded member's storage namespace (decision 0048). The node's partitions have fixed names
//! (the signer record's `signer`, the voter's `voter-<chain>-0`, marshal's `marshal-*`), and
//! every member of a run shares one deterministic runtime's storage. `Ns` is that runtime's
//! context with every partition name prefixed by the member's own; everything else is the
//! runtime's. It is built as CW's own test wrappers are (`commonware_runtime::mocks`,
//! `ReadGateContext`).
//!
//! It also carries the member's clock offset (`Skew`, ms): `current` reads the runtime's time
//! plus the offset, and `sleep_until` waits for the runtime's time the offset earlier, as a wall
//! clock stepped by that much (`m1_committee_clock_jump`). `sleep` is the timer's, unchanged.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime};

use commonware_runtime::telemetry::metrics::{Metric, Registered};
use commonware_runtime::{
    BlobVersion, Clock, Error, Handle, Metrics, Name, Spawner, Storage, Supervisor, deterministic,
    signal::Signal,
};
use governor::clock::{Clock as GovernorClock, ReasonablyRealtime};
use rand::{TryCryptoRng, TryRng};

/// A member's clock offset from the runtime's, in ms, shared by its contexts.
pub type Skew = Arc<AtomicI64>;

/// A member's context: the runtime's, with its storage under `prefix`.
#[derive(Clone)]
pub struct Ns<E = deterministic::Context> {
    inner: E,
    prefix: String,
    skew: Skew,
}

impl<E> Ns<E> {
    pub fn new(inner: E, prefix: String) -> Self {
        Self::skewed(inner, prefix, Skew::default())
    }

    /// As `new`, with the member's clock offset.
    pub fn skewed(inner: E, prefix: String, skew: Skew) -> Self {
        Self {
            inner,
            prefix,
            skew,
        }
    }

    fn shift(&self, at: SystemTime, sign: i64) -> SystemTime {
        let skew = self.skew.load(Ordering::Relaxed) * sign;
        let by = Duration::from_millis(skew.unsigned_abs());
        if skew >= 0 { at + by } else { at - by }
    }

    fn partition(&self, partition: &str) -> String {
        format!("{}{partition}", self.prefix)
    }
}

/// Member `i`'s prefix, as the probes outside the node spell it (`durable.rs`).
pub fn prefix(i: usize) -> String {
    format!("m{i}-")
}

impl<E: Supervisor> Supervisor for Ns<E> {
    fn name(&self) -> Name {
        self.inner.name()
    }

    fn child(&self, label: &'static str) -> Self {
        Self::skewed(
            self.inner.child(label),
            self.prefix.clone(),
            self.skew.clone(),
        )
    }

    fn with_attribute(self, key: &'static str, value: impl std::fmt::Display) -> Self {
        Self::skewed(
            self.inner.with_attribute(key, value),
            self.prefix,
            self.skew,
        )
    }
}

impl<E: Spawner> Spawner for Ns<E> {
    fn shared(mut self, blocking: bool) -> Self {
        self.inner = self.inner.shared(blocking);
        self
    }

    fn dedicated(mut self) -> Self {
        self.inner = self.inner.dedicated();
        self
    }

    fn spawn<F, Fut, T>(self, f: F) -> Handle<T>
    where
        F: FnOnce(Self) -> Fut + Send + 'static,
        Fut: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let (prefix, skew) = (self.prefix, self.skew);
        self.inner.spawn(move |inner| {
            f(Self {
                inner,
                prefix,
                skew,
            })
        })
    }

    async fn stop(self, value: i32, timeout: Option<Duration>) -> Result<(), Error> {
        self.inner.stop(value, timeout).await
    }

    fn stopped(&self) -> Signal {
        self.inner.stopped()
    }
}

impl<E: Storage> Storage for Ns<E> {
    type Blob = E::Blob;

    async fn open_versioned(
        &self,
        partition: &str,
        name: &[u8],
        versions: std::ops::RangeInclusive<BlobVersion>,
    ) -> Result<(Self::Blob, u64, BlobVersion), Error> {
        let partition = self.partition(partition);
        self.inner.open_versioned(&partition, name, versions).await
    }

    async fn remove(&self, partition: &str, name: Option<&[u8]>) -> Result<(), Error> {
        self.inner.remove(&self.partition(partition), name).await
    }

    async fn scan(&self, partition: &str) -> Result<Vec<Vec<u8>>, Error> {
        self.inner.scan(&self.partition(partition)).await
    }
}

impl<E: Clock> Clock for Ns<E> {
    fn current(&self) -> SystemTime {
        self.shift(self.inner.current(), 1)
    }

    fn sleep(&self, duration: Duration) -> impl Future<Output = ()> + Send + 'static + use<E> {
        self.inner.sleep(duration)
    }

    fn sleep_until(
        &self,
        deadline: SystemTime,
    ) -> impl Future<Output = ()> + Send + 'static + use<E> {
        self.inner.sleep_until(self.shift(deadline, -1))
    }
}

impl<E: Clock> GovernorClock for Ns<E> {
    type Instant = SystemTime;

    fn now(&self) -> Self::Instant {
        self.current()
    }
}

impl<E: Clock> ReasonablyRealtime for Ns<E> {}

impl<E: Metrics> Metrics for Ns<E> {
    fn register<N: Into<String>, H: Into<String>, M: Metric>(
        &self,
        name: N,
        help: H,
        metric: M,
    ) -> Registered<M> {
        self.inner.register(name, help, metric)
    }

    fn encode(&self) -> String {
        self.inner.encode()
    }
}

impl<E: TryRng> TryRng for Ns<E> {
    type Error = E::Error;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        self.inner.try_next_u32()
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        self.inner.try_next_u64()
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        self.inner.try_fill_bytes(dest)
    }
}

impl<E: TryCryptoRng> TryCryptoRng for Ns<E> {}

#[cfg(test)]
mod tests {
    use super::*;
    use commonware_runtime::{Blob as _, Runner as _};

    /// Two members' partitions of one name are apart; the runtime sees them prefixed.
    #[test]
    fn members_storage_is_apart() {
        deterministic::Runner::default().start(|context| async move {
            let (a, b) = (
                Ns::new(context.child("a"), prefix(0)),
                Ns::new(context.child("b"), prefix(1)),
            );
            let (blob, _) = a.open("signer", b"record").await.unwrap();
            blob.write_at(0, b"a".to_vec(), Default::default())
                .await
                .unwrap();
            blob.sync().await.unwrap();
            drop(blob);
            assert!(b.scan("signer").await.is_err());
            assert_eq!(a.scan("signer").await.unwrap(), vec![b"record".to_vec()]);
            assert_eq!(
                context.scan("m0-signer").await.unwrap(),
                vec![b"record".to_vec()]
            );
        });
    }
}
