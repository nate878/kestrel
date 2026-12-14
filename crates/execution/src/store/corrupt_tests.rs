//! The corruption classifier, variant by variant (owner, after PR 2 round 2): data that is
//! present but wrong is corruption and halts the node (G4); anything else, including a pruned
//! or out-of-range request, is not.

use super::{Error, corrupt, history, state};
use crate::{history::MerkleError, state::QmdbError};
use commonware_runtime::Error as RuntimeError;
use commonware_storage::{
    archive::Error as ArchiveError,
    journal::Error as JournalError,
    merkle::{Location, Position},
    metadata::Error as MetadataError,
};
use std::{io, sync::Arc};

fn runtime_corrupt() -> RuntimeError {
    RuntimeError::InvalidChecksum
}

fn runtime_fault() -> RuntimeError {
    RuntimeError::BlobSyncFailed("p".into(), "b".into(), Arc::new(io::Error::other("disk")))
}

#[test]
fn runtime_variants() {
    for e in [
        RuntimeError::PartitionCorrupt("p".into()),
        RuntimeError::BlobCorrupt("p".into(), "b".into(), "why".into()),
        RuntimeError::InvalidChecksum,
    ] {
        assert!(corrupt::runtime(&e), "{e}");
    }
    for e in [
        runtime_fault(),
        RuntimeError::Closed,
        RuntimeError::BlobMissing("p".into(), "b".into()),
        RuntimeError::PartitionMissing("p".into()),
        RuntimeError::BlobInsufficientLength,
    ] {
        assert!(!corrupt::runtime(&e), "{e}");
    }
}

#[test]
fn journal_variants() {
    for e in [
        JournalError::Corruption("why".into()),
        JournalError::Codec(commonware_codec::Error::EndOfBuffer),
        JournalError::ChecksumMismatch(1, 2),
        JournalError::OffsetDataMismatch {
            section: 1,
            offset: 2,
            expected_len: 3,
            actual_len: 4,
        },
        JournalError::Runtime(runtime_corrupt()),
        JournalError::Metadata(MetadataError::Corruption("why".into())),
        JournalError::InvalidBlobName("x".into()),
    ] {
        assert!(corrupt::journal(&e), "{e}");
    }
    for e in [
        JournalError::Runtime(runtime_fault()),
        JournalError::Metadata(MetadataError::Runtime(runtime_fault())),
        JournalError::ItemPruned(3),
        JournalError::ItemOutOfRange(3),
        JournalError::SectionOutOfRange(3),
        JournalError::AlreadyPrunedToSection(3),
        JournalError::ItemTooLarge(3),
    ] {
        assert!(!corrupt::journal(&e), "{e}");
    }
}

#[test]
fn metadata_variants() {
    assert!(corrupt::metadata(&MetadataError::Corruption("why".into())));
    assert!(corrupt::metadata(
        &MetadataError::Runtime(runtime_corrupt())
    ));
    assert!(!corrupt::metadata(&MetadataError::Runtime(runtime_fault())));
}

#[test]
fn archive_variants() {
    for e in [
        ArchiveError::RecordCorrupted,
        ArchiveError::Journal(JournalError::ChecksumMismatch(1, 2)),
        ArchiveError::Journal(JournalError::InvalidBlobName("x".into())),
        ArchiveError::Journal(JournalError::Runtime(RuntimeError::BlobInsufficientLength)),
        // A value's stored offset plus size past `u64` (CW `Glob::get`; Codex 3a round 1).
        ArchiveError::Journal(JournalError::Runtime(RuntimeError::OffsetOverflow)),
        ArchiveError::Metadata(MetadataError::Corruption("why".into())),
    ] {
        assert!(corrupt::archive(&e), "{e}");
    }
    for e in [
        ArchiveError::Journal(JournalError::Runtime(runtime_fault())),
        ArchiveError::Journal(JournalError::AlreadyPrunedToSection(3)),
        ArchiveError::Metadata(MetadataError::Runtime(runtime_fault())),
    ] {
        assert!(!corrupt::archive(&e), "{e}");
    }
}

#[test]
fn merkle_variants() {
    for e in [
        MerkleError::MissingNode(Position::new(3)),
        MerkleError::DataCorrupted("why"),
        MerkleError::Journal(JournalError::ChecksumMismatch(1, 2)),
        MerkleError::Metadata(MetadataError::Corruption("why".into())),
    ] {
        assert!(corrupt::merkle(&e), "{e}");
    }
    for e in [
        MerkleError::ElementPruned(Position::new(3)),
        MerkleError::RangeOutOfBounds(Location::new(3)),
        MerkleError::LeafOutOfBounds(Location::new(3)),
        MerkleError::Empty,
        MerkleError::Journal(JournalError::Runtime(runtime_fault())),
        MerkleError::Metadata(MetadataError::Runtime(runtime_fault())),
    ] {
        assert!(!corrupt::merkle(&e), "{e}");
    }
}

#[test]
fn qmdb_variants() {
    for e in [
        QmdbError::DataCorrupted("why"),
        QmdbError::NoRetainedCommit(Location::new(3)),
        QmdbError::Merkle(MerkleError::MissingNode(Position::new(3))),
        QmdbError::Journal(JournalError::Corruption("why".into())),
        QmdbError::Metadata(MetadataError::Corruption("why".into())),
        QmdbError::Runtime(runtime_corrupt()),
    ] {
        assert!(corrupt::qmdb(&e), "{e}");
    }
    for e in [
        QmdbError::OperationPruned(Location::new(3)),
        QmdbError::KeyNotFound,
        QmdbError::StaleBatch,
        QmdbError::Merkle(MerkleError::ElementPruned(Position::new(3))),
        QmdbError::Journal(JournalError::ItemPruned(3)),
        QmdbError::Runtime(runtime_fault()),
    ] {
        assert!(!corrupt::qmdb(&e), "{e}");
    }
}

/// The store's conversions follow the classifier and keep the backend's context.
#[test]
fn store_errors_follow_the_classifier() {
    let corrupt = history::Error::Merkle {
        op: "read a node",
        source: MerkleError::MissingNode(Position::new(3)),
    };
    let Error::Corrupt(why) = Error::from(corrupt) else {
        unreachable!()
    };
    assert!(why.starts_with("read a node: "), "{why}");
    let unavailable = history::Error::Unavailable {
        leaves: 9,
        height: 3,
    };
    assert!(matches!(
        Error::from(unavailable),
        Error::History(history::Error::Unavailable { .. })
    ));
    let pruned = history::Error::Merkle {
        op: "build a history proof",
        source: MerkleError::ElementPruned(Position::new(3)),
    };
    assert!(matches!(Error::from(pruned), Error::History(_)));
    let qmdb = state::Error::Qmdb {
        op: "read state",
        source: QmdbError::DataCorrupted("why"),
    };
    assert!(matches!(Error::from(qmdb), Error::Corrupt(_)));
    let qmdb = state::Error::Qmdb {
        op: "read state",
        source: QmdbError::KeyNotFound,
    };
    assert!(matches!(Error::from(qmdb), Error::State(_)));
}
