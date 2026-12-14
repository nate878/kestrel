//! V2's lookup (execution spec; decision 0038). A block's ancestors are walked by parent link
//! from its parent, through the blocks this call executed, the cache, then the index of
//! committed headers, until every transaction's `recent` is found or an ancestor falls outside
//! the window. BV1's 50 ms spacing bounds the headers it reads to 12,000, all in memory.

use super::{Error, Header, Pending, Reject, Store, archive::BlockArchive, decode_header};
use crate::ledger::validity::{BlockReject, RECENT_HEIGHTS, in_window};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use kestrel_protocol::{block::Block as ProtocolBlock, header::HeaderM1};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What V2's walk reads of a block: its digest, its parent's, and its time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Link {
    pub digest: Digest,
    pub parent: Digest,
    pub timestamp_ms: u64,
}

impl Link {
    pub(super) fn of(header: &Header) -> Self {
        Self {
            digest: header.digest,
            parent: header.parent,
            timestamp_ms: header.timestamp_ms,
        }
    }
}

/// The committed headers of at most [`RECENT_HEIGHTS`] heights up to the committed one, one per
/// height from `first`, each the parent of the next: every committed ancestor a block the store
/// can certify reads. Extended at commit and rebuilt at open from the archive, which R3 keeps
/// for those heights (decision 0038).
#[derive(Default)]
pub(super) struct Index {
    first: u64,
    links: VecDeque<Link>,
    /// Each held link's height, by digest: admission's lookup (network T2; decision 0039).
    by_digest: BTreeMap<Digest, u64>,
}

impl Index {
    /// Adds the next committed header, dropping the oldest past [`RECENT_HEIGHTS`]. A header
    /// that is not at the next height, or not on the last one, is corruption.
    pub(super) fn push(&mut self, header: &Header) -> Result<(), Error> {
        if let Some(last) = self.links.back() {
            let next = self.first.saturating_add(self.links.len() as u64);
            if header.height != next || header.parent != last.digest {
                return Err(Error::Corrupt(format!(
                    "committed block {} at height {} does not extend the committed headers at {}",
                    header.digest,
                    header.height,
                    next.saturating_sub(1)
                )));
            }
        } else {
            self.first = header.height;
        }
        self.links.push_back(Link::of(header));
        self.by_digest.insert(header.digest, header.height);
        while self.links.len() as u64 > RECENT_HEIGHTS {
            if let Some(oldest) = self.links.pop_front() {
                self.by_digest.remove(&oldest.digest);
            }
            self.first = self.first.saturating_add(1);
        }
        Ok(())
    }

    /// The time of the committed block `digest`, if the index holds it.
    pub(super) fn time_of(&self, digest: &Digest) -> Option<u64> {
        let height = *self.by_digest.get(digest)?;
        self.get(height).map(|link| link.timestamp_ms)
    }

    /// The committed headers of the archive from `max(floor, h + 1 − RECENT_HEIGHTS)` through
    /// `h`, at open (G4, after the archive is checked). A missing or malformed header there is
    /// corruption.
    pub(super) async fn rebuild<C: commonware_storage::Context>(
        archive: &BlockArchive<C>,
        floor: u64,
        h: u64,
    ) -> Result<Self, Error> {
        let mut index = Self::default();
        let from = floor.max(h.saturating_add(1).saturating_sub(RECENT_HEIGHTS));
        for height in from..=h {
            let read = archive.get(height).await.map_err(|e| match e {
                Error::Corrupt(what) => Error::Corrupt(format!("committed block {height}: {what}")),
                e => e,
            })?;
            let Some(retained) = read else {
                return Err(Error::Corrupt(format!(
                    "committed block {height} is not in the retained-block archive"
                )));
            };
            let header = decode_header(&retained.header).map_err(|r| {
                Error::Corrupt(format!(
                    "the archive's header at height {height} does not decode: {r:?}"
                ))
            })?;
            index.push(&header)?;
        }
        Ok(index)
    }

    pub(super) fn get(&self, height: u64) -> Option<&Link> {
        let offset = usize::try_from(height.checked_sub(self.first)?).ok()?;
        self.links.get(offset)
    }

