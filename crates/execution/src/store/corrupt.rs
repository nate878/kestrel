//! Which backend errors report corruption (G4: corruption halts the node; it is never a
//! retryable storage error). Each predicate names the variants Commonware uses for data that is
//! present but wrong: a failed checksum, a malformed complete frame, a missing node of a tree
//! that should hold it. Nested errors are classified by their source.

use crate::{history::MerkleError, state::QmdbError};
use commonware_runtime::Error as RuntimeError;
use commonware_storage::{
    archive::Error as ArchiveError, journal::Error as JournalError,
    metadata::Error as MetadataError,
};

pub(super) fn runtime(e: &RuntimeError) -> bool {
    matches!(
        e,
        RuntimeError::PartitionCorrupt(_)
            | RuntimeError::BlobCorrupt(..)
            | RuntimeError::InvalidChecksum
    )
}

pub(super) fn journal(e: &JournalError) -> bool {
    match e {
        JournalError::Corruption(_)
        | JournalError::InvalidBlobName(_)
        | JournalError::Codec(_)
        | JournalError::ChecksumMismatch(..)
        | JournalError::OffsetDataMismatch { .. } => true,
        JournalError::Runtime(e) => runtime(e),
        JournalError::Metadata(e) => metadata(e),
        _ => false,
    }
}

pub(super) fn metadata(e: &MetadataError) -> bool {
    match e {
        MetadataError::Corruption(_) => true,
        MetadataError::Runtime(e) => runtime(e),
    }
}

/// The prunable archive uses only its journals and metadata; ordinal and freezer errors come
/// from other archive kinds. A value frame shorter than its index entry says, or one whose
/// offset plus size overflows, is corruption here: the archive reads only values its index
/// holds, and a lookup outside the retained range returns nothing without reading.
pub(super) fn archive(e: &ArchiveError) -> bool {
    match e {
        ArchiveError::RecordCorrupted
        | ArchiveError::Journal(JournalError::Runtime(
            RuntimeError::BlobInsufficientLength | RuntimeError::OffsetOverflow,
        )) => true,
        ArchiveError::Journal(e) => journal(e),
        ArchiveError::Metadata(e) => metadata(e),
        ArchiveError::Ordinal(_) | ArchiveError::Freezer(_) => false,
    }
}

pub(super) fn merkle(e: &MerkleError) -> bool {
    match e {
        MerkleError::MissingNode(_) | MerkleError::DataCorrupted(_) => true,
        MerkleError::Journal(e) => journal(e),
        MerkleError::Metadata(e) => metadata(e),
        _ => false,
    }
}

pub(super) fn qmdb(e: &QmdbError) -> bool {
    match e {
        QmdbError::DataCorrupted(_) | QmdbError::NoRetainedCommit(_) => true,
        QmdbError::Merkle(e) => merkle(e),
        QmdbError::Journal(e) => journal(e),
        QmdbError::Metadata(e) => metadata(e),
        QmdbError::Runtime(e) => runtime(e),
        _ => false,
    }
}
