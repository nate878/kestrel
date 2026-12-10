//! Published vectors (W1, W2, V2, V5). Each file is regenerated only with a spec change, compared
//! with the code on every run, and also checked by reading it back as a wallet would.

use commonware_codec::{Decode, DecodeExt, Encode};
use commonware_consensus::simplex::types::{Finalization, Finalize, Notarize, Nullify, Vote};
use commonware_parallel::Sequential;
use kestrel_crypto::id::message_id;
use serde_json::{Value, json};

use super::*;
use crate::committee::quorum;

type D = Sha256Digest;

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn path(name: &str) -> String {
    format!("{}/vectors/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn load(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path(name)).unwrap()).unwrap()
}

fn store(name: &str, v: &Value) {
    std::fs::write(path(name), serde_json::to_string_pretty(v).unwrap() + "\n").unwrap();
}

fn keys(n: usize) -> Value {
    json!(pool()[..n].iter().map(|k| hex(&k.key)).collect::<Vec<_>>())
}

/// (name, member key indices into `keys`, weights).
type CommitteeCase = (&'static str, Vec<usize>, Vec<u64>);

fn committee_cases() -> Vec<CommitteeCase> {
    let seq = |n: usize| (0..n).collect::<Vec<_>>();
    let third = u64::MAX / 3;
    let near = |top: u64| {
        let rest = u64::MAX - top;
        vec![top, rest / 3 + rest % 3, rest / 3, rest / 3]
    };
    vec![
        ("equal n=4", seq(4), vec![1; 4]),
        ("skewed n=4", seq(4), vec![2, 2, 2, 1]),
        ("skewed n=7", seq(7), vec![5, 6, 5, 5, 6, 5, 5]),
        ("equal n=13", seq(13), vec![1; 13]),
        ("W = u64::MAX, 3 x top-f = W - 3", seq(4), near(third - 1)),
        ("n=1", seq(1), vec![1]),
        ("n=5", seq(5), vec![1; 5]),
        ("3 x top-f = W", seq(4), vec![3, 2, 2, 2]),
        ("3 x top-f = W + 1", seq(4), vec![2, 1, 2, 3]),
        ("W = u64::MAX, 3 x top-f = W", seq(4), near(third)),
        (
            "W = u64::MAX, 3 x top-f wraps a u64",
            seq(4),
            near(third + 1),
        ),
        ("zero weight", seq(4), vec![1, 1, 0, 1]),
        ("duplicate key", vec![0, 1, 1, 2], vec![1; 4]),
        ("keys not ascending", vec![1, 0, 2, 3], vec![1; 4]),
        ("weight overflow", seq(4), vec![u64::MAX, 1, 1, 1]),
    ]
}

fn case_members(keys: &[usize], weights: &[u64]) -> Vec<Member> {
    keys.iter()
        .zip(weights)
        .map(|(&k, &weight)| Member {
            key: pool()[k].key.clone(),
            weight,
        })
        .collect()
}

fn committee_json(admitted: bool) -> Value {
    let cases: Vec<Value> = committee_cases()
        .into_iter()
        .filter_map(|(name, k, w)| {
            let result = AdmittedCommittee::admit(case_members(&k, &w));
            (result.is_ok() == admitted).then(|| {
                json!({
                    "name": name,
                    "members": k.iter().zip(&w).map(|(k, w)| json!([k, w.to_string()])).collect::<Vec<_>>(),
                    "result": result.map(|_| "admit".to_string()).unwrap_or_else(|e| e.kind().to_string()),
                })
            })
        })
        .collect();
    json!({
        "source": "Kestrel consensus spec W1: members are [index into keys, weight]; result is \"admit\" or the failed check",
        "keys": keys(13),
        "cases": cases,
    })
}

fn quorum_json() -> Value {
    let ws = [
        1,
        2,
        3,
        4,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        99,
        100,
        101,
        1 << 32,
        1 << 53,
        u64::MAX - 1,
        u64::MAX,
    ];
    let entries: Vec<Value> = ws
        .iter()
        .map(|&w| json!({"total": w.to_string(), "quorum": quorum(w).to_string()}))
        .collect();
    json!({"source": "Kestrel consensus spec W2: Q = floor(2W/3) + 1", "entries": entries})
}

const VOTE_KINDS: [&str; 3] = ["notarize", "nullify", "finalize"];

fn vote_json(kind: &str) -> Value {
    let s = scheme(&[1, 1, 1, 1], 0);
    let p = proposal(1, 7, 0xab);
    let r = round(1, 7);
    let (subject, bytes, vote) = match kind {
        "notarize" => (
            Subject::Notarize { proposal: &p },
            p.encode(),
            Vote::Notarize(Notarize::sign(&s, p.clone()).unwrap()),
        ),
        "nullify" => (
            Subject::Nullify { round: r },
            r.encode(),
            Vote::<Scheme, D>::Nullify(Nullify::sign::<D>(&s, r).unwrap()),
        ),
        _ => (
            Subject::Finalize { proposal: &p },
            p.encode(),
            Vote::Finalize(Finalize::sign(&s, p.clone()).unwrap()),
        ),
    };
    let m = vote_message(&subject);
    let ctx = CompositeContext::new(CompositeRole::Vote, &CHAIN);
    json!({
        "source": "Kestrel consensus spec V2, crypto spec C4 and I1: deterministic vote signing",
        "chain_id": hex(&CHAIN.0),
        "secret_key": hex(&pool()[0].seed),
        "public_key": hex(&pool()[0].key),
        "signer": 0,
        "kind": kind,
        "subject": hex(&bytes),
        "message": hex(&m),
        "signature": hex(&sign_as(0, &CHAIN, &subject).0),
        "vote_id": hex(&message_id(&ctx, &m)),
        "vote": hex(&vote.encode()),
    })
}

/// (file suffix, weights, signers, accepted).
const FINALIZATIONS: [(&str, &[u64], &[usize], bool); 4] = [
    ("accept-exact-quorum", &[2, 2, 2, 1], &[0, 1, 3], true),
    ("accept-weight-below-count", &[3, 3, 1, 1], &[0, 1], true),
    ("reject-weight-q-minus-1", &[2, 2, 2, 1], &[0, 1], false),
    (
        "reject-weight-count-quorum",
        &[5, 1, 1, 1],
        &[1, 2, 3],
        false,
    ),
];

fn finalization_json(weights: &[u64], signers: &[usize], accept: bool) -> Value {
    let p = proposal(2, 30, 0xf1);
    let f = Finalization::<Scheme, D> {
        proposal: p.clone(),
        certificate: certificate(weights.len(), signers, &Subject::Finalize { proposal: &p }),
    };
    let c = committee(weights);
    json!({
        "source": "Kestrel consensus spec V5 (wallet-trust E2): accept only if the signers' weight reaches Q and every signature verifies",
        "chain_id": hex(&CHAIN.0),
        "committee": c.members().iter().map(|m| json!({"key": hex(&m.key), "weight": m.weight.to_string()})).collect::<Vec<_>>(),
        "total": c.total().to_string(),
        "quorum": c.quorum().to_string(),
        "finalization": hex(&f.encode()),
        "result": if accept { "accept" } else { "reject" },
    })
}

fn all_vectors() -> Vec<(String, Value)> {
    let mut v = vec![
        ("committee-admit.json".to_string(), committee_json(true)),
        ("committee-reject.json".to_string(), committee_json(false)),
        ("quorum.json".to_string(), quorum_json()),
    ];
    for kind in VOTE_KINDS {
        v.push((format!("vote-{kind}.json"), vote_json(kind)));
    }
    for (name, w, s, ok) in FINALIZATIONS {
        v.push((
            format!("finalization-{name}.json"),
            finalization_json(w, s, ok),
        ));
    }
    v
}

#[test]
fn vectors_match_code() {
    for (name, v) in all_vectors() {
        assert_eq!(load(&name), v, "{name} drifted from the code");
    }
}

#[test]
#[ignore = "regenerates the published vectors; run only with a spec change"]
fn regenerate_vectors() {
    std::fs::create_dir_all(path("")).unwrap();
    for (name, v) in all_vectors() {
        store(&name, &v);
    }
}

/// Reads the files the way a wallet or another implementation would, without the generators.
#[test]
fn vectors_check_from_files() {
    let field = |v: &Value, k: &str| unhex(v[k].as_str().unwrap());
    for name in ["committee-admit.json", "committee-reject.json"] {
        let v = load(name);
        let keys: Vec<ValidatorKey> = v["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| ValidatorKey::from_bytes(&unhex(k.as_str().unwrap())).unwrap())
            .collect();
        for case in v["cases"].as_array().unwrap() {
            let members = case["members"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| Member {
                    key: keys[m[0].as_u64().unwrap() as usize].clone(),
                    weight: m[1].as_str().unwrap().parse().unwrap(),
                })
                .collect();
            let got = AdmittedCommittee::admit(members).map_or_else(|e| e.kind(), |_| "admit");
            assert_eq!(got, case["result"].as_str().unwrap(), "{}", case["name"]);
        }
    }
    for e in load("quorum.json")["entries"].as_array().unwrap() {
        let w: u64 = e["total"].as_str().unwrap().parse().unwrap();
        assert_eq!(quorum(w).to_string(), e["quorum"].as_str().unwrap());
    }
    for kind in VOTE_KINDS {
        let v = load(&format!("vote-{kind}.json"));
        let chain = ChainId(field(&v, "chain_id").try_into().unwrap());
        let ctx = CompositeContext::new(CompositeRole::Vote, &chain);
        let key = ValidatorKey::from_bytes(&field(&v, "public_key")).unwrap();
        let m = field(&v, "message");
        let suffix = format!("_{}", kind.to_uppercase());
        let ns = [b"KESTREL_SIMPLEX".as_slice(), suffix.as_bytes()].concat();
        assert_eq!(
            m,
            [&[ns.len() as u8][..], &ns, &field(&v, "subject")].concat()
        );
        key.composite()
            .verify(&ctx, &m, &field(&v, "signature"))
            .unwrap();
        assert_eq!(message_id(&ctx, &m).to_vec(), field(&v, "vote_id"));
        assert!(Vote::<Scheme, D>::decode(field(&v, "vote")).is_ok());
    }
    for (name, ..) in FINALIZATIONS {
        let v = load(&format!("finalization-{name}.json"));
        let chain = ChainId(field(&v, "chain_id").try_into().unwrap());
        let members: Vec<Member> = v["committee"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| Member {
                key: ValidatorKey::from_bytes(&unhex(m["key"].as_str().unwrap())).unwrap(),
                weight: m["weight"].as_str().unwrap().parse().unwrap(),
            })
            .collect();
        let n = members.len();
        let wallet = CommitteeVerifier::new(&chain, &Committee::new(members).unwrap());
        let f = Finalization::<Scheme, D>::decode_cfg(field(&v, "finalization"), &n).unwrap();
        let ok = f.verify(&mut rng(), &wallet, &Sequential);
        assert_eq!(ok, v["result"] == "accept", "{name}");
    }
}
