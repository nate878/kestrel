//! Certificate verification, assembly and decoding (V1, V5–V7, W4).

use bytes::Bytes;
use commonware_codec::{Decode, Encode, Error as CodecError};
use commonware_cryptography::certificate::{AssemblyError, Scheme as _, Verifier as _};
use commonware_parallel::Sequential;
use commonware_utils::iter::NonEmpty;

use super::*;
use crate::certificate::max_certificate_size;

type D = Sha256Digest;

fn subject(p: &Proposal<D>) -> Subject<'_, D> {
    Subject::Finalize { proposal: p }
}

fn accepts(v: &CommitteeVerifier, p: &Proposal<D>, c: &Certificate) -> bool {
    v.verify_certificate(&mut rng(), subject(p), c, &Sequential)
}

#[test]
fn certificate_accepts_exact_quorum_weight() {
    // W1 committee: W = 7, Q = 5. Members 0, 1, 3 weigh 2 + 2 + 1 = 5 = Q.
    let w = [2, 2, 2, 1];
    let p = proposal(1, 1, 0);
    assert!(accepts(
        &verifier(&w),
        &p,
        &certificate(4, &[0, 1, 3], &subject(&p))
    ));
}

#[test]
fn certificate_rejects_weight_q_minus_1() {
    // Members 0, 1 weigh 4 = Q − 1, every signature valid.
    let w = [2, 2, 2, 1];
    let p = proposal(1, 1, 0);
    assert!(!accepts(
        &verifier(&w),
        &p,
        &certificate(4, &[0, 1], &subject(&p))
    ));
}

#[test]
fn certificate_rejects_count_quorum_below_weight() {
    // Breaks W1's cap. 2f + 1 = 3 light seats weigh 3 < Q = 6.
    let w = [5, 1, 1, 1];
    let p = proposal(1, 1, 0);
    assert!(!accepts(
        &verifier(&w),
        &p,
        &certificate(4, &[1, 2, 3], &subject(&p))
    ));
}

#[test]
fn certificate_accepts_weight_quorum_below_count() {
    // Breaks W1's cap. 2f = 2 heavy seats weigh 6 = Q.
    let w = [3, 3, 1, 1];
    let p = proposal(1, 1, 0);
    assert!(accepts(
        &verifier(&w),
        &p,
        &certificate(4, &[0, 1], &subject(&p))
    ));
}

#[test]
fn wallet_verifier_accepts_e3_committee_breaking_w1() {
    let p = proposal(1, 1, 0);
    let s = subject(&p);
    // Uncapped: W = 8, Q = 6.
    let v = verifier(&[5, 1, 1, 1]);
    assert!(accepts(&v, &p, &certificate(4, &[0, 1], &s)));
    assert!(!accepts(&v, &p, &certificate(4, &[1, 2, 3], &s)));
    // n = 5 is not 3f + 1: W = 5, Q = 4.
    let v = verifier(&[1, 1, 1, 1, 1]);
    assert!(accepts(&v, &p, &certificate(5, &[0, 1, 2, 4], &s)));
    assert!(!accepts(&v, &p, &certificate(5, &[0, 2, 4], &s)));
    // One member: W = Q = 1.
    let v = verifier(&[9]);
    assert!(accepts(&v, &p, &certificate(1, &[0], &s)));
}

#[test]
fn certificate_rejects_bitmap_length_mismatch() {
    let w = [1, 1, 1, 1];
    let p = proposal(1, 1, 0);
    let good = certificate(4, &[0, 1, 2], &subject(&p));
    for n in [3, 5] {
        let mut c = good.clone();
        c.signers = Signers::new(n, (0..3).map(Participant::new)).unwrap();
        assert!(!accepts(&verifier(&w), &p, &c), "bit_count {n}");
    }
    assert!(accepts(&verifier(&w), &p, &good));
}

#[test]
fn certificate_rejects_count_mismatch() {
    let w = [1, 1, 1, 1];
    let p = proposal(1, 1, 0);
    let mut c = certificate(4, &[0, 1, 2, 3], &subject(&p));
    c.signatures.pop();
    assert!(!accepts(&verifier(&w), &p, &c));
    let mut c = certificate(4, &[0, 1, 2], &subject(&p));
    c.signatures.push(c.signatures[0].clone());
    assert!(!accepts(&verifier(&w), &p, &c));
    // The decoder refuses both too, and a certificate with no signers.
    assert!(Certificate::decode_cfg(c.encode(), &4).is_err());
    let empty = Certificate {
        signers: Signers::new(4, []).unwrap(),
        signatures: Vec::new(),
    };
    assert!(Certificate::decode_cfg(empty.encode(), &4).is_err());
    assert!(!accepts(&verifier(&w), &p, &empty));
}