    /// The lowest and highest heights held.
    #[cfg(test)]
    pub(super) fn range(&self) -> Option<(u64, u64)> {
        let len = self.links.len() as u64;
        (len > 0).then(|| (self.first, self.first + len - 1))
    }
}

impl<E, T, S> Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// V2 for every transaction of `block` on `parent`: its `recent` is an ancestor, genesis
    /// included, less than `RECENT_MS` older than the block. A refusal names the first
    /// transaction whose `recent` is not.
    pub(super) fn check_recent(
        &self,
        block: &ProtocolBlock,
        parent: &HeaderM1,
        lineage: &[Pending<S>],
    ) -> Result<Result<(), Reject>, Error> {
        let mut wanted: BTreeSet<Digest> = block.txs.iter().map(|tx| tx.recent).collect();
        // BV1 bound the block's parent link to `parent`, so its digest is not hashed again.
        let parent_link = Link {
            digest: block.header.parent,
            parent: parent.parent,
            timestamp_ms: parent.timestamp_ms,
        };
        // Nothing more is read once every `recent` is found.
        self.walk(
            block.header.timestamp_ms,
            (parent.height, parent_link),
            lineage,
            |d| {
                wanted.remove(d);
                !wanted.is_empty()
            },
        )?;
        Ok(
            match block.txs.iter().position(|tx| wanted.contains(&tx.recent)) {
                Some(index) => Err(Reject::Invalid(BlockReject::Recent { index })),
                None => Ok(()),
            },
        )
    }

    /// Every digest a transaction in a block at `timestamp_ms` on `parent` may name (V2): the
    /// builder's filter (BP2), from the same walk as [`Store::check_recent`].
    pub(super) fn window(
        &self,
        timestamp_ms: u64,
        parent: (u64, Link),
    ) -> Result<BTreeSet<Digest>, Error> {
        let mut found = BTreeSet::new();
        self.walk(timestamp_ms, parent, &[], |d| {
            found.insert(*d);
            true
        })?;
        Ok(found)
    }

    /// Visits the digests of the ancestors of a block at `timestamp_ms`, from its parent at
    /// (height, link) down, while they are in V2's window and `visit` asks for more.
    fn walk(
        &self,
        timestamp_ms: u64,
        (mut height, mut at): (u64, Link),
        lineage: &[Pending<S>],
        mut visit: impl FnMut(&Digest) -> bool,
    ) -> Result<(), Error> {
        while in_window(timestamp_ms, at.timestamp_ms) {
            let (true, Some(below)) = (visit(&at.digest), height.checked_sub(1)) else {
                break;
            };
            at = self.ancestor(below, &at.parent, lineage)?;
            height = below;
        }
        Ok(())
    }

    /// The ancestor `digest` at `height`. A certified block descends from the committed one,
    /// and every cached block's parent is cached or committed, so an ancestor that is neither
    /// executed in this call nor cached is the committed block at its height, which the index
    /// holds. Anything else is corruption.
    fn ancestor(
        &self,
        height: u64,
        digest: &Digest,
        lineage: &[Pending<S>],
    ) -> Result<Link, Error> {
        let key = (height, *digest);
        // `lineage` is one block per height, oldest first, so its block at `height` is found by
        // offset; its digest is checked as a cached block's key is.
        let in_lineage = lineage.first().and_then(|first| {
            let offset = height.checked_sub(first.header.height)?;
            lineage.get(usize::try_from(offset).ok()?)
        });
        let held = in_lineage
            .filter(|p| (p.header.height, p.header.digest) == key)
            .or_else(|| self.pending.get(&key));
        if let Some(p) = held {
            return Ok(Link::of(&p.header));
        }
        match self.recent.get(height) {
            Some(link) if link.digest == *digest => Ok(*link),
            Some(_) => Err(Error::Corrupt(format!(
                "the committed header at height {height} is not ancestor {digest}"
            ))),
            None => Err(Error::Corrupt(format!(
                "ancestor {digest} at height {height} is neither held nor committed"
            ))),
        }
    }
}
