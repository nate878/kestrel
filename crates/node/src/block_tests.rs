//! The consensus block over a Kestrel block's bytes (decision 0041, D-3).

use super::*;
use commonware_codec::{Copying, Decode as _, Encode as _, varint::UInt};
use commonware_consensus::Block as _;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use kestrel_consensus::genesis::genesis_context;
use kestrel_execution::ledger::validity::Chain;
use kestrel_execution::store::testing::{TestStore, layout};
use kestrel_execution::store::testing_chain::{context, genesis, leader};
use kestrel_protocol::block::Block as Raw;
use kestrel_protocol::header::HeaderM1;

/// A store on a four-member genesis, its chain, the genesis block's raw form, and block 1's
/// bytes as the leader of view 1 builds them (empty).
async fn chain_of_two(ctx: &deterministic::Context) -> (TestStore, Chain, Raw, Vec<u8>) {
    let g = genesis(4, 1);
    let chain = Chain::of(&g.encode()).unwrap();
    let store = TestStore::create(ctx.child("create"), &layout("node"), &g.encode())
        .await
        .unwrap();
    let retained = store.retained(0).await.unwrap().unwrap();
    let genesis = Raw {
        header: HeaderM1::decode(&retained.header).unwrap(),
        context: Vec::new(),
        txs: Vec::new(),
    };
    let parent = genesis.digest();
    let bytes = context(1, &leader(&g, 1), &parent);
    let at = genesis.header.timestamp_ms + 250;
    let (store, built) = store.build(&chain, &parent, &bytes, at, []).await.unwrap();
    (store, chain, genesis, built.unwrap())
}

/// The committee's first member, the lowest key (W1), which leads genesis's context.
fn first_member() -> ValidatorKey {
    let g = genesis(4, 1);
    let admitted = kestrel_execution::genesis::admit(&g).unwrap();
    admitted.committee().members()[0].key.clone()
}

#[test]
fn block_digest_is_the_store_digest() {
    deterministic::Runner::default().start(|ctx| async move {
        let (store, chain, genesis, bytes) = chain_of_two(&ctx).await;
        let block =
            Block::decode_cfg(Copying(Block::frame(&bytes).as_slice()), &first_member()).unwrap();
        let (_, certified) = store.certify(&chain, &bytes, &[]).await.unwrap();
        assert_eq!(block.digest(), certified.unwrap());
        assert_eq!(block.digest(), Raw::decode(&bytes).unwrap().digest());
        assert_eq!(block.parent(), genesis.digest());
        assert_eq!(block.height().get(), 1);
        assert_eq!(block.bytes(), bytes.as_slice());
    });
}

#[test]
fn block_codec_round_trips_and_bounds() {
    deterministic::Runner::default().start(|ctx| async move {
        let (_, _, _, bytes) = chain_of_two(&ctx).await;
        let first = first_member();
        let block = Block::decode_cfg(Copying(Block::frame(&bytes).as_slice()), &first).unwrap();
        let encoded = block.encode();
        assert_eq!(encoded.len(), block.encode_size());
        let again = Block::decode_cfg(Copying(encoded.as_ref()), &first).unwrap();
        assert_eq!(again.bytes(), block.bytes());
        assert_eq!(again.context(), block.context());

        // One byte over BLOCK_MAX is refused before the body is read.
        let mut long = Vec::new();
        UInt(BLOCK_MAX as u32 + 1).write(&mut long);
        long.extend(std::iter::repeat_n(0, BLOCK_MAX + 1));
        assert!(Block::decode_cfg(Copying(long.as_slice()), &first).is_err());

        // A context that is not Commonware's canonical encoding is refused.
        let mut raw = Raw::decode(&bytes).unwrap();
        raw.context.push(0);
        let bad = raw.encode().unwrap();
        assert!(Block::decode_cfg(Copying(Block::frame(&bad).as_slice()), &first).is_err());

        assert_eq!(
            Block::max_encode_size(&first),
            UInt(BLOCK_MAX as u32).encode_size() + BLOCK_MAX
        );
    });
}

