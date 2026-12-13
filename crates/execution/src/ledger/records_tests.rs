//! Account records (execution spec A1).

use super::records::*;
use commonware_cryptography::{Hasher as _, Sha256};
use kestrel_crypto::{
    address::{Address, fingerprint},
    composite::{CompositePurpose, CompositeSigningKey},
    slh::{SlhPurpose, SlhSigningKey},
};

/// A wallet account and its key record.
fn keyed() -> (Address, KeyRecord) {
    let spending =
        CompositeSigningKey::from_bytes(&[7; 64], CompositePurpose::AccountSpending).unwrap();
    let recovery = SlhSigningKey::from_seed(&[9; 48], SlhPurpose::AccountRecovery).public_key();
    let address = Address::wallet_account(&spending.public_key(), &recovery);
    let record = KeyRecord {
        public_key: *spending.public_key().as_bytes(),
        recovery: fingerprint(&recovery),
    };
    (address, record)
}

#[test]
fn balance_leaf_roundtrip() {
    let leaf = BalanceLeaf {
        balance: 0x0102_0304_0506_0708,
        nonce: 0x1112_1314_1516_1718,
        has_keys: true,
    };
    let bytes = leaf.encode();
    let mut expected = vec![1, 1, 0, 0, 0, 0, 0, 0];
    expected.extend_from_slice(&leaf.balance.to_be_bytes());
    expected.extend_from_slice(&leaf.nonce.to_be_bytes());
    expected.extend_from_slice(&[0; 8]);
    assert_eq!(bytes, expected);
    assert_eq!(BalanceLeaf::decode(&bytes), Ok(leaf));
    let (address, record) = keyed();
    let bytes = record.encode();
    let mut expected = vec![1, 0, 1];
    expected.extend_from_slice(&record.public_key);
    expected.extend_from_slice(&record.recovery);
    assert_eq!(bytes, expected);
    assert_eq!(bytes.len(), KEY_RECORD_BYTES);
    assert_eq!(KeyRecord::decode(&bytes, &address), Ok(record));
    assert_eq!(
        key_record_key(&address).as_ref(),
        &Sha256::hash(&[b"KESTREL-KEYS".as_slice(), address.hash()]).0
    );
    assert_eq!(
        leaf_key(&address).as_ref(),
        &Sha256::hash(&[b"KESTREL-BALANCE".as_slice(), address.hash()]).0
    );
}

/// A1: one case per way stored records can be wrong; each is corruption.
#[test]
fn malformed_record_is_corruption() {
    let (address, record) = keyed();
    let plain = BalanceLeaf {
        balance: 5,
        nonce: 1,
        has_keys: false,
    }
    .encode();
    let flagged = BalanceLeaf {
        balance: 5,
        nonce: 1,
        has_keys: true,
    }
    .encode();
    let keys = record.encode();
    let set = |mut b: Vec<u8>, at: usize, v: u8| {
        b[at] = v;
        b
    };
    let leaf_cases = [
        (plain[..31].to_vec(), RecordError::LeafLength(31)),
        (set(plain.clone(), 0, 2), RecordError::LeafVersion(2)),
        (set(plain.clone(), 1, 2), RecordError::LeafReserved),
        (set(plain.clone(), 2, 1), RecordError::LeafReserved),
        (set(plain.clone(), 31, 1), RecordError::LeafReserved),
    ];
    for (bytes, error) in leaf_cases {
        assert_eq!(BalanceLeaf::decode(&bytes), Err(error));
    }
    let mut identity = keys.clone();
    identity[3 + 1_312..3 + 1_344].fill(0);
    identity[3 + 1_312] = 1;
    let key_cases = [
        (keys[..1_378].to_vec(), RecordError::KeyRecordLength(1_378)),
        (set(keys.clone(), 0, 2), RecordError::KeyRecordVersion(2)),
        (set(keys.clone(), 2, 2), RecordError::KeyRecordSuite(2)),
        (identity, RecordError::KeyInvalid),
        (
            set(keys.clone(), 1_378, keys[1_378] ^ 1),
            RecordError::KeysNotAccount,
        ),
    ];
    for (bytes, error) in key_cases {
        assert_eq!(KeyRecord::decode(&bytes, &address), Err(error));
    }
    let other = Address::from_hash([0x42; 32]);
    assert_eq!(
        account(&other, Some(&flagged), Some(&keys)),
        Err(RecordError::KeysNotAccount)
    );
    assert_eq!(
        account(&address, Some(&flagged), None),
        Err(RecordError::FlagWithoutKeys)
    );
    assert_eq!(
        account(&address, Some(&plain), Some(&keys)),
        Err(RecordError::KeysWithoutFlag)
    );
    assert_eq!(
        account(&address, None, Some(&keys)),
        Err(RecordError::KeysWithoutLeaf)
    );
    assert_eq!(account(&address, None, None), Ok(None));
    let read = account(&address, Some(&flagged), Some(&keys))
        .unwrap()
        .unwrap();
    assert_eq!(read.keys, Some(record));
}