#[test]
fn certificate_rejects_trailing_bits() {
    let p = proposal(1, 1, 0);
    let c = certificate(4, &[0, 1, 2], &subject(&p));
    let mut bytes = c.encode().to_vec();
    assert_eq!(Certificate::decode_cfg(bytes.clone(), &4).unwrap(), c);
    // Byte 8 is the bitmap; bits 4 .. 7 are past n = 4.
    bytes[8] |= 1 << 5;
    assert!(Certificate::decode_cfg(bytes.clone(), &4).is_err());
}

#[test]
fn certificate_rejects_one_bad_signature() {
    let w = [1, 1, 1, 1];
    let p = proposal(1, 1, 0);
    let good = certificate(4, &[0, 1, 2, 3], &subject(&p));
    for (i, byte) in [(0, 0), (3, 2483), (1, 2419)] {
        let mut c = good.clone();
        c.signatures[i].0[byte] ^= 1;
        assert!(!accepts(&verifier(&w), &p, &c), "signature {i} byte {byte}");
    }
    // Two members' signatures swapped: each is valid, but not for its index.
    let mut c = good.clone();
    c.signatures.swap(0, 1);
    assert!(!accepts(&verifier(&w), &p, &c));
}

#[test]
fn certificate_rejects_other_subject() {
    let w = [1, 1, 1, 1];
    let p = proposal(1, 1, 0);
    let c = certificate(4, &[0, 1, 2], &subject(&p));
    let v = verifier(&w);
    assert!(!accepts(&v, &proposal(1, 1, 1), &c));
    assert!(!accepts(&v, &proposal(1, 2, 0), &c));
    assert!(!v.verify_certificate(
        &mut rng(),
        Subject::Notarize { proposal: &p },
        &c,
        &Sequential
    ));
    // Another chain's verifier for the same committee.
    let other = CommitteeVerifier::new(&OTHER_CHAIN, &committee(&w));
    assert!(!other.verify_certificate(&mut rng(), subject(&p), &c, &Sequential));
}

fn attestations(
    weights: &[u64],
    p: &Proposal<D>,
    who: &[usize],
) -> NonEmpty<std::vec::IntoIter<Attestation<Scheme>>> {
    let all: Vec<_> = who
        .iter()
        .map(|&i| scheme(weights, i).sign(subject(p)).unwrap())
        .collect();
    NonEmpty::try_new(all.into_iter()).unwrap()
}

#[test]
fn assemble_requires_weight() {
    let w = [2, 2, 2, 1];
    let s = scheme(&w, 0);
    let p = proposal(1, 1, 0);
    assert_eq!(
        s.assemble(attestations(&w, &p, &[0, 1]), &Sequential)
            .unwrap_err(),
        AssemblyError::InsufficientAttestations(3, 2)
    );
    // Out of order in, ascending out.
    let c = s
        .assemble(attestations(&w, &p, &[3, 1, 0]), &Sequential)
        .unwrap();
    assert_eq!(c, certificate(4, &[0, 1, 3], &subject(&p)));
}

#[test]
fn assemble_rejects_duplicate_and_unknown() {
    let w = [1, 1, 1, 1];
    let s = scheme(&w, 0);
    let p = proposal(1, 1, 0);
    assert_eq!(
        s.assemble(attestations(&w, &p, &[0, 1, 1, 2]), &Sequential)
            .unwrap_err(),
        AssemblyError::DuplicateSigner(Participant::new(1))
    );
    let mut list: Vec<_> = attestations(&w, &p, &[0, 1, 2]).into_iter().collect();
    list[1].signer = Participant::new(4);
    assert_eq!(
        s.assemble(NonEmpty::try_new(list.into_iter()).unwrap(), &Sequential)
            .unwrap_err(),
        AssemblyError::UnknownSigner(Participant::new(4))
    );
}

