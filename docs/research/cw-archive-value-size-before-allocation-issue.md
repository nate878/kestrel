# Upstream issue draft: an archive value read allocates its stored size before checking it

For the owner to file on `commonwarexyz/monorepo`. Found by Codex while reviewing M1 PR 3a (#73), round 1. Tracked as Kestrel open finding F7, which must be fixed before M5 (owner, 2026-12-13). If upstream declines, Kestrel carries a small patch (owner, 2026-12-13). Kestrel has no workaround.

---

**Title:** storage/journal: `Glob::get` allocates the index entry's `value_size` before checking it against the blob

**Body:**

Version: v2026.11.0 (`2a4fd93`).

**What happens.**
- A prunable archive read (`archive/prunable/storage.rs`, `get_index`) takes `(value_offset, value_size)` from the index journal's entry and calls `Oversized::get_value`. That calls `Glob::get(section, offset, size)` (`journal/segmented/glob.rs:130–137`).
- `Glob::get` calls `writer.read_at(offset, size as usize)`. `read_at` (`runtime/src/utils/buffer/paged/view.rs:209–216`) first runs `IoBufMut::with_capacity(len)`, and only then calls `read_into`. `read_into` is what checks `offset + len` against the blob's size, returning `OffsetOverflow` or `BlobInsufficientLength`.
- So an index entry whose `value_size` is wrong makes the read reserve up to `u32::MAX` bytes (4 GiB) before the read is refused.

**When it matters.**
- The index entry is covered by its page's checksum, so random corruption is caught first. What remains is an entry with a valid checksum and a wrong size: a write bug, or a data directory edited or swapped outside the process.
- With overcommit the reservation may succeed lazily, and the read then fails as it should. Under strict overcommit, or with a memory limit, the process aborts on the allocation instead of returning an error the application can report.
- The recovery path's `Glob::verify` reads the same way (`glob.rs:170–183`).

**Expected.** A read whose `offset + size` exceeds the blob's length fails with `BlobInsufficientLength` (or `OffsetOverflow`) before anything is allocated. A caller that knows its largest value could also pass that bound, and get an error rather than an allocation above it.

**Suggested fix.** In `read_at` (or in `Glob::get` and `Glob::verify` before they call it), check `offset.checked_add(len)` against `self.size` before `with_capacity`, exactly as `read_into` already does. This needs no format change. `read_into`'s own check then becomes a second line of defence.

A test: write one value, rewrite its index entry with a larger `value_size` and a recomputed page checksum, then `get` it. It should return `BlobInsufficientLength` without a large allocation (for example, under a counting allocator).
