//! The sync channel's messages (storage Y6, network C3; decision 0053, D-1). Each [`Key`] is a
//! request of Commonware's p2p resolver; each value is the server's reply in CW's codec, at most
//! [`VALUE_MAX`] bytes, so the resolver's response frame fits [`SYNC_REPLY_MAX`].

use crate::channels::{SYNC_REPLY_MAX, SYNC_REQUEST_MAX};
use bytes::BufMut;
use commonware_codec::{
    Buf, EncodeSize, Error, MaxEncodeSize, RangeCfg, Read, ReadExt as _, Write,
};
use commonware_cryptography::sha256::Digest;
use commonware_resolver::p2p::{MAX_RESPONSE_OVERHEAD, REQUEST_OVERHEAD};
use commonware_storage::{
    merkle::MAX_PINNED_NODES,
    qmdb::sync::{Request, Response},
};
use commonware_utils::Span;
use core::fmt;
use kestrel_execution::state::{Family, Offer, Witness, response_cfg};
use kestrel_execution::store::{BACKFILL_BATCH, FINALIZATION_MAX, MAX_RECEIPTS, Retained};
use kestrel_protocol::header::{HEADER_MAX, HEADER_PREFIX};
use kestrel_protocol::receipts::Receipt;

/// The largest value a server sends: the sync frame less the resolver's response framing.
pub const VALUE_MAX: usize = SYNC_REPLY_MAX - MAX_RESPONSE_OVERHEAD;

/// What a syncing node asks a member for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    /// The member's published tip: its header, the sync offer at it and its finalization
    /// (Y6.1). A member without that finalization does not answer (Y6).
    Offer,
    /// Y1's state operations or boundary, as CW's own request (Y6.2–Y6.3).
    State(Request<Family>),
    /// Y2's pinned history nodes at b (Y6.4).
    Pins(u64),
    /// Y3's retained blocks `top`, `top − 1`, …, at most `count` of them, newest first (Y6.4).
    Blocks { top: u64, count: u16 },
}

impl Span for Key {}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offer => write!(f, "offer"),
            Self::State(request) => write!(f, "state {request:?}"),
            Self::Pins(b) => write!(f, "pins at {b}"),
            Self::Blocks { top, count } => write!(f, "{count} blocks from {top}"),
        }
    }
}

impl Write for Key {
    fn write(&self, buf: &mut impl BufMut) {
        match self {
            Self::Offer => 0u8.write(buf),
            Self::State(request) => {
                1u8.write(buf);
                request.write(buf);
            }
            Self::Pins(b) => {
                2u8.write(buf);
                b.write(buf);
            }
            Self::Blocks { top, count } => {
                3u8.write(buf);
                top.write(buf);
                count.write(buf);
            }
        }
    }
}

impl EncodeSize for Key {
    fn encode_size(&self) -> usize {
        1 + match self {
            Self::Offer => 0,
            Self::State(request) => request.encode_size(),
            Self::Pins(_) => 8,
            Self::Blocks { .. } => 8 + 2,
        }
    }
}

impl MaxEncodeSize for Key {
    const MAX_ENCODE_SIZE: usize = 1 + Request::<Family>::MAX_ENCODE_SIZE;
}

// Every request, in the resolver's framing, fits the sync channel's request bound.
const _: () = assert!(Key::MAX_ENCODE_SIZE + REQUEST_OVERHEAD <= SYNC_REQUEST_MAX);

impl Read for Key {
    type Cfg = ();

    fn read_cfg(buf: &mut impl Buf, _: &()) -> Result<Self, Error> {
        match u8::read(buf)? {
            0 => Ok(Self::Offer),
            1 => Ok(Self::State(Request::read(buf)?)),
            2 => Ok(Self::Pins(u64::read(buf)?)),
            3 => {
                let top = u64::read(buf)?;
                let count = u16::read(buf)?;
                if count == 0 || usize::from(count) > BACKFILL_BATCH {
                    return Err(Error::Invalid("Key", "blocks count outside 1..=256"));
                }
                Ok(Self::Blocks { top, count })
            }
            tag => Err(Error::InvalidEnum(tag)),
        }
    }
}

