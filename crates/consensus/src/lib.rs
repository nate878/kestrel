//! Kestrel's patches to Commonware Simplex. Spec: `docs/spec/consensus.md`.

// The vendored, patched Commonware consensus crate (spec F1). Later patches use it; until
// then this keeps the dependency, and so the `[patch.crates-io]` entry, in the build.
use commonware_consensus as _;