/// Random W1 committees of 4 or 7 from the pool with weights 1 ..= 20.
fn random_admitted(mix: &mut Mix) -> Vec<u64> {
    loop {
        let n = if mix.next().is_multiple_of(2) { 4 } else { 7 };
        let w: Vec<u64> = (0..n).map(|_| mix.range(1, 20)).collect();
        if AdmittedCommittee::admit(members(&w)).is_ok() {
            return w;
        }
    }
}

#[test]
fn assembled_quorum_verifies() {
    let mut mix = Mix(0xa55e);
    for case in 0..12 {
        let w = random_admitted(&mut mix);
        let p = proposal(case, 1, case as u8);
        let s = scheme(&w, 0);
        let all: Vec<_> = (0..w.len())
            .map(|i| attestation(i, sign_as(i, &CHAIN, &subject(&p))))
            .collect();
        let q = committee(&w).quorum();
        for _ in 0..8 {
            let mut pick: Vec<_> = all
                .iter()
                .filter(|_| !mix.next().is_multiple_of(3))
                .cloned()
                .collect();
            let weight: u128 = pick
                .iter()
                .map(|a| u128::from(w[a.signer.get() as usize]))
                .sum();
            pick.reverse();
            let Some(list) = NonEmpty::try_new(pick.into_iter()) else {
                continue;
            };
            match s.assemble(list, &Sequential) {
                Ok(c) => {
                    assert!(weight >= q);
                    assert!(s.verify_certificate(&mut rng(), subject(&p), &c, &Sequential));
                }
                Err(e) => {
                    assert!(
                        matches!(e, AssemblyError::InsufficientAttestations(..)),
                        "{e:?}"
                    );
                    assert!(weight < q);
                }
            }
        }
        // optimistic_assemble is verify-then-assemble: a bad pending vote is reported.
        let mut pending = all.clone();
        pending[1] = attestation(1, sign_as(2, &CHAIN, &subject(&p)));
        let err = s
            .optimistic_assemble(&mut rng(), subject(&p), pending, [], &Sequential)
            .unwrap_err();
        assert_eq!(err.invalid, vec![Participant::new(1)]);
    }
}

#[test]
fn scheme_and_verifier_agree() {
    let mut mix = Mix(0xa9ee);
    for case in 0..6 {
        let w = random_admitted(&mut mix);
        let n = w.len();
        let p = proposal(case, 2, 0x55);
        let s = scheme(&w, n - 1);
        let v = verifier(&w);
        let sigs: Vec<_> = (0..n).map(|i| sign_as(i, &CHAIN, &subject(&p))).collect();
        for _ in 0..8 {
            let who: Vec<usize> = (0..n).filter(|_| mix.next().is_multiple_of(2)).collect();
            let mut c = Certificate {
                signers: Signers::new(n as u32, who.iter().map(|&i| Participant::new(i as u32)))
                    .unwrap(),
                signatures: who.iter().map(|&i| sigs[i].clone()).collect(),
            };
            match mix.next() % 4 {
                0 if !c.signatures.is_empty() => c.signatures[0].0[100] ^= 1,
                1 => c.signatures.truncate(c.signatures.len().saturating_sub(1)),
                _ => {}
            }
            for x in [subject(&p), Subject::Notarize { proposal: &p }] {
                assert_eq!(
                    s.verify_certificate(&mut rng(), x, &c, &Sequential),
                    v.verify_certificate(&mut rng(), x, &c, &Sequential)
                );
            }
        }
    }
}

