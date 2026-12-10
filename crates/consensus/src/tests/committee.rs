//! W1 admission, W2 quorum and W3 seat/weight agreement.

use super::*;
use crate::committee::{CommitteeError, check_shape, quorum};

fn admit(weights: &[u64]) -> Result<AdmittedCommittee, CommitteeError> {
    AdmittedCommittee::admit(members(weights))
}

#[test]
fn committee_rejects_n_not_3f1() {
    for n in [5, 6, 8, 9, 11, 12] {
        assert_eq!(
            admit(&vec![1; n]).unwrap_err(),
            CommitteeError::NotThreeFPlusOne { n }
        );
    }
    for n in [1, 2, 3] {
        assert_eq!(
            admit(&vec![1; n]).unwrap_err(),
            CommitteeError::AdmissionSize { n }
        );
    }
    assert_eq!(
        check_shape(&[1; 130], 130).unwrap_err(),
        CommitteeError::AdmissionSize { n: 130 }
    );
    assert_eq!(
        check_shape(&[1; 128], 128).unwrap_err(),
        CommitteeError::AdmissionSize { n: 128 }
    );
    check_shape(&[1; 127], 127).unwrap();
    for n in [4, 7, 10, 13] {
        admit(&vec![1; n]).unwrap();
    }
}

#[test]
fn committee_rejects_cap_violation() {
    // n = 4, f = 1. 3 × top-f = W: 3 × 3 = 9 = W.
    let err = admit(&[3, 2, 2, 2]).unwrap_err();
    assert_eq!(err, CommitteeError::Cap { top_f: 3, total: 9 });
    // 3 × top-f = W + 1: 3 × 3 = 9 = 8 + 1.
    assert_eq!(
        admit(&[2, 1, 2, 3]).unwrap_err(),
        CommitteeError::Cap { top_f: 3, total: 8 }
    );
    // 3 × top-f = W − 1 is admitted: 3 × 3 = 9 < 10.
    admit(&[3, 3, 2, 2]).unwrap();
    // n = 7, f = 2: top-f is the two heaviest wherever they sit.
    assert_eq!(
        admit(&[1, 5, 1, 1, 5, 1, 1]).unwrap_err().kind(),
        "voting-power cap"
    );
    admit(&[5, 6, 5, 5, 6, 5, 5]).unwrap();
}

#[test]
fn committee_rejects_zero_weight() {
    assert_eq!(
        admit(&[1, 1, 0, 1]).unwrap_err(),
        CommitteeError::ZeroWeight { index: 2 }
    );
    assert_eq!(
        Committee::new(members(&[0])).unwrap_err(),
        CommitteeError::ZeroWeight { index: 0 }
    );
}

#[test]
fn committee_rejects_duplicate_key() {
    let mut m = members(&[1, 1, 1, 1]);
    m[2].key = m[1].key.clone();
    assert_eq!(
        AdmittedCommittee::admit(m).unwrap_err(),
        CommitteeError::DuplicateKey { index: 2 }
    );
    let mut m = members(&[1, 1, 1, 1]);
    m.swap(0, 3);
    assert_eq!(
        Committee::new(m).unwrap_err(),
        CommitteeError::NotAscending { index: 1 }
    );
    // E3's size bounds come before the key checks.
    assert_eq!(
        Committee::new(Vec::new()).unwrap_err(),
        CommitteeError::RecordSize { n: 0 }
    );
    let m = vec![members(&[1])[0].clone(); 129];
    assert_eq!(
        Committee::new(m).unwrap_err(),
        CommitteeError::RecordSize { n: 129 }
    );
}

#[test]
fn committee_rejects_weight_overflow() {
    assert_eq!(
        admit(&[u64::MAX, 1, 1, 1]).unwrap_err(),
        CommitteeError::WeightOverflow
    );
    assert_eq!(
        Committee::new(members(&[u64::MAX / 2 + 1, u64::MAX / 2 + 1])).unwrap_err(),
        CommitteeError::WeightOverflow
    );
    // W = u64::MAX exactly fits.
    assert_eq!(committee(&[u64::MAX - 2, 1, 1]).total(), u64::MAX);
}

/// n = 4 (f = 1) with a total of `total`: the heaviest member weighs `top`, the other three
/// share the rest and each weighs at most `top`.
fn near_max(total: u64, top: u64) -> Vec<u64> {
    let rest = total - top;
    let (a, b) = (rest / 3, rest % 3);
    vec![top, a + b, a, a]
}

#[test]
fn committee_cap_near_u64_max() {
    for total in [u64::MAX, u64::MAX - 1] {
        let third = u128::from(total) / 3;
        for top in [third - 1, third, third + 1, third + 2] {
            let top = u64::try_from(top).unwrap();
            let weights = near_max(total, top);
            assert!(weights.iter().all(|&w| w <= top));
            // Exact arithmetic: 3 × top < W.
            let expect = 3 * u128::from(top) < u128::from(total);
            assert_eq!(admit(&weights).is_ok(), expect, "W {total}, top {top}");
            // A u64 product would wrap for these tops and wrongly pass.
            if !expect && top.checked_mul(3).is_none() {
                assert!(top.wrapping_mul(3) < total);
            }
        }
    }
}

