//! Spike S2 differential tests (spec D1–D5, N5). Kestrel's production decode-and-verify paths are
//! compared with libcrux and aws-lc-rs on honest signatures and their mutations. The input count per
//! test comes from `KESTREL_DIFF_ITERS` (default 400); the pass-bar run uses a release build.

use std::sync::atomic::{AtomicU64, Ordering};

use ml_dsa::MlDsa44;

use crate::composite::*;
use crate::references::*;
use crate::testutil::*;

// ---- Kestrel verdicts, through the production functions. ----

pub(crate) fn kestrel_composite(i: &Input) -> bool {
    CompositePublicKey::from_bytes(&i.pk)
        .and_then(|k| k.verify_raw(&i.ctx, &i.msg, &i.sig))
        .is_ok()
}

fn kestrel_mldsa(i: &Input) -> bool {
    let (Ok(vk), Ok(sig)) = (decode_mldsa_pk(&i.pk), decode_mldsa_sig(&i.sig)) else {
        return false;
    };
    vk.verify_with_context(&i.msg, &i.ctx, &sig)
}

fn kestrel_ed(i: &Input) -> bool {
    let (Ok(vk), Ok(sig)) = (decode_ed25519_key(&i.pk), decode_ed25519_sig(&i.sig)) else {
        return false;
    };
    vk.verify(&sig, &i.msg).is_ok()
}

// ---- Inputs and mutations (D4). ----

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Composite,
    MlDsa,
    Ed25519,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Composite => "D1 composite",
            Self::MlDsa => "D2 ML-DSA-44",
            Self::Ed25519 => "D3 Ed25519",
        }
    }
}

#[derive(Clone)]
pub(crate) struct Input {
    pub(crate) pk: Vec<u8>,
    pub(crate) ctx: Vec<u8>,
    pub(crate) msg: Vec<u8>,
    pub(crate) sig: Vec<u8>,
}

/// SplitMix64: a reproducible stream for choosing keys, messages and mutations.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

fn base(kind: Kind, rng: &mut Rng) -> Input {
    let sk: [u8; 64] = rng.bytes(64).try_into().unwrap();
    let len = rng.below(200);
    let msg = rng.bytes(len);
    match kind {
        Kind::Composite => {
            let len = rng.below(80);
            let ctx = rng.bytes(len);
            let k = CompositeSigningKey::from_bytes(&sk);
            let mp = m_prime(LABEL, &ctx, &msg);
            let mut sig = k.mldsa_sign(&mp).unwrap().to_vec();
            sig.extend_from_slice(
                &ed25519_consensus::SigningKey::from(*k.ed_seed())
                    .sign(&mp)
                    .to_bytes(),
            );
            Input {
                pk: k.public_key().as_bytes().to_vec(),
                ctx,
                msg,
                sig,
            }
        }
        Kind::MlDsa => {
            let k = ml_dsa::SigningKey::<MlDsa44>::from_seed(&sk[..32].try_into().unwrap());
            let sig = k
                .expanded_key()
                .sign_deterministic(&msg, b"")
                .unwrap()
                .encode()
                .to_vec();
            let pk = k.expanded_key().verifying_key().encode().to_vec();
            Input {
                pk,
                ctx: vec![],
                msg,
                sig,
            }
        }
        Kind::Ed25519 => {
            let k = ed25519_consensus::SigningKey::from(<[u8; 32]>::try_from(&sk[..32]).unwrap());
            let sig = k.sign(&msg).to_bytes().to_vec();
            let pk = ed25519_consensus::VerificationKey::from(&k)
                .as_bytes()
                .to_vec();
            Input {
                pk,
                ctx: vec![],
                msg,
                sig,
            }
        }
    }
}

fn same(a: &Input, b: &Input) -> bool {
    a.pk == b.pk && a.ctx == b.ctx && a.msg == b.msg && a.sig == b.sig
}

/// Byte offsets of the halves within `sig`.
fn halves(kind: Kind) -> (Option<usize>, Option<usize>) {
    match kind {
        Kind::Composite => (Some(0), Some(MLDSA_SIG_LEN)),
        Kind::MlDsa => (Some(0), None),
        Kind::Ed25519 => (None, Some(0)),
    }
}