#[test]
fn certificate_decode_bounds() {
    let p = proposal(1, 1, 0);
    let full = certificate(4, &[0, 1, 2, 3], &subject(&p));
    let bytes = full.encode();
    assert_eq!(bytes.len(), max_certificate_size(4) - 4);
    assert!(Certificate::decode_cfg(bytes.clone(), &4).is_ok());
    // bit_count > n is refused before reading further.
    assert!(matches!(
        Certificate::decode_cfg(bytes.clone(), &3),
        Err(CodecError::InvalidLength(4))
    ));
    // k > n is refused before allocating: k = 5 claims 5 signatures for n = 4.
    let mut k_big = bytes[..9].to_vec();
    k_big.push(5);
    k_big.extend_from_slice(&[0; 5 * 2484]);
    assert!(Certificate::decode_cfg(k_big.clone(), &4).is_err());
    // A huge k with no data behind it.
    let mut k_huge = bytes[..9].to_vec();
    k_huge.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0x0f]);
    assert!(Certificate::decode_cfg(k_huge.clone(), &4).is_err());
    // Truncated or trailing input.
    assert!(Certificate::decode_cfg(bytes[..bytes.len() - 1].to_vec(), &4).is_err());
    let mut longer = bytes.to_vec();
    longer.push(0);
    assert!(Certificate::decode_cfg(longer.clone(), &4).is_err());
    // The spec's size table: actual sizes (k is a one-byte varint here), and the bound, which
    // allows the five-byte varint.
    let size = |n: u32, k: u32| {
        Certificate {
            signers: Signers::new(n, (0..k).map(Participant::new)).unwrap(),
            signatures: vec![VoteSignature([0; 2484]); k as usize],
        }
        .encode()
        .len()
    };
    for (n, quorum, quorum_size, largest) in [
        (7, 5, 12_430, 17_398),
        (13, 9, 22_367, 32_303),
        (20, 14, 34_788, 49_692),
    ] {
        assert_eq!(size(n, quorum), quorum_size);
        assert_eq!(size(n, n), largest);
        assert_eq!(max_certificate_size(n), largest + 4);
        assert_eq!(
            <Scheme as commonware_cryptography::certificate::Verifier>::max_certificate_size(n),
            largest + 4
        );
    }
}

/// Decodes `input` (already in a `Bytes`, so the input itself costs nothing) and returns the
/// result with the bytes allocated while decoding.
fn decode_allocating(input: &Bytes, n: usize) -> (Result<Certificate, CodecError>, usize) {
    allocated_during(|| Certificate::decode_cfg(input.clone(), &n))
}

/// bit_count (u64 BE) ‖ bitmap ‖ k (one-byte varint) ‖ `sigs` signatures' worth of bytes.
fn raw(bit_count: u64, bitmap: &[u8], k: u8, sigs: usize) -> Bytes {
    let mut v = bit_count.to_be_bytes().to_vec();
    v.extend_from_slice(bitmap);
    v.push(k);
    v.extend(std::iter::repeat_n(0u8, sigs * 2484));
    Bytes::from(v)
}

#[test]
fn certificate_counts_checked_before_allocating() {
    // Control: a consistent certificate decodes and allocates its signatures.
    let ok = raw(4, &[0b0111], 3, 3);
    let (res, bytes) = decode_allocating(&ok, 4);
    assert!(res.is_ok());
    assert!(bytes >= 3 * 2484);
    for (name, input) in [
        // bit_count > n.
        ("bit_count above n", raw(5, &[0b0111], 3, 3)),
        // k > n.
        ("k above n", raw(4, &[0b1111], 5, 5)),
        // k within n but not the bitmap's popcount, with every signature's bytes present.
        ("k above popcount", raw(4, &[0b0001], 4, 4)),
        ("k below popcount", raw(4, &[0b1111], 1, 4)),
        // k matches, but the input holds fewer signatures than k.
        ("truncated signatures", raw(4, &[0b0111], 3, 1)),
        // Trailing bits past n.
        ("trailing bits", raw(4, &[0b1_0111], 4, 4)),
        // No signers.
        ("k = 0", raw(4, &[0], 0, 0)),
    ] {
        let (res, bytes) = decode_allocating(&input, 4);
        assert!(res.is_err(), "{name}");
        assert!(
            bytes < 2484,
            "{name}: allocated {bytes} bytes before refusing"
        );
    }
}

#[test]
fn sub_quorum_weight_checks_no_signature() {
    // W = 7, Q = 5, every signature valid.
    let w = [2, 2, 2, 1];
    let p = proposal(1, 1, 0);
    let v = verifier(&w);
    let checks = |c: &Certificate| crate::scheme::signature_checks_during(|| accepts(&v, &p, c));
    assert_eq!(checks(&certificate(4, &[0, 1, 3], &subject(&p))), (true, 3));
    // Below Q: refused with no signature checked.
    assert_eq!(checks(&certificate(4, &[0, 1], &subject(&p))), (false, 0));
    // Bitmap length and count mismatches, too.
    let mut c = certificate(4, &[0, 1, 2], &subject(&p));
    c.signers = Signers::new(5, (0..3).map(Participant::new)).unwrap();
    assert_eq!(checks(&c), (false, 0));
    let mut c = certificate(4, &[0, 1, 2], &subject(&p));
    c.signatures.pop();
    assert_eq!(checks(&c), (false, 0));
}
