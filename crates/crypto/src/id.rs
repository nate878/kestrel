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
    use crate::composite::CompositeSigningKey;
    use crate::context::{ChainId, CompositeRole};
    use crate::testutil::*;
    use serde_json::{Value, json};

    fn ctx(role: CompositeRole, chain: u8) -> CompositeContext {
        CompositeContext::new(role, &ChainId([chain; 32]))
    }

    #[test]
    fn ignores_signature() {
        let c = ctx(CompositeRole::Tx, 1);
        let (s1, s2) = (
            CompositeSigningKey::from_bytes(&[1; 64]),
            CompositeSigningKey::from_bytes(&[2; 64]),
        );
        assert_ne!(s1.sign(&c, b"m").unwrap(), s2.sign(&c, b"m").unwrap());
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