const HINT: usize = 32 + 2304;
const OMEGA: usize = 80;
const OPS: usize = 13;

fn set_z(sig: &mut [u8], ml: usize, coeff: usize, v: u32) {
    let bit = (ml + 32) * 8 + coeff * 18;
    for k in 0..18 {
        let (byte, b) = ((bit + k) / 8, (bit + k) % 8);
        sig[byte] = (sig[byte] & !(1 << b)) | ((((v >> k) & 1) as u8) << b);
    }
}

/// Applies mutation `op`. Returns false if the op does not apply to this kind.
fn mutate(kind: Kind, op: usize, i: &mut Input, other: &Input, rng: &mut Rng) -> bool {
    let (ml, ed) = halves(kind);
    let n = i.sig.len();
    match op {
        0 => (0..1 + rng.below(3)).for_each(|_| i.sig[rng.below(n)] ^= 1 << rng.below(8)),
        1 => i.sig[rng.below(n)] = rng.next() as u8,
        2 if rng.below(2) == 0 => i.sig.truncate(n - 1 - rng.below(3)),
        2 => {
            let len = 1 + rng.below(3);
            i.sig.extend(rng.bytes(len));
        }
        3 => {
            let Some(e) = ed else { return false };
            let s: [u8; 32] = i.sig[e + 32..e + 64].try_into().unwrap();
            i.sig[e + 32..e + 64].copy_from_slice(&add_le(&s, &L));
        }
        4 => {
            let Some(e) = ed else { return false };
            let r = [
                identity_y_plus_p(),
                identity_sign_bit(),
                rng.bytes(32).try_into().unwrap(),
            ];
            i.sig[e..e + 32].copy_from_slice(&r[rng.below(3)]);
        }
        5 => {
            let Some(m) = ml else { return false };
            let p = m + HINT + rng.below(OMEGA - 1);
            i.sig.swap(p, p + 1);
        }
        6 => {
            let Some(m) = ml else { return false };
            i.sig[m + HINT + OMEGA + rng.below(4)] = rng.below(256) as u8;
        }
        7 => {
            let Some(m) = ml else { return false };
            let used = i.sig[m + HINT + OMEGA + 3] as usize;
            if used >= OMEGA {
                return false;
            }
            i.sig[m + HINT + used + rng.below(OMEGA - used)] = 1 + rng.below(255) as u8;
        }
        8 => {
            let Some(m) = ml else { return false };
            // γ1 − z for z = γ1−β, γ1−β−1, −(γ1−β), −(γ1−β−1).
            let v = [78u32, 79, 262_066, 262_065][rng.below(4)];
            set_z(&mut i.sig, m, rng.below(1024), v);
        }
        9 => {
            let (Some(_), Some(e)) = (ml, ed) else {
                return false;
            };
            let (lo, hi) = if rng.below(2) == 0 { (0, e) } else { (e, n) };
            i.sig[lo..hi].copy_from_slice(&other.sig[lo..hi]);
        }
        10 if i.msg.is_empty() || rng.below(2) == 0 => i.msg.push(rng.next() as u8),
        10 => {
            let p = rng.below(i.msg.len());
            i.msg[p] ^= 1 << rng.below(8);
        }
        11 => {
            if kind != Kind::Composite || i.ctx.is_empty() {
                return false;
            }
            let p = rng.below(i.ctx.len());
            i.ctx[p] ^= 1 << rng.below(8);
        }
        12 if rng.below(2) == 0 => i.pk = other.pk.clone(),
        12 => {
            let p = rng.below(i.pk.len());
            i.pk[p] ^= 1 << rng.below(8);
        }
        _ => return false,
    }
    true
}

// ---- The runs. ----

/// Counts per mutation op; index `OPS` is the unmutated bases.
#[derive(Default)]
struct Tally {
    inputs: [AtomicU64; OPS + 1],
    accepted: [AtomicU64; OPS + 1],
}

impl Tally {
    fn total(&self) -> u64 {
        self.inputs.iter().map(|a| a.load(Ordering::Relaxed)).sum()
    }
}

