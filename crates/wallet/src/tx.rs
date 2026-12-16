//! Building a signed transfer (execution spec, Transactions): the one copy the sim's load, the
//! devnet's load client and the wallet's `send` share (M1 PR 9 plan, Task 8).
//!
//! The fee cap is the chain's fee per byte; what the transfer costs is
//! `kestrel_execution::ledger::execute::cost`.

use commonware_cryptography::sha256::Digest;
use kestrel_crypto::address::Address;
use kestrel_crypto::composite::{CompositeSigningKey, SIGNATURE_LEN};
use kestrel_crypto::context::{CompositeContext, CompositeRole};
use kestrel_execution::ledger::execute::Params;
use kestrel_protocol::tx::{Keys, Transaction, Transfer as Payment};

/// A transfer before it is signed.
#[derive(Clone, Debug)]
pub struct Transfer {
    pub sender: Address,
    pub nonce: u64,
    /// A committed block's digest (execution V2).
    pub recent: Digest,
    /// The sender's keys, on an account's first send (decision 0039).
    pub keys: Option<Keys>,
    pub to: Address,
    pub amount: u64,
    pub tip: u64,
}

impl Transfer {
    /// The transaction with an all-zero signature; its `message()` is what is signed (role
    /// `tx`, under its chain).
    pub fn unsigned(&self, params: &Params) -> Transaction {
        Transaction {
            chain_id: params.chain_id,
            sender: self.sender,
            nonce: self.nonce,
            recent: self.recent,
            max_fee_per_byte: params.fee_per_byte,
            tip: self.tip,
            keys: self.keys.clone(),
            transfer: Payment {
                recipient: self.to,
                amount: self.amount,
                reference: self.nonce,
            },
            signature: [0; SIGNATURE_LEN],
        }
    }

    /// Signed with `key`, hedged with the system's randomness (crypto spec, signing).
    pub fn sign(
        &self,
        key: &CompositeSigningKey,
        params: &Params,
    ) -> Result<Transaction, kestrel_crypto::Error> {
        let mut tx = self.unsigned(params);
        let context = CompositeContext::new(CompositeRole::Tx, &tx.chain_id);
        tx.signature = key.sign(&context, &tx.message())?;
        Ok(tx)
    }
}
