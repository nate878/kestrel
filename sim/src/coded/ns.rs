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
//!
//! And it carries the member's marshal `Hold`: while it is on, a sync of a blob in one of
//! marshal's partitions completes only after it is lifted, as on a disk whose flushes stall.
//! `start_sync` still returns at once, with a handle that waits, so marshal's actor keeps
//! running (`m1_finalize_after_execution`). Reads and writes go through, including writes with
//! `WriteOptions::SYNC` (CW's metadata flushes, such as marshal's floor): the hold covers the
//! `sync` and `start_sync` barriers that marshal's block durability waits on, not every durable
//! byte (Codex 6f, Medium 3).
//!
//! And its record `Crash` point (`crash.rs`): every durable operation on the signer record's
//! partition, a `WriteOptions::SYNC` write or a `sync`, passes it. The record syncs with CW
//! `Metadata::sync`, which never uses `start_sync`. Provisioning (K7) also draws the member's
//! seed key from `Member::draw` (`node::provision_record`; decision 0054).

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime};

use commonware_runtime::telemetry::metrics::{Metric, Registered};
use commonware_runtime::{
    Blob, BlobVersion, Clock, Error, Handle, IoBufs, IoBufsMut, Metrics, Name, ReadOptions,
    Spawner, Storage, Supervisor, WriteOptions, deterministic, signal::Signal,
};
use commonware_utils::sync::Mutex;
use futures::channel::oneshot;
use governor::clock::{Clock as GovernorClock, ReasonablyRealtime};
use kestrel_node::archives::MARSHAL;
use rand::{TryCryptoRng, TryRng};

use crate::coded::crash::{At, Crash, Write};

/// A member's clock offset from the runtime's, in ms, shared by its contexts.
pub type Skew = Arc<AtomicI64>;

/// A hold on a member's marshal syncs, kept across restarts.
#[derive(Clone, Default)]
pub struct Hold(Arc<Mutex<Held>>);

#[derive(Default)]
struct Held {
    on: bool,
    /// Syncs parked since the hold was last put on.
    parked: usize,
    waiting: Vec<oneshot::Sender<()>>,
}

impl Hold {
    /// Puts the hold on, or lifts it and releases every parked sync.
    pub fn set(&self, on: bool) {
        let mut held = self.0.lock();
        if on && !held.on {
            held.parked = 0;
        }
        held.on = on;
        if !on {
            for waiting in held.waiting.drain(..) {
                let _ = waiting.send(());
            }
        }
    }

    pub fn parked(&self) -> usize {
        self.0.lock().parked
    }

    /// While the hold is on, a receiver that resolves when it is lifted.
    fn park(&self) -> Option<oneshot::Receiver<()>> {
        let mut held = self.0.lock();
        held.on.then(|| {
            held.parked += 1;
            let (sender, receiver) = oneshot::channel();
            held.waiting.push(sender);
            receiver
        })
    }
}

/// What a member's contexts share, kept across its restarts.
#[derive(Clone, Default)]
pub struct Member {
    pub skew: Skew,
    pub hold: Hold,
    pub crash: Crash,
    /// Bytes the next random draws return, then the runtime's: provisioning draws the
    /// member's committee key through the signer's own K7 path (`node::provision_record`).
    pub draw: Draw,
    /// How many times the member lost its stores (decision 0053, D-5): every partition but the
    /// signer record and the vote journal is read under this generation, so a member that lost
    /// them starts with none.
    pub lost: Arc<core::sync::atomic::AtomicU32>,
}

/// Bytes queued for a member's next random draws.
pub type Draw = Arc<Mutex<Vec<u8>>>;

/// A member's context: the runtime's, with its storage under `prefix`.
#[derive(Clone)]
pub struct Ns<E = deterministic::Context> {
    inner: E,
    prefix: String,
    member: Member,
}

impl<E> Ns<E> {
    pub fn new(inner: E, prefix: String) -> Self {
        Self::member(inner, prefix, Member::default())
    }

    /// As `new`, with what the member's contexts share.
    pub fn member(inner: E, prefix: String, member: Member) -> Self {
        Self {
            inner,
            prefix,
            member,
        }
    }

    /// The member's queued draws (`Member::draw`).
    pub fn draw(&self) -> &Draw {
        &self.member.draw
    }

    fn shift(&self, at: SystemTime, sign: i64) -> SystemTime {
        let skew = self.member.skew.load(Ordering::Relaxed) * sign;
        let by = Duration::from_millis(skew.unsigned_abs());
        if skew >= 0 { at + by } else { at - by }
    }

    fn partition(&self, partition: &str) -> String {
        let kept = partition == kestrel_signer::PARTITION || partition.starts_with("voter-");
        match self.member.lost.load(Ordering::Relaxed) {
            _ if kept => format!("{}{partition}", self.prefix),
            n => format!("{}{partition}", generation(&self.prefix, n)),
        }
    }
}

/// Member `i`'s prefix, as the probes outside the node spell it (`durable.rs`).
pub fn prefix(i: usize) -> String {
    format!("m{i}-")
}

/// The prefix of a member's stores and marshal's data after `lost` losses (`Member::lost`).
pub fn generation(prefix: &str, lost: u32) -> String {
    match lost {
        0 => prefix.to_string(),
        n => format!("{prefix}g{n}-"),
    }
}

impl<E: Supervisor> Supervisor for Ns<E> {
    fn name(&self) -> Name {
        self.inner.name()
    }

    fn child(&self, label: &'static str) -> Self {
        Self::member(
            self.inner.child(label),
            self.prefix.clone(),
            self.member.clone(),
        )
    }

