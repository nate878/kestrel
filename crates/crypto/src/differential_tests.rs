//! Spike S2 differential tests (spec D1–D6). Kestrel's production decode-and-verify paths are
//! compared with libcrux and aws-lc-rs on honest signatures (composite: hedged and deterministic)
//! and their mutations. The input count per test comes from `KESTREL_DIFF_ITERS` (default 400
//! when absent); the pass-bar run uses a release build. No difference is allowed: any
//! disagreement, and any rejected honest signature, fails.

use std::sync::atomic::{AtomicU64, Ordering};

use ed25519_dalek::Signer;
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

/// Hedged ML-DSA bases draw their randomness from the same stream, so every input stays
/// reproducible from its seed.
impl getrandom::rand_core::TryRng for Rng {
    type Error = core::convert::Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Ok(self.next() as u32)
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(self.next())
    }
    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        dst.iter_mut().for_each(|b| *b = self.next() as u8);
        Ok(())
    }
}

impl getrandom::rand_core::TryCryptoRng for Rng {}

/// D1: half the composite bases are hedged, half deterministic.
fn composite_base(sk: [u8; 64], msg: Vec<u8>, rng: &mut Rng, hedged: bool) -> Input {
    let len = rng.below(80);
    let ctx = rng.bytes(len);
    let k = CompositeSigningKey::from_bytes(&sk, CompositePurpose::ValidatorConsensus).unwrap();
    let mp = m_prime(LABEL, &ctx, &msg);
    let ml = match hedged {
        true => k.mldsa_sign(&mp, Some(&mut *rng)),
        false => k.mldsa_sign(&mp, None::<&mut Rng>),
    };
    let mut sig = ml.unwrap().to_vec();
    let ed = ed25519_dalek::SigningKey::from_bytes(k.ed_seed());
    sig.extend_from_slice(&ed.sign(&mp).to_bytes());
    Input {
        pk: k.public_key().as_bytes().to_vec(),
        ctx,
        msg,
        sig,
    }
}

