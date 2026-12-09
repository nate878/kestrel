//! Arbitrary key, signature, context and message bytes through the composite decoders and
//! `Verify` (crypto spec, Failure handling). Must never panic.
#![no_main]

use kestrel_crypto::composite::CompositePublicKey;
use kestrel_crypto::context::{ChainId, CompositeContext, CompositeRole};
use libfuzzer_sys::fuzz_target;

/// Takes a u16 big-endian length, then that many bytes (or what is left).
fn take<'a>(data: &mut &'a [u8]) -> &'a [u8] {
    let len = match data {
        [a, b, ..] => usize::from(u16::from_be_bytes([*a, *b])),
        _ => 0,
    };
    let rest = data.get(2..).unwrap_or(&[]);
    let (head, tail) = rest.split_at(len.min(rest.len()));
    *data = tail;
    head
}

fuzz_target!(|data: &[u8]| {
    let [role, rest @ ..] = data else { return };
    let Some((chain, mut rest)) = rest.split_first_chunk::<32>() else { return };
    let role = [
        CompositeRole::Tx,
        CompositeRole::Vote,
        CompositeRole::Handshake,
        CompositeRole::PaymentRequest,
    ][usize::from(*role % 4)];
    let ctx = CompositeContext::new(role, &ChainId(*chain));
    let pk = take(&mut rest);
    let sig = take(&mut rest);
    if let Ok(pk) = CompositePublicKey::from_bytes(pk) {
        let _ = pk.verify(&ctx, rest, sig);
    }
});
