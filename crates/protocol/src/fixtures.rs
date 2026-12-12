//! Test fixtures shared by the protocol tests: fixed keys, a signed transfer and hex.

use crate::tx::{Keys, Transaction, Transfer};
use commonware_cryptography::sha256::Digest;
use kestrel_crypto::{
    address::{Address, fingerprint},
    composite::{CompositePurpose, CompositeSigningKey, SIGNATURE_LEN},
    context::{ChainId, CompositeContext, CompositeRole},
    slh::{SlhPurpose, SlhSigningKey},
};

pub(crate) const CHAIN: ChainId = ChainId([0xc4; 32]);

pub(crate) fn spending() -> CompositeSigningKey {
    CompositeSigningKey::from_bytes(&[7; 64], CompositePurpose::AccountSpending).unwrap()
}

pub(crate) fn tx_ctx() -> CompositeContext {
    CompositeContext::new(CompositeRole::Tx, &CHAIN)
}

/// A signed transfer from the wallet account of the fixed keys, with or without first-send keys.
pub(crate) fn transfer(keys: bool) -> Transaction {
    let spending = spending();
    let recovery = SlhSigningKey::from_seed(&[9; 48], SlhPurpose::AccountRecovery).public_key();
    let mut tx = Transaction {
        chain_id: CHAIN,
        sender: Address::wallet_account(&spending.public_key(), &recovery),
        nonce: 3,
        recent: Digest::from([0x5e; 32]),
        max_fee_per_byte: 10,
        tip: 1,
        keys: keys.then(|| Keys {
            public_key: *spending.public_key().as_bytes(),
            recovery: fingerprint(&recovery),
        }),
        transfer: Transfer {
            recipient: Address::from_hash([0xa1; 32]),
            amount: 1_000,
            reference: 42,
        },
        signature: [0; SIGNATURE_LEN],
    };
    tx.signature = spending.sign(&tx_ctx(), &tx.message()).unwrap();
    tx
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}