fn base(kind: Kind, rng: &mut Rng) -> Input {
    let sk: [u8; 64] = rng.bytes(64).try_into().unwrap();
    let len = rng.below(200);
    let msg = rng.bytes(len);
    match kind {
        Kind::Composite => {
            let hedged = rng.below(2) == 1;
            composite_base(sk, msg, rng, hedged)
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
            let k = ed25519_dalek::SigningKey::from_bytes(&sk[..32].try_into().unwrap());
            let sig = k.sign(&msg).to_bytes().to_vec();
            let pk = k.verifying_key().as_bytes().to_vec();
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

/// D5: 400 when `KESTREL_DIFF_ITERS` is absent; any value that is not a positive integer fails.
fn iters() -> u64 {
    let v = match std::env::var("KESTREL_DIFF_ITERS") {
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => Some(String::new()),
        Ok(v) => Some(v),
    };
    parse_iters(v.as_deref()).unwrap()
}

fn parse_iters(v: Option<&str>) -> Result<u64, String> {
    match v {
        None => Ok(400),
        Some(s) => match s.parse::<u64>() {
            Ok(n) if n > 0 => Ok(n),
            _ => Err(format!(
                "KESTREL_DIFF_ITERS must be a positive integer, got {s:?}"
            )),
        },
    }
}

/// Runs `total` mutated inputs (plus their unmutated bases) of one kind across all cores.
fn run(kind: Kind, seed: u64) -> Tally {
    let tally = Tally::default();
    let total = iters();
    eprintln!("{}: references {}", kind.name(), reference_versions());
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
    let (ours, refs) = verdicts(kind, i);
    t.inputs[op].fetch_add(1, Ordering::Relaxed);
    let verdict = judge(op == OPS, ours, &refs);
    assert!(
        verdict.is_ok(),
        "{} op {op}: {}\npk {}\nctx {}\nmsg {}\nsig {}",
        kind.name(),
        verdict.unwrap_err(),
        hex(&i.pk),
        hex(&i.ctx),
        hex(&i.msg),
        hex(&i.sig)
    );
    if ours && refs.iter().all(|&r| r) {
        t.accepted[op].fetch_add(1, Ordering::Relaxed);
    }
}

/// D5: every verdict must equal every reference's verdict, and an unmutated honest signature must
/// be accepted by all of them (the positive control).
fn judge(honest: bool, ours: bool, refs: &[bool]) -> Result<(), String> {
    if refs.iter().any(|&r| r != ours) {
        return Err(format!("disagreement: kestrel {ours}, references {refs:?}"));
    }
    if honest && !ours {
        return Err(format!(
            "honest signature rejected: kestrel {ours}, references {refs:?}"
        ));
    }
    Ok(())
}

fn verdicts(kind: Kind, i: &Input) -> (bool, Vec<bool>) {
    match kind {
        Kind::Composite => {
            let mp = ref_m_prime(&i.ctx, &i.msg);
            let (ml, ed) = (i.sig.get(..MLDSA_SIG_LEN), i.sig.get(MLDSA_SIG_LEN..));
            let (pk_ml, pk_ed) = (i.pk.get(..MLDSA_PK_LEN), i.pk.get(MLDSA_PK_LEN..));
            // aws-lc-rs's ML-DSA takes no context, so the ML-DSA half uses each libcrux backend.
            let ml = match (pk_ml, ml) {
                (Some(p), Some(s)) => libcrux_mldsa_all(p, LABEL, &mp, s),
                _ => vec![false],
            };
            let len_ok = i.sig.len() == SIGNATURE_LEN && i.pk.len() == PUBLIC_KEY_LEN;
            let (pe, se) = (pk_ed.unwrap_or(&[]), ed.unwrap_or(&[]));
            let eds = [libcrux_ed(pe, &mp, se), awslc_ed(pe, &mp, se)];
            let refs = ml
                .iter()
                .flat_map(|&m| eds.iter().map(move |&e| len_ok && m && e))
                .collect();
            (kestrel_composite(i), refs)
        }
        Kind::MlDsa => {
            let mut refs = libcrux_mldsa_all(&i.pk, &i.ctx, &i.msg, &i.sig);
            refs.push(awslc_mldsa(&i.pk, &i.msg, &i.sig));
            (kestrel_mldsa(i), refs)
        }
        Kind::Ed25519 => (
            kestrel_ed(i),
            vec![
                libcrux_ed(&i.pk, &i.msg, &i.sig),
                awslc_ed(&i.pk, &i.msg, &i.sig),
            ],
        ),
    }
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

/// The harness itself (D5): honest bases pass every verifier, and a rejected honest signature or
/// any disagreement fails the check, even when every verifier rejects.
#[test]
fn differential_positive_controls() {
    let mut rng = Rng(0xC0);
    for kind in [Kind::Composite, Kind::MlDsa, Kind::Ed25519] {
        for _ in 0..3 {
            let (ours, refs) = verdicts(kind, &base(kind, &mut rng));
            assert!(ours && refs.iter().all(|&r| r), "{}: {refs:?}", kind.name());
            judge(true, ours, &refs).unwrap();
        }
    }
    for hedged in [true, false] {
        let sk: [u8; 64] = rng.bytes(64).try_into().unwrap();
        let (ours, refs) = verdicts(
            Kind::Composite,
            &composite_base(sk, b"m".to_vec(), &mut rng, hedged),
        );
        assert!(ours && refs.iter().all(|&r| r), "hedged {hedged}: {refs:?}");
    }
    // Negative controls: a unanimous rejection of an honest signature, and single dissents.
    assert!(judge(true, false, &[false, false]).is_err());
    assert!(judge(true, true, &[true, false]).is_err());
    assert!(judge(false, false, &[false, true]).is_err());
    assert!(judge(false, true, &[true, true]).is_ok());
    assert!(judge(false, false, &[false, false]).is_ok());
}

#[test]
fn iters_rejects_malformed_values() {
    assert_eq!(parse_iters(None), Ok(400));
    assert_eq!(parse_iters(Some("2000000")), Ok(2_000_000));
    for bad in ["", "0", "-1", "1e6", "400 ", "lots", "18446744073709551616"] {
        assert!(parse_iters(Some(bad)).is_err(), "{bad:?}");
    }
}