fn iters() -> u64 {
    std::env::var("KESTREL_DIFF_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(400)
}

/// Runs `total` mutated inputs (plus their unmutated bases) of one kind across all cores.
fn run(kind: Kind, seed: u64) -> Tally {
    let tally = Tally::default();
    let total = iters();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()) as u64;
    const PER_BASE: u64 = 50;
    std::thread::scope(|s| {
        for t in 0..threads {
            let tally = &tally;
            s.spawn(move || {
                let mut rng = Rng(seed ^ (t + 1).wrapping_mul(0x1234_5678_9abc_def1));
                let mut done = 0;
                while done < total / threads + 1 {
                    let (b, other) = (base(kind, &mut rng), base(kind, &mut rng));
                    check(kind, &b, OPS, tally);
                    for _ in 0..PER_BASE {
                        let mut i = b.clone();
                        let op = rng.below(OPS);
                        // A mutation that left the input unchanged is not counted.
                        if mutate(kind, op, &mut i, &other, &mut rng) && !same(&i, &b) {
                            check(kind, &i, op, tally);
                            done += 1;
                        }
                    }
                }
            });
        }
    });
    for op in 0..=OPS {
        let (n, a) = (
            tally.inputs[op].load(Ordering::Relaxed),
            tally.accepted[op].load(Ordering::Relaxed),
        );
        eprintln!(
            "{} op {op:>2}: {n} inputs, {a} accepted by all",
            kind.name()
        );
    }
    eprintln!("{}: {} inputs, 0 disagreements", kind.name(), tally.total());
    // A mutated input that every verifier accepts would be a second valid encoding.
    let malleable: u64 = tally.accepted[..OPS]
        .iter()
        .map(|a| a.load(Ordering::Relaxed))
        .sum();
    assert_eq!(
        malleable,
        0,
        "{}: a mutated signature verified",
        kind.name()
    );
    tally
}

fn check(kind: Kind, i: &Input, op: usize, t: &Tally) {
    let (ours, refs) = match kind {
        Kind::Composite => {
            let mp = ref_m_prime(&i.ctx, &i.msg);
            let (ml, ed) = (i.sig.get(..MLDSA_SIG_LEN), i.sig.get(MLDSA_SIG_LEN..));
            let (pk_ml, pk_ed) = (i.pk.get(..MLDSA_PK_LEN), i.pk.get(MLDSA_PK_LEN..));
            let ml_ok = match (pk_ml, ml) {
                (Some(p), Some(s)) => libcrux_mldsa(p, LABEL, &mp, s),
                _ => false,
            };
            let len_ok = i.sig.len() == SIGNATURE_LEN && i.pk.len() == PUBLIC_KEY_LEN;
            let (pe, se) = (pk_ed.unwrap_or(&[]), ed.unwrap_or(&[]));
            let a = len_ok && ml_ok && libcrux_ed(pe, &mp, se);
            let b = len_ok && ml_ok && awslc_ed(pe, &mp, se);
            (kestrel_composite(i), vec![a, b])
        }
        Kind::MlDsa => (
            kestrel_mldsa(i),
            vec![
                libcrux_mldsa(&i.pk, b"", &i.msg, &i.sig),
                awslc_mldsa(&i.pk, &i.msg, &i.sig),
            ],
        ),
        Kind::Ed25519 => (
            kestrel_ed(i),
            vec![
                libcrux_ed(&i.pk, &i.msg, &i.sig),
                awslc_ed(&i.pk, &i.msg, &i.sig),
            ],
        ),
    };
    t.inputs[op].fetch_add(1, Ordering::Relaxed);
    if ours && refs.iter().all(|&r| r) {
        t.accepted[op].fetch_add(1, Ordering::Relaxed);
    }
    assert!(
        refs.iter().all(|&r| r == ours),
        "disagreement (op {op}): kestrel {ours}, references {refs:?}\npk {}\nctx {}\nmsg {}\nsig {}",
        hex(&i.pk),
        hex(&i.ctx),
        hex(&i.msg),
        hex(&i.sig)
    );
}

#[test]
fn d1_composite() {
    let t = run(Kind::Composite, 0xD1);
    assert!(t.total() >= iters());
}

#[test]
fn d2_mldsa() {
    let t = run(Kind::MlDsa, 0xD2);
    assert!(t.total() >= iters());
}

#[test]
fn d3_ed25519() {
    let t = run(Kind::Ed25519, 0xD3);
    assert!(t.total() >= iters());
}
