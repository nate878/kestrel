//! What certification and delivery take (G1, G5): a real block, bound to its header, checked
//! under block validity and executed by the ledger (execution BV1, V), or, behind `test-utils`,
//! a block already executed elsewhere (M1 PR 2 plan, D-3). A real block is read for its header
//! alone until it is bound or executed, and decoded then, so an ancestry walk holds no decoded
//! bodies and a gap is refused before its body is read.

use super::{Block, Error, Header, Pending, Reject, Store, commit::refused, decode_header};
use crate::ledger::{
    execute::{self, View},
    validity::{self, Chain},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use kestrel_protocol::{block::Block as ProtocolBlock, header::HeaderM1};

/// A block as certification and delivery execute it.
pub(super) enum Input<'a> {
    /// A real block's bytes, and the chain's rules it is checked under.
    Real(&'a Chain, &'a [u8]),
    /// A real block this store just filled (BP2), with the executed form the ledger produced
    /// while filling it, through the same step-by-step execution certification uses. Every
    /// other check runs as for `Real`; only the ledger's second run is skipped (decision 0038,
    /// D-3 as amended).
    Built(&'a Chain, &'a [u8], execute::Executed),
    /// A block executed elsewhere, trusted as given (D-3).
    #[cfg(any(test, feature = "test-utils"))]
    Executed(Block),
}

impl Input<'_> {
    /// Binds the body to the header before any lookup by digest (G1, G5). An executed block
    /// carries no body to bind.
    pub(super) fn bind(&self) -> Result<(), Reject> {
        match self {
            Input::Real(chain, bytes) | Input::Built(chain, bytes, _) => {
                decode_bound(chain, bytes).map(|_| ())
            }
            #[cfg(any(test, feature = "test-utils"))]
            Input::Executed(_) => Ok(()),
        }
    }
}

/// Reads a real block's header alone (protocol P1, P2, P6).
fn read<'a>(chain: &'a Chain, bytes: &'a [u8]) -> Result<(Header, Input<'a>), Reject> {
    let header = ProtocolBlock::read_header(bytes).map_err(Reject::Block)?;
    let header = decode_header(&header.encode())?;
    Ok((header, Input::Real(chain, bytes)))
}

/// Decodes a real block whole and binds it (BV1's binding items).
fn decode_bound(chain: &Chain, bytes: &[u8]) -> Result<ProtocolBlock, Reject> {
    let block = ProtocolBlock::decode(bytes).map_err(Reject::Block)?;
    validity::bind(chain, &block).map_err(Reject::Invalid)?;
    Ok(block)
}

#[cfg(any(test, feature = "test-utils"))]
fn decode_executed<'a>(block: Block) -> Result<(Header, Input<'a>), Reject> {
    let header = decode_header(&block.header)?;
    Ok((header, Input::Executed(block)))
}