#[test]
fn genesis_block_has_consensus_genesis_context() {
    deterministic::Runner::default().start(|ctx| async move {
        let (_, _, genesis, _) = chain_of_two(&ctx).await;
        let first = first_member();
        let block = Block::genesis(&genesis.encode().unwrap(), &first).unwrap();
        assert_eq!(block.height().get(), 0);
        assert_eq!(block.digest(), genesis.digest());
        assert_eq!(block.context(), genesis_context::<Block>(&first));
        // Its frame decodes back to the same genesis block under the same configuration.
        let again = Block::decode_cfg(Copying(block.encode().as_ref()), &first).unwrap();
        assert_eq!(again.context(), block.context());
        assert_eq!(again.digest(), block.digest());
    });
}

#[test]
fn body_bound_to_its_header() {
    deterministic::Runner::default().start(|ctx| async move {
        let (_, chain, _, bytes) = chain_of_two(&ctx).await;
        let first = first_member();
        // Another transaction list under the same header: its `tx_root` no longer binds it.
        let mut raw = Raw::decode(&bytes).unwrap();
        let g = genesis(4, 1);
        raw.txs.push(unsigned_tx(&chain));
        let swapped = raw.encode().unwrap();
        assert!(matches!(
            Block::new(swapped.into(), &first),
            Err(BlockError::Bind(_))
        ));
        // Another canonical context under the same header: `context_digest` no longer binds it.
        let mut raw = Raw::decode(&bytes).unwrap();
        let parent = raw.header.parent;
        raw.context = context(2, &leader(&g, 2), &parent);
        let swapped = raw.encode().unwrap();
        assert!(matches!(
            Block::new(swapped.clone().into(), &first),
            Err(BlockError::Bind(_))
        ));
        // The same through CW's framed decode, the path fetched and archived blocks take.
        let framed = Block::frame(&swapped);
        assert!(Block::decode_cfg(Copying(framed.as_slice()), &first).is_err());
    });
}

/// Genesis's body is protocol's: no transactions and a zero `context_digest`, through
/// `Block::new` (marshal's archive, decoded at restart) and `Block::genesis` alike.
#[test]
fn genesis_body_is_protocols() {
    deterministic::Runner::default().start(|ctx| async move {
        let (_, chain, genesis_raw, _) = chain_of_two(&ctx).await;
        let first = first_member();
        let mut digest = genesis_raw.clone();
        digest.header.context_digest = [7; 32].into();
        let mut txs = genesis_raw.clone();
        txs.txs.push(unsigned_tx(&chain));
        txs.header.tx_root = kestrel_protocol::block::tx_root(&txs.txs);
        for bad in [digest, txs] {
            let bytes = bad.encode().unwrap();
            assert!(matches!(
                Block::new(bytes.clone().into(), &first),
                Err(BlockError::Genesis)
            ));
            assert!(matches!(
                Block::genesis(&bytes, &first),
                Err(BlockError::Genesis)
            ));
        }
        assert!(Block::genesis(&genesis_raw.encode().unwrap(), &first).is_ok());
    });
}

#[test]
fn length_bound_before_the_body() {
    let mut long = Vec::new();
    UInt(BLOCK_MAX as u32 + 1).write(&mut long);
    // No body follows: the length alone is refused, not the missing bytes.
    let refused = Block::decode_cfg(Copying(long.as_slice()), &first_member());
    assert!(
        matches!(refused, Err(commonware_codec::Error::InvalidLength(_))),
        "{refused:?}"
    );
}

#[test]
fn genesis_commitment_is_consensus_genesis() {
    deterministic::Runner::default().start(|ctx| async move {
        let (_, _, genesis, _) = chain_of_two(&ctx).await;
        let first = first_member();
        let block = Block::genesis(&genesis.encode().unwrap(), &first).unwrap();
        let expected =
            kestrel_consensus::genesis::genesis_commitment::<Block>(block.digest(), &first);
        assert_eq!(Block::genesis_commitment(&block, &first), expected);
    });
}

/// A transfer that decodes (its signature is never checked here), for a body other than the
/// header's.
fn unsigned_tx(chain: &Chain) -> kestrel_protocol::tx::Transaction {
    use kestrel_crypto::address::Address;
    use kestrel_protocol::tx::{Transaction, Transfer};
    Transaction {
        chain_id: chain.params().chain_id,
        sender: Address::from_hash([1; 32]),
        nonce: 0,
        recent: [0; 32].into(),
        max_fee_per_byte: 0,
        tip: 0,
        keys: None,
        transfer: Transfer {
            recipient: Address::from_hash([2; 32]),
            amount: 1,
            reference: 0,
        },
        signature: [0; kestrel_crypto::composite::SIGNATURE_LEN],
    }
}
