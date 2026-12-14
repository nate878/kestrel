//! The signer record's format, `create` and `open` (signer spec, Signer record; decision 0040).

use super::*;
use commonware_runtime::{Blob as _, Runner as _, Storage as _, deterministic};

pub(crate) const CHAIN: [u8; 32] = [0xab; 32];

/// A valid KEY value for a fixed test secret.
pub(crate) fn key_value(secret: &[u8]) -> Vec<u8> {
    let mut v = vec![0x00, 0x01, 0x00, 0x40];
    v.extend_from_slice(secret);
    v
}

pub(crate) fn binding_value(chain_id: [u8; 32], voted: u8, epoch: u64) -> Vec<u8> {
    let mut v = chain_id.to_vec();
    v.push(voted);
    v.extend_from_slice(&epoch.to_be_bytes());
    v
}

/// Writes `entries` into the `signer` partition through a raw `Metadata`, bypassing `Record`.
pub(crate) async fn write_raw(ctx: &deterministic::Context, entries: &[(u64, Vec<u8>)]) {
    let mut raw = RawMetadata::init(ctx.child("raw"), config()).await.unwrap();
    for (k, v) in entries {
        raw.put(U64::new(*k), v.clone());
    }
    raw.sync().await.unwrap();
}

/// The bytes of both of `Metadata`'s blobs, concatenated.
pub(crate) async fn raw_blobs(ctx: &deterministic::Context) -> Vec<u8> {
    let mut out = Vec::new();
    for name in [b"left".as_slice(), b"right"] {
        let (blob, len) = ctx.open(PARTITION, name).await.unwrap();
        let buf = blob
            .read_at(0, len as usize, Default::default())
            .await
            .unwrap();
        out.extend_from_slice(buf.coalesce().as_ref());
    }
    out
}

/// Whether any 8-byte window of `secret` appears in `haystack`: a partial remnant counts.
pub(crate) fn contains(haystack: &[u8], secret: &[u8]) -> bool {
    secret
        .windows(8)
        .any(|needle| haystack.windows(8).any(|w| w == needle))
}

/// A test secret with no repeated byte, so a remnant of any 8 bytes is found.
pub(crate) const SECRET: [u8; 64] = {
    let mut s = [0u8; 64];
    let mut i = 0;
    while i < 64 {
        s[i] = 0x80 + i as u8;
        i += 1;
    }
    s
};

#[test]
fn open_refuses_missing_record() {
    deterministic::Runner::default().start(|ctx| async move {
        assert!(matches!(
            Record::open(ctx.child("open")).await,
            Err(Error::Missing)
        ));
        let blobs = ctx.scan(PARTITION).await.unwrap_or_default();
        assert!(blobs.is_empty(), "open created {blobs:?}");
    });
}

#[test]
fn create_refuses_existing_record() {
    deterministic::Runner::default().start(|ctx| async move {
        let record = Record::create(ctx.child("create")).await.unwrap();
        assert!(record.binding().is_none() && !record.has_key());
        drop(record);
        assert!(matches!(
            Record::create(ctx.child("again")).await,
            Err(Error::Exists)
        ));
        // A voter's record is never empty: the empty record it made opens as a lost one.
        assert!(matches!(
            Record::open(ctx.child("open")).await,
            Err(Error::Missing)
        ));
    });
}

#[test]
fn record_round_trips() {
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(
            &ctx,
            &[(1, key_value(&[7; 64])), (2, binding_value(CHAIN, 1, 41))],
        )
        .await;
        let record = Record::open(ctx.child("open")).await.unwrap();
        assert!(record.has_key());
        assert_eq!(
            record.binding(),
            Some(Binding {
                chain_id: CHAIN,
                voted: true,
                last_voted_epoch: 41
            })
        );
    });
}

/// Raw record entries: (Metadata key, value).
type Entries = Vec<(u64, Vec<u8>)>;

#[test]
fn malformed_record_is_corrupt() {
    let mut short_secret = key_value(&[7; 64]);
    short_secret.pop();
    let mut short_len = key_value(&[7; 63]);
    short_len[3] = 0x3f;
    let mut other_suite = key_value(&[7; 64]);
    other_suite[1] = 0x02;
    let mut long_binding = binding_value(CHAIN, 1, 1);
    long_binding.push(0);
    let rows: [(&str, Entries); 8] = [
        ("KEY one byte short", vec![(1, short_secret)]),
        ("KEY with a 63-byte secret", vec![(1, short_len)]),
        ("KEY with suite 0x0002", vec![(1, other_suite)]),
        ("BINDING one byte long", vec![(2, long_binding)]),
        ("BINDING one byte short", vec![(2, CHAIN.to_vec())]),
        ("voted = 2", vec![(2, binding_value(CHAIN, 2, 1))]),
        (
            "voted = 0 with epoch 5",
            vec![(2, binding_value(CHAIN, 0, 5))],
        ),
        ("an unknown key 3", vec![(3, vec![0])]),
    ];
    for (name, entries) in rows {
        deterministic::Runner::default().start(|ctx| async move {
            write_raw(&ctx, &entries).await;
            assert!(
                matches!(
                    Record::open(ctx.child("open")).await,
                    Err(Error::Corrupt { .. })
                ),
                "{name}"
            );
        });
    }
}