#[test]
fn scheme_requires_admitted_committee() {
    // Passes E3, breaks W1's cap: a verifier is built, admission (and so a Scheme) is refused.
    let uncapped = members(&[5, 1, 1, 1]);
    let record = Committee::new(uncapped.clone()).unwrap();
    let _verifier = CommitteeVerifier::new(&CHAIN, &record);
    assert_eq!(
        AdmittedCommittee::admit(uncapped).unwrap_err().kind(),
        "voting-power cap"
    );
    // `Scheme::new` takes only an `AdmittedCommittee`, and only a ValidatorConsensus key.
    let admitted = AdmittedCommittee::admit(members(&[1, 1, 1, 1])).unwrap();
    let spending =
        CompositeSigningKey::from_bytes(&pool()[0].seed, CompositePurpose::AccountSpending)
            .unwrap();
    assert!(Scheme::new(&CHAIN, &admitted, spending).is_err());
    assert!(Scheme::new(&CHAIN, &admitted, signing_key(0)).is_ok());
}

#[test]
fn quorum_formula() {
    for w in 1..=10_000u64 {
        let (q, w128) = (quorum(w), u128::from(w));
        // Q is the least integer above 2W/3: 3Q > 2W and 3(Q − 1) ≤ 2W.
        assert!(3 * q > 2 * w128 && 3 * (q - 1) <= 2 * w128, "W {w}");
        // W − Q < W/3.
        assert!(3 * (w128 - q) < w128, "W {w}");
    }
    let w = u128::from(u64::MAX);
    assert_eq!(quorum(u64::MAX), 2 * w / 3 + 1);
    assert_eq!(quorum(u64::MAX), 12_297_829_382_473_034_411);
}

/// W3 by extremes: the 2f heaviest stay below Q, the 2f + 1 lightest reach Q, and the f + 1
/// lightest weigh at least W/3. Positive weights make these exact for every member set.
fn assert_seats_agree(weights: &[u64]) {
    let n = weights.len();
    let f = (n - 1) / 3;
    let w: u128 = weights.iter().map(|&x| u128::from(x)).sum();
    let q = quorum(u64::try_from(w).unwrap());
    let mut sorted: Vec<u128> = weights.iter().map(|&x| u128::from(x)).collect();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    let heavy_2f: u128 = sorted[..2 * f].iter().sum();
    let light_2f1: u128 = sorted[n - (2 * f + 1)..].iter().sum();
    let light_f1: u128 = sorted[n - (f + 1)..].iter().sum();
    assert!(heavy_2f < q, "{weights:?}: 2f seats reach Q");
    assert!(light_2f1 >= q, "{weights:?}: 2f + 1 seats miss Q");
    assert!(
        3 * light_f1 >= w,
        "{weights:?}: f + 1 seats weigh under W/3"
    );
}

/// W3 over every member subset, and for n = 4 every (quorum, Byzantine set) pair.
fn assert_subsets_agree(weights: &[u64]) {
    let n = weights.len();
    let f = (n - 1) / 3;
    let w: u64 = weights.iter().sum();
    let q = quorum(w);
    let weigh = |mask: u32| -> u128 {
        (0..n)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| u128::from(weights[i]))
            .sum()
    };
    for s in 0u32..1 << n {
        let (ws, seats) = (weigh(s), s.count_ones() as usize);
        assert_eq!(ws >= q, seats > 2 * f, "{weights:?} set {s:b}");
        if 3 * ws < u128::from(w) {
            assert!(seats <= f, "{weights:?} light set {s:b}");
        }
        if n == 4 && ws >= q {
            for b in (0u32..1 << n).filter(|&b| 3 * weigh(b) < u128::from(w)) {
                assert!(
                    (s & !b).count_ones() as usize > f,
                    "{weights:?} {s:b} {b:b}"
                );
            }
        }
    }
}

#[test]
fn seats_agree_with_weight() {
    // Exhaustive: n ∈ {4, 7}, every weight vector over 1 ..= 6.
    for n in [4u32, 7] {
        let mut admitted = 0;
        for code in 0..6u64.pow(n) {
            let weights: Vec<u64> = (0..n).map(|i| code / 6u64.pow(i) % 6 + 1).collect();
            if check_shape(&weights, weights.iter().sum()).is_ok() {
                assert_seats_agree(&weights);
                assert_subsets_agree(&weights);
                admitted += 1;
            }
        }
        assert!(admitted > 0);
    }
    // 100,000 random committees that pass W1. W1 allows little skew (the f heaviest weigh less
    // than half of the other 2f + 1), so the generators build W1 shapes, many within a few units
    // of the cap: near-equal weights, f heavy seats just under the cap, and k < f heavy seats.
    let mut mix = Mix(0x5ea7);
    for n in [10usize, 13, 31, 127] {
        let f = (n - 1) as u64 / 3;
        let (mut found, mut tried) = (0, 0);
        while found < 25_000 {
            tried += 1;
            assert!(tried < 100_000, "generators too far from W1 at n = {n}");
            let a = mix.range(1, 1_000_000_000);
            let weights: Vec<u64> = match tried % 3 {
                0 => (0..n).map(|_| mix.range(a, a + a / (2 * f))).collect(),
                1 => {
                    // f heavy seats at h just under the cap R / (2f), the rest in [a, a + a/(4f)].
                    let rest: Vec<u64> = (0..n as u64 - f)
                        .map(|_| mix.range(a, a + a / (4 * f)))
                        .collect();
                    let r: u64 = rest.iter().sum();
                    let h = ((r - 1) / (2 * f)).saturating_sub(mix.range(0, 2));
                    rest.into_iter()
                        .chain(std::iter::repeat_n(h, f as usize))
                        .collect()
                }
                _ => {
                    // k heavy seats at H just under (1 + 2k)a / 2k, the rest at a.
                    let k = mix.range(1, f);
                    let h = (((1 + 2 * k) * a - 1) / (2 * k)).saturating_sub(mix.range(0, 2));
                    (0..n as u64).map(|i| if i < k { h } else { a }).collect()
                }
            };
            if check_shape(&weights, weights.iter().sum()).is_ok() {
                assert_seats_agree(&weights);
                found += 1;
            }
        }
    }
}
