//! Spec Z1: secrets are wiped before their heap memory is freed. A test allocator zero-fills every
//! allocation and, while armed, checks every freed block for the test's secret bytes. Stack and
//! register copies are out of reach (Z1 limits).

// Test helpers outside `#[test]` functions; clippy.toml's test allowance does not reach them.
#![allow(clippy::unwrap_used)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use kestrel_crypto::{composite, context};
use sha2::{Digest, Sha512};

const MAX_NEEDLES: usize = 16;
const WINDOW: usize = 16;

static ARMED: AtomicBool = AtomicBool::new(false);
static HITS: AtomicUsize = AtomicUsize::new(0);
/// 16-byte windows of the secrets; written only while disarmed.
static NEEDLES: Mutex<([[u8; WINDOW]; MAX_NEEDLES], usize)> =
    Mutex::new(([[0; WINDOW]; MAX_NEEDLES], 0));
/// Tests share the allocator, so they run one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

struct Scanning;

// SAFETY: every call forwards to `System` with the caller's layout. Freed blocks are read only
// within their own layout, and all of their bytes are initialised because `alloc` zero-fills.
unsafe impl GlobalAlloc for Scanning {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ARMED.load(Ordering::SeqCst) {
            let block = unsafe { std::slice::from_raw_parts(ptr, layout.size()) };
            if let Ok(n) = NEEDLES.lock() {
                let (needles, count) = &*n;
                if needles[..*count]
                    .iter()
                    .any(|w| block.windows(WINDOW).any(|b| b == w))
                {
                    HITS.fetch_add(1, Ordering::SeqCst);
                }
            }
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Scanning = Scanning;

/// Runs `f` with the allocator watching for `secrets`; returns how many freed blocks held one.
fn freed_blocks_holding(secrets: &[&[u8]], f: impl FnOnce()) -> usize {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    {
        let mut n = NEEDLES.lock().unwrap();
        n.1 = 0;
        for s in secrets {
            for w in s.as_chunks::<WINDOW>().0 {
                let i = n.1;
                n.0[i].copy_from_slice(w);
                n.1 += 1;
            }
        }
    }
    HITS.store(0, Ordering::SeqCst);
    ARMED.store(true, Ordering::SeqCst);
    f();
    ARMED.store(false, Ordering::SeqCst);
    HITS.load(Ordering::SeqCst)
}

/// The RFC 8032 expanded key of an Ed25519 seed: (clamped scalar, nonce prefix).
fn expanded(seed: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let h = Sha512::digest(seed);
    let (mut scalar, mut prefix) = ([0u8; 32], [0u8; 32]);
    scalar.copy_from_slice(&h[..32]);
    prefix.copy_from_slice(&h[32..]);
    scalar[0] &= 248;
    scalar[31] &= 127;
    scalar[31] |= 64;
    (scalar, prefix)
}

#[test]
fn ed25519_key_material_wiped_on_drop() {
    let mut sk = [0u8; 64];
    sk[..32].copy_from_slice(&[0x5a; 32]);
    sk[32..].copy_from_slice(b"ed25519 zeroize regression seed!");
    let seed: [u8; 32] = sk[32..].try_into().unwrap();
    let (scalar, prefix) = expanded(&seed);
    let hits = freed_blocks_holding(&[&seed, &scalar, &prefix], || {
        let key = Box::new(composite_key(&sk));
        let _ = key.sign(&tx_ctx(), b"m").unwrap();
        drop(key);
    });
    assert_eq!(hits, 0, "Ed25519 key material left in freed memory");
}

#[test]
fn composite_key_wiped_on_drop() {
    let mut sk = [0u8; 64];
    sk[..32].copy_from_slice(b"ml-dsa xi for zeroize regression");
    sk[32..].copy_from_slice(&[0xa5; 32]);
    let xi: [u8; 32] = sk[..32].try_into().unwrap();
    let hits = freed_blocks_holding(&[&xi, &sk[32..]], || {
        let key = Box::new(composite_key(&sk));
        let exported = Box::new(key.to_bytes());
        drop(exported);
        drop(key);
    });
    assert_eq!(hits, 0, "composite key material left in freed memory");
}

#[test]
fn slh_key_wiped_on_drop() {
    use kestrel_crypto::slh::{SlhPurpose, SlhSigningKey};
    let seed: [u8; 48] = *b"slh-dsa sk.seed!slh-dsa sk.prf!!slh-dsa pk.seed!";
    // SK.seed and SK.prf are secret; PK.seed is public.
    let hits = freed_blocks_holding(&[&seed[..16], &seed[16..32]], || {
        let key = Box::new(SlhSigningKey::from_seed(&seed, SlhPurpose::Checkpoint));
        drop(key);
    });
    assert_eq!(hits, 0, "SLH-DSA key material left in freed memory");
}

/// A valid phrase (24 × "zoo" fails its checksum; "vote" fixes it). Literals are never freed.
const ZOO: &str = "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo vote";
const ZOO_BAD: &str = "zoo  zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo";

#[test]
fn secret_cleanup_on_error() {
    use kestrel_crypto::kdf::{Network, Phrase, account_spending_key};
    // A failed parse copies the phrase into its canonical form before the checksum fails.
    let hits = freed_blocks_holding(&[&ZOO_BAD.as_bytes()[5..21]], || {
        assert!(Phrase::parse(ZOO_BAD).is_err());
        assert!(Phrase::parse(&ZOO_BAD[1..]).is_err());
    });
    assert_eq!(hits, 0, "phrase left in freed memory after a failed parse");

    // A full restore: phrase, seed and derived key are all dropped by the end.
    let mut seed = [0u8; 64];
    pbkdf2::pbkdf2_hmac::<Sha512>(ZOO.as_bytes(), b"mnemonic", 2048, &mut seed);
    let phrase = Phrase::parse(ZOO).unwrap();
    let sk = account_spending_key(&phrase.seed(), Network::Testnet, 0)
        .unwrap()
        .to_bytes();
    drop(phrase);
    let hits = freed_blocks_holding(&[&ZOO.as_bytes()[64..80], &seed, &sk[..]], || {
        let phrase = Phrase::parse(ZOO).unwrap();
        let s = phrase.seed();
        let key = Box::new(account_spending_key(&s, Network::Testnet, 0).unwrap());
        assert_eq!(*key.to_bytes(), *sk);
        drop(key);
        drop(s);
        drop(phrase);
    });
    assert_eq!(
        hits, 0,
        "phrase, seed or key left in freed memory after a restore"
    );
}

fn composite_key(sk: &[u8; 64]) -> composite::CompositeSigningKey {
    composite::CompositeSigningKey::from_bytes(sk, composite::CompositePurpose::AccountSpending)
        .unwrap()
}

fn tx_ctx() -> context::CompositeContext {
    context::CompositeContext::new(context::CompositeRole::Tx, &context::ChainId([1; 32]))
}