/// The reply to [`Key::Offer`]: the published tip's header bytes, the sync offer at it, read
/// with it (Y6.1), and marshal's finalization of it.
#[derive(Clone, Debug)]
pub struct Tip {
    pub header: Vec<u8>,
    pub offer: Offer,
    pub finalization: Vec<u8>,
}

impl Write for Tip {
    fn write(&self, buf: &mut impl BufMut) {
        self.header.write(buf);
        self.offer.root.write(buf);
        self.offer.ops_root.write(buf);
        self.offer.witness.write(buf);
        self.offer.range.start.write(buf);
        self.offer.range.end.write(buf);
        self.offer.last.write(buf);
        self.finalization.write(buf);
    }
}

impl EncodeSize for Tip {
    fn encode_size(&self) -> usize {
        self.header.encode_size()
            + self.offer.root.encode_size()
            + self.offer.ops_root.encode_size()
            + self.offer.witness.encode_size()
            + 16
            + self.offer.last.encode_size()
            + self.finalization.encode_size()
    }
}

impl Read for Tip {
    type Cfg = ();

    fn read_cfg(buf: &mut impl Buf, _: &()) -> Result<Self, Error> {
        let header = Vec::<u8>::read_cfg(buf, &(header_range(), ()))?;
        let root = Digest::read(buf)?;
        let ops_root = Digest::read(buf)?;
        let witness = Witness::read(buf)?;
        let (start, end) = (u64::read(buf)?, u64::read(buf)?);
        if start > end {
            return Err(Error::Invalid("Tip", "range start above its end"));
        }
        // The last commit's proof: one operation (D-8).
        let last = Response::read_cfg(buf, &response_cfg(1))?;
        let finalization = Vec::<u8>::read_cfg(buf, &((..=FINALIZATION_MAX).into(), ()))?;
        Ok(Self {
            header,
            offer: Offer {
                root,
                ops_root,
                witness,
                range: start..end,
                last,
            },
            finalization,
        })
    }
}

/// The reply to [`Key::Pins`]: at most CW's `MAX_PINNED_NODES` digests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pins(pub Vec<Digest>);

impl Write for Pins {
    fn write(&self, buf: &mut impl BufMut) {
        self.0.write(buf);
    }
}

impl EncodeSize for Pins {
    fn encode_size(&self) -> usize {
        self.0.encode_size()
    }
}

impl Read for Pins {
    type Cfg = ();

    fn read_cfg(buf: &mut impl Buf, _: &()) -> Result<Self, Error> {
        Ok(Self(Vec::read_cfg(
            buf,
            &((..=MAX_PINNED_NODES).into(), ()),
        )?))
    }
}

/// The reply to [`Key::Blocks`]: 1 to [`BACKFILL_BATCH`] retained blocks, newest first (Y3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocks(pub Vec<Retained>);

/// One retained block's encoded size in a [`Blocks`] reply.
pub fn block_size(block: &Retained) -> usize {
    block.header.encode_size() + block.receipts.encode_size()
}

impl Write for Blocks {
    fn write(&self, buf: &mut impl BufMut) {
        self.0.len().write(buf);
        for block in &self.0 {
            block.header.write(buf);
            block.receipts.write(buf);
        }
    }
}

impl EncodeSize for Blocks {
    fn encode_size(&self) -> usize {
        self.0.len().encode_size() + self.0.iter().map(block_size).sum::<usize>()
    }
}

impl Read for Blocks {
    type Cfg = ();

    fn read_cfg(buf: &mut impl Buf, _: &()) -> Result<Self, Error> {
        let count = usize::read_cfg(buf, &RangeCfg::new(1..=BACKFILL_BATCH))?;
        let mut blocks = Vec::with_capacity(count);
        for _ in 0..count {
            let header = Vec::<u8>::read_cfg(buf, &(header_range(), ()))?;
            let receipts = Vec::<Receipt>::read_cfg(buf, &((..=MAX_RECEIPTS).into(), ()))?;
            blocks.push(Retained { header, receipts });
        }
        Ok(Self(blocks))
    }
}

fn header_range() -> RangeCfg<usize> {
    RangeCfg::new(HEADER_PREFIX..=HEADER_MAX)
}