#[test]
fn open_refuses_stray_or_empty_blobs() {
    // Only an unrelated blob: CW's `init` would create both copies and open empty.
    deterministic::Runner::default().start(|ctx| async move {
        ctx.open(PARTITION, b"stray").await.unwrap();
        assert!(matches!(
            Record::open(ctx.child("open")).await,
            Err(Error::Corrupt { .. })
        ));
    });
    // A valid record beside an unrelated blob.
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(&ctx, &[(2, binding_value(CHAIN, 0, 0))]).await;
        ctx.open(PARTITION, b"stray").await.unwrap();
        assert!(matches!(
            Record::open(ctx.child("open")).await,
            Err(Error::Corrupt { .. })
        ));
    });
    // Both copies present but empty: a record that lost its contents, not a new one.
    deterministic::Runner::default().start(|ctx| async move {
        ctx.open(PARTITION, b"left").await.unwrap();
        ctx.open(PARTITION, b"right").await.unwrap();
        assert!(matches!(
            Record::open(ctx.child("open")).await,
            Err(Error::Missing)
        ));
    });
}

#[test]
fn oversized_value_stops() {
    deterministic::Runner::default().start(|ctx| async move {
        // A KEY value one byte over CW's bound: refused by CW's loader before decoding.
        let mut raw = Metadata::<_, U64, Vec<u8>>::init(
            ctx.child("raw"),
            MetadataConfig {
                partition: PARTITION.into(),
                codec_config: ((0..=69usize).into(), ()),
            },
        )
        .await
        .unwrap();
        raw.put(U64::new(1), vec![0; 69]);
        drop(raw.sync().await.unwrap());
        let opened = Record::open(ctx.child("open")).await;
        assert!(matches!(opened, Err(Error::Corrupt { .. })), "{opened:?}");
    });
}

/// Flips bytes inside one copy, so CW's checksum fails and `init` adopts the other copy.
pub(crate) async fn damage(ctx: &deterministic::Context, copy: &[u8]) {
    let (blob, len) = ctx.open(PARTITION, copy).await.unwrap();
    assert!(len > 12, "copy {copy:?} is empty");
    blob.write_at(10, vec![0xff, 0x00], Default::default())
        .await
        .unwrap();
    blob.sync().await.unwrap();
}

#[test]
fn open_refuses_a_lost_or_damaged_record() {
    // One copy written, then damaged, beside an empty copy: CW would open it empty.
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(&ctx, &[(2, binding_value(CHAIN, 0, 0))]).await;
        let (_, left) = ctx.open(PARTITION, b"left").await.unwrap();
        let written: &[u8] = if left > 0 { b"left" } else { b"right" };
        damage(&ctx, written).await;
        assert!(matches!(
            Record::open(ctx.child("open")).await,
            Err(Error::Missing)
        ));
    });
    // One copy's blob removed: open neither recreates it nor opens the record.
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(&ctx, &[(2, binding_value(CHAIN, 0, 0))]).await;
        ctx.remove(PARTITION, Some(b"right")).await.unwrap();
        assert!(matches!(
            Record::open(ctx.child("open")).await,
            Err(Error::Missing)
        ));
        assert_eq!(ctx.scan(PARTITION).await.unwrap(), vec![b"left".to_vec()]);
    });
}

#[test]
fn provisioned_record_missing_a_copy_stops_unchanged() {
    for removed in [b"left".as_slice(), b"right"] {
        deterministic::Runner::default().start(|ctx| async move {
            let mut record = Record::create(ctx.child("create")).await.unwrap();
            record.new_key(CHAIN).await.unwrap();
            drop(record);
            ctx.remove(PARTITION, Some(removed)).await.unwrap();
            let kept: &[u8] = if removed == b"left" {
                b"right"
            } else {
                b"left"
            };
            let (blob, len) = ctx.open(PARTITION, kept).await.unwrap();
            let before = blob
                .read_at(0, len as usize, Default::default())
                .await
                .unwrap();
            drop(blob);
            assert!(matches!(
                Record::open(ctx.child("open")).await,
                Err(Error::Missing)
            ));
            assert_eq!(ctx.scan(PARTITION).await.unwrap(), vec![kept.to_vec()]);
            let (blob, len) = ctx.open(PARTITION, kept).await.unwrap();
            let after = blob
                .read_at(0, len as usize, Default::default())
                .await
                .unwrap();
            assert_eq!(before.coalesce().as_ref(), after.coalesce().as_ref());
        });
    }
}

#[test]
fn both_copies_damaged_is_corrupt() {
    deterministic::Runner::default().start(|ctx| async move {
        let mut record = Record::create(ctx.child("create")).await.unwrap();
        record.new_key(CHAIN).await.unwrap();
        drop(record);
        damage(&ctx, b"left").await;
        damage(&ctx, b"right").await;
        let opened = Record::open(ctx.child("open")).await;
        assert!(matches!(opened, Err(Error::Corrupt { .. })), "{opened:?}");
    });
}
