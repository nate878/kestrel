//! Message-hash IDs (spec I1).

use sha2::{Digest, Sha256};

use crate::context::CompositeContext;

/// A transaction or vote ID: `SHA-256("KESTREL-ID" ‖ ctx ‖ M)`. Signature bytes are never an
/// input, so every valid signature over one message gives the same ID.
pub fn message_id(ctx: &CompositeContext, msg: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"KESTREL-ID");
    h.update(ctx.as_bytes());
    h.update(msg);
    h.finalize().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composite::tests::key_for;
    use crate::context::{ChainId, CompositeRole};
    use crate::testutil::*;
    use serde_json::{Value, json};

    fn ctx(role: CompositeRole, chain: u8) -> CompositeContext {
        CompositeContext::new(role, &ChainId([chain; 32]))
    }

    #[test]
    fn ignores_signature() {
        let c = ctx(CompositeRole::Tx, 1);
        let k = key_for(&[1; 64], CompositeRole::Tx);
        // Hedged signing: two valid signatures over one message differ.
        let (s1, s2) = (k.sign(&c, b"m").unwrap(), k.sign(&c, b"m").unwrap());
        assert_ne!(s1, s2);
        k.public_key().verify(&c, b"m", &s1).unwrap();
        k.public_key().verify(&c, b"m", &s2).unwrap();
        // The ID takes no signature input at all; two signed copies of one message share it.
        assert_eq!(message_id(&c, b"m"), message_id(&c, b"m"));
        let mut h = Sha256::new();
        h.update(b"KESTREL-ID");
        h.update(c.as_bytes());
        h.update(b"m");
        assert_eq!(message_id(&c, b"m"), <[u8; 32]>::from(h.finalize()));
    }

    #[test]
    fn binds_role_and_chain() {
        let m = b"same bytes";
        let tx = message_id(&ctx(CompositeRole::Tx, 1), m);
        assert_ne!(tx, message_id(&ctx(CompositeRole::Vote, 1), m));
        assert_ne!(tx, message_id(&ctx(CompositeRole::Tx, 2), m));
    }

    /// Spec C4: each Commonware vote kind signs `union_unique(namespace ‖ suffix, subject)`, so a
    /// signature or an ID for one kind never stands for another.
    #[test]
    fn vote_kind_separation() {
        // Suffixes from CW `consensus/src/simplex/scheme/mod.rs:142-147` at 2a4fd93.
        let kinds: [&[u8]; 3] = [b"_NOTARIZE", b"_NULLIFY", b"_FINALIZE"];
        // CW `utils/src/lib.rs:197-209` `union_unique`: varint(len(namespace)) ‖ namespace ‖ msg.
        // The namespaces here are shorter than 128 bytes, so the varint is one byte.
        let union_unique = |kind_namespace: &[u8], msg: &[u8]| {
            assert!(kind_namespace.len() < 128);
            let mut v = vec![kind_namespace.len() as u8];
            v.extend_from_slice(kind_namespace);
            v.extend_from_slice(msg);
            v
        };
        let namespace = b"kestrel-simplex";
        let subject = b"epoch 1, view 7, parent 6, payload";
        let c = ctx(CompositeRole::Vote, 9);
        let k = key_for(&[7; 64], CompositeRole::Vote);
        let pk = k.public_key();
        let msgs: Vec<Vec<u8>> = kinds
            .iter()
            .map(|suffix| union_unique(&[&namespace[..], suffix].concat(), subject))
            .collect();
        let sigs: Vec<_> = msgs.iter().map(|m| k.sign(&c, m).unwrap()).collect();
        for (i, sig) in sigs.iter().enumerate() {
            for (j, m) in msgs.iter().enumerate() {
                assert_eq!(
                    pk.verify(&c, m, sig).is_ok(),
                    i == j,
                    "signed {i}, verified as {j}"
                );
            }
        }
        let ids: Vec<_> = msgs.iter().map(|m| message_id(&c, m)).collect();
        assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
        assert_eq!(msgs[1][..24], *b"\x17kestrel-simplex_NULLIFY");
    }

    fn ids_json() -> Value {
        let entries: Vec<Value> = [
            (CompositeRole::Tx, b"" as &[u8]),
            (CompositeRole::Tx, b"kestrel"),
            (CompositeRole::Vote, b"kestrel"),
        ]
        .iter()
        .map(|(role, m)| {
            let c = ctx(*role, 0x33);
            json!({"ctx": hex(c.as_bytes()), "msg": hex(m), "id": hex(&message_id(&c, m))})
        })
        .collect();
        json!({"source": "Kestrel crypto spec I1: SHA-256(\"KESTREL-ID\" ‖ ctx ‖ M)", "entries": entries})
    }

    #[test]
    fn id_vectors() {
        assert_eq!(
            load("ids.json"),
            ids_json(),
            "vectors drifted from the code"
        );
    }

    #[test]
    #[ignore = "regenerates the published vectors; run only with a spec change"]
    fn regenerate_vectors() {
        store("ids.json", &ids_json());
    }
}
