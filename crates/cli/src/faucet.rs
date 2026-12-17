//! `kestrel faucet <amount>` (network D7), devnet builds only: test KSTL for this wallet from
//! the test phrase's account 65, which genesis funds for the faucet alone, through `send`'s
//! verified path (H2: `✔` only on a verified, saved receipt; H3 and P3 otherwise). It sends
//! once: a lost nonce race (two machines at once) or an unconfirmed payment is reported, and
//! the person runs it again after `kestrel balance`.

use crate::account::{self, Failed};
use crate::send::{Payer, pay};
use crate::wallet;

/// The test phrase's account the faucet pays from.
pub const FAUCET: u32 = 65;

pub fn run(json: bool, node: Option<usize>, amount: &str) -> Result<(), Failed> {
    let amount = crate::output::parse_amount(amount).map_err(Failed::from)?;
    let mut chain = crate::chain::select(&account::home()?, node)?;
    let faucet = crate::devnet::test_account(FAUCET).map_err(Failed::from)?;
    // Funded at genesis, or this devnet has no faucet (D7): the genesis, not live state, says.
    if !chain.funded.contains(&faucet.address) {
        return Err(Failed::from(
            "This devnet has no faucet; create a new one.".to_string(),
        ));
    }
    let dir = wallet::wallet_dir()?;
    wallet::with_runtime(&dir, move |ctx| async move {
        let to = account::maybe_address(&ctx).await?.ok_or_else(|| {
            Failed::from("No wallet yet. Create one with kestrel wallet create.".to_string())
        })?;
        let payer = Payer {
            address: faucet.address,
            signing: faucet.key,
            tx_keys: faucet.keys,
            own: false,
            empty: "This devnet has no faucet; create a new one.",
        };
        pay(&ctx, &mut chain, json, payer, to, amount, None).await
    })?
}
