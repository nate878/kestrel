//! Arbitrary bytes through the wallet's state-proof decoder and verifier (wallet-trust B1, S1).
//! Must never panic; any accepted input must re-encode to itself, and verifying it against the
//! root scheme 1 binds to its own `qmdb_root` reaches Commonware's verifier without panicking.
#![no_main]

use kestrel_execution::state::scheme1;
use kestrel_wallet::proof::StateProof;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(proof) = StateProof::decode(data) else { return };
    assert_eq!(proof.encode().as_deref(), Ok(data));
    let state_root = scheme1(&proof.qmdb_root);
    let account = proof.account.clone();
    let _ = proof.verify(&state_root, &account);
});