    fn with_attribute(self, key: &'static str, value: impl std::fmt::Display) -> Self {
        Self::member(
            self.inner.with_attribute(key, value),
            self.prefix,
            self.member,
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
        let (prefix, member) = (self.prefix, self.member);
        self.inner.spawn(move |inner| {
            f(Self {
                inner,
                prefix,
                member,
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

impl<E: Storage + Spawner + Supervisor> Storage for Ns<E> {
    type Blob = HeldBlob<E::Blob, E>;

    async fn open_versioned(
        &self,
        partition: &str,
        name: &[u8],
        versions: std::ops::RangeInclusive<BlobVersion>,
    ) -> Result<(Self::Blob, u64, BlobVersion), Error> {
        let held = partition
            .starts_with(MARSHAL)
            .then(|| (self.member.hold.clone(), self.inner.child("held_sync")));
        let crash = (partition == kestrel_signer::PARTITION)
            .then(|| (self.member.crash.clone(), name.to_vec()));
        let partition = self.partition(partition);
        let (inner, len, version) = self
            .inner
            .open_versioned(&partition, name, versions)
            .await?;
        let inner = Arc::new(inner);
        Ok((HeldBlob { inner, held, crash }, len, version))
    }

    async fn remove(&self, partition: &str, name: Option<&[u8]>) -> Result<(), Error> {
        self.inner.remove(&self.partition(partition), name).await
    }

    async fn scan(&self, partition: &str) -> Result<Vec<Vec<u8>>, Error> {
        self.inner.scan(&self.partition(partition)).await
    }
}

/// A member's blob; one of marshal's carries the member's hold and a spawner for its syncs,
/// and one of the signer record's its crash point and the copy's name.
pub struct HeldBlob<B, E> {
    inner: Arc<B>,
    held: Option<(Hold, E)>,
    crash: Option<(Crash, Vec<u8>)>,
}

impl<B: Blob, E: Spawner + Supervisor> HeldBlob<B, E> {
    fn park(&self) -> Option<(oneshot::Receiver<()>, &E)> {
        let (hold, spawner) = self.held.as_ref()?;
        hold.park().map(|lifted| (lifted, spawner))
    }
}

impl<B: Blob, E: Spawner + Supervisor> Blob for HeldBlob<B, E> {
    fn read_at_buf(
        &self,
        offset: u64,
        len: usize,
        bufs: impl Into<IoBufsMut> + Send,
        options: ReadOptions,
    ) -> impl Future<Output = Result<IoBufsMut, Error>> + Send {
        self.inner.read_at_buf(offset, len, bufs, options)
    }

    fn read_at(
        &self,
        offset: u64,
        len: usize,
        options: ReadOptions,
    ) -> impl Future<Output = Result<IoBufsMut, Error>> + Send {
        self.inner.read_at(offset, len, options)
    }

    fn read_many(
        &self,
        ranges: &[(u64, usize)],
        options: ReadOptions,
    ) -> impl futures::Stream<Item = Result<(usize, IoBufsMut), Error>> + Send {
        self.inner.read_many(ranges, options)
    }

    fn start_read_many(
        &self,
        ranges: &[(u64, usize)],
        options: ReadOptions,
    ) -> impl Future<Output = Handle<Vec<IoBufsMut>>> + Send {
        self.inner.start_read_many(ranges, options)
    }

    async fn write_at(
        &self,
        offset: u64,
        bufs: impl Into<IoBufs> + Send,
        options: WriteOptions,
    ) -> Result<(), Error> {
        let Some((crash, copy)) = &self.crash else {
            return self.inner.write_at(offset, bufs, options).await;
        };
        let buf = bufs.into().coalesce();
        let write = Write::At(offset, buf.as_ref().to_vec());
        if !options.contains(WriteOptions::SYNC) {
            crash.wrote(copy, write);
            return self.inner.write_at(offset, buf, options).await;
        }
        let at = crash.durable(copy, Some(write));
        halt_if(at, At::Before).await;
        self.inner.write_at(offset, buf, options).await?;
        halt_if(at, At::After).await;
        Ok(())
    }

    async fn resize(&self, len: u64) -> Result<(), Error> {
        if let Some((crash, copy)) = &self.crash {
            crash.wrote(copy, Write::Resize(len));
        }
        self.inner.resize(len).await
    }

    async fn sync(&self) -> Result<(), Error> {
        if let Some((lifted, _)) = self.park() {
            let _ = lifted.await;
        }
        let at = self
            .crash
            .as_ref()
            .and_then(|(crash, copy)| crash.durable(copy, None));
        halt_if(at, At::Before).await;
        self.inner.sync().await?;
        halt_if(at, At::After).await;
        Ok(())
    }

    async fn start_sync(&self) -> Handle<()> {
        let Some((lifted, spawner)) = self.park() else {
            return self.inner.start_sync().await;
        };
        let inner = self.inner.clone();
        spawner.child("sync").spawn(move |_| async move {
            let _ = lifted.await;
            inner.sync().await.expect("a held marshal sync");
        })
    }
}

/// Halts the caller for good when its crash point is `here`.
async fn halt_if(at: Option<At>, here: At) {
    if at == Some(here) {
        futures::future::pending::<()>().await;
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
        let mut draw = self.member.draw.lock();
        if draw.len() < dest.len() {
            return self.inner.try_fill_bytes(dest);
        }
        let rest = draw.split_off(dest.len());
        dest.copy_from_slice(&draw);
        *draw = rest;
        Ok(())
    }
}

impl<E: TryCryptoRng> TryCryptoRng for Ns<E> {}

#[cfg(test)]
mod tests {
    use super::*;
    use commonware_runtime::Runner as _;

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