impl<E, T, S> Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Certification (G1) of a real block's bytes, under `chain`'s rules, with the blocks from
    /// the committed one up to its parent as `ancestry` when the parent's state is not held
    /// (execution AP5). See [`Store::certify_input`].
    pub async fn certify(
        self,
        chain: &Chain,
        block: &[u8],
        ancestry: &[Vec<u8>],
    ) -> Result<(Self, Result<Digest, Reject>), Error> {
        let first = match read(chain, block) {
            Ok(found) => found,
            Err(r) => return Ok((self, Err(r))),
        };
        self.certify_input(first, ancestry.iter(), |b| read(chain, b))
            .await
    }

    /// Certification (G1) of the block this store just filled (BP2), with the executed form
    /// the fill produced: every certification check, without the ledger's second run.
    pub(super) async fn certify_built(
        self,
        chain: &Chain,
        block: &[u8],
        filled: execute::Executed,
    ) -> Result<(Self, Result<Digest, Reject>), Error> {
        let (header, _) = match read(chain, block) {
            Ok(found) => found,
            Err(r) => return Ok((self, Err(r))),
        };
        let none: [&[u8]; 0] = [];
        self.certify_input(
            (header, Input::Built(chain, block, filled)),
            none.into_iter(),
            |b| read(chain, b),
        )
        .await
    }

    /// Delivery (G5) of a finalized real block's bytes, under `chain`'s rules. Bytes whose
    /// header cannot be read are corruption (execution BV3). A block past the next height is
    /// refused as a gap from its header alone, before its body is read; any other block that
    /// fails is corruption. See [`Store::deliver_input`].
    pub async fn deliver(
        self,
        chain: &Chain,
        block: &[u8],
    ) -> Result<(Self, Result<(), Reject>), Error> {
        let (header, input) = read(chain, block).map_err(refused)?;
        self.deliver_input(header, input).await
    }

    /// [`Store::certify`] for blocks executed elsewhere (D-3).
    #[cfg(any(test, feature = "test-utils"))]
    pub async fn certify_executed(
        self,
        block: Block,
        ancestry: Vec<Block>,
    ) -> Result<(Self, Result<Digest, Reject>), Error> {
        let first = match decode_executed(block) {
            Ok(found) => found,
            Err(r) => return Ok((self, Err(r))),
        };
        self.certify_input(first, ancestry.into_iter(), decode_executed)
            .await
    }

    /// [`Store::deliver`] for blocks executed elsewhere (D-3).
    #[cfg(any(test, feature = "test-utils"))]
    pub async fn deliver_executed(self, block: Block) -> Result<(Self, Result<(), Reject>), Error> {
        let (header, input) = decode_executed(block).map_err(refused)?;
        self.deliver_input(header, input).await
    }

    /// Executes a bound block on `parent`'s state, or the committed state for `None`, then
    /// stages it and checks its roots (G1 steps 1–2). A real block first passes BV1's header and
    /// context items against its parent's header, V2 over its ancestors (`lineage`: the blocks
    /// this call executed, oldest first), and every other V item as the ledger executes it. Its
    /// executed form is then held to the changes, receipts and WAL entry bounds before it is
    /// staged (Limits).
    pub(super) async fn run(
        &self,
        input: Input<'_>,
        header: &Header,
        parent: Option<&Pending<S>>,
        lineage: &[Pending<S>],
    ) -> Result<Result<Pending<S>, Reject>, Error> {
        let block = match input {
            Input::Real(chain, bytes) => {
                match self.execute(chain, bytes, parent, lineage, None).await? {
                    Ok(executed) => executed,
                    Err(r) => return Ok(Err(r)),
                }
            }
            Input::Built(chain, bytes, filled) => {
                match self
                    .execute(chain, bytes, parent, lineage, Some(filled))
                    .await?
                {
                    Ok(executed) => executed,
                    Err(r) => return Ok(Err(r)),
                }
            }
            #[cfg(any(test, feature = "test-utils"))]
            Input::Executed(block) => block,
        };
        self.stage(block, header, parent).await
    }

    /// BV1, V2 and the ledger for a real block on `parent`: its executed form. It is decoded and
    /// bound here, an ancestor for the first time. `filled` is the ledger's result from this
    /// store's own fill of the block (BP2), which the same step-by-step execution produced, so
    /// the ledger does not run again; every other check does.
    async fn execute(
        &self,
        chain: &Chain,
        bytes: &[u8],
        parent: Option<&Pending<S>>,
        lineage: &[Pending<S>],
        filled: Option<execute::Executed>,
    ) -> Result<Result<Block, Reject>, Error> {
        let block = match decode_bound(chain, bytes) {
            Ok(block) => block,
            Err(r) => return Ok(Err(r)),
        };
        let parent_header = match parent {
            Some(p) => p.block.header.clone(),
            None => self.committed_header().await?,
        };
        // A real block's parent is a real block: certified here, or committed.
        let Ok(parent_header) = HeaderM1::decode(&parent_header) else {
            return Err(Error::Corrupt(format!(
                "the parent of block {} has no M1 header",
                block.digest()
            )));
        };
        let payout = match validity::check(chain, &block, &parent_header) {
            Ok(payout) => payout,
            Err(r) => return Ok(Err(Reject::Invalid(r))),
        };
        if let Err(r) = self.check_recent(&block, &parent_header, lineage)? {
            return Ok(Err(r));
        }
        let view = View {
            state: &self.state,
            parent: parent.map(|p| &p.state),
        };
        let height = block.header.height;
        let executed = match filled {
            Some(filled) => Ok(filled),
            None => {
                #[cfg(any(test, feature = "test-utils"))]
                self.executed();
                execute::execute(&view, chain.params(), height, &block.txs, &payout)
                    .await
                    .map_err(Error::from)?
            }
        };
        Ok(match executed {
            Ok(executed) => Ok(Block {
                header: block.header.encode().to_vec(),
                changes: executed.changes,
                receipts: executed.receipts,
            }),
            Err(invalid) => Err(Reject::Invalid(validity::BlockReject::Tx(invalid))),
        })
    }

    /// The committed block's header, from the retained-block archive, which keeps it (R3).
    pub(super) async fn committed_header(&self) -> Result<Vec<u8>, Error> {
        let h = self.applied.height;
        match self.archive.get(h).await? {
            Some(retained) => Ok(retained.header),
            None => Err(Error::Corrupt(format!(
                "committed block {h} is not in the retained-block archive"
            ))),
        }
    }
}

/// The ledger's faults as the store's: stored records that disagree are corruption.
impl From<execute::Error> for Error {
    fn from(e: execute::Error) -> Self {
        match e {
            execute::Error::State(e) => e.into(),
            e => Error::Corrupt(format!("execution found corrupt state: {e:?}")),
        }
    }
}
