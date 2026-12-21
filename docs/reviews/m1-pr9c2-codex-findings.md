# M1 PR 9c-2: Codex findings and rulings

## Code round 1 (of 3): reject, with 2 Highs and 5 Mediums

Verbatim in `m1-pr9c2-codex-r1-output.md`.

| Finding | Ruling |
|---|---|
| H: a damaged record reads as an empty store (one sync leaves the other copy empty; CW adopts it). | **Fixed, Commonware first:** checked in pinned CW (`metadata/storage.rs:104-112`: only both copies invalid is corruption; `:166-169`: an empty copy is valid). No CW patch: `create` syncs twice, so both copies hold the record (W2's revocation commits, signer K5 step 2). Tests `damaged_copy_recovers_from_other` and `both_copies_damaged_is_corrupt` (failed first), `create_after_one_sync_opens`. Rule added: two syncs; none removed (W4). |
| H: Z1: line readers leave plain copies, the tty reader reads ahead, the words are formatted into heap strings, the quiz answers echo. | **Fixed:** every non-hidden answer is read a byte at a time into a pre-sized zeroizing buffer (`read_line_raw`), from `/dev/tty` or standard input's descriptor, so no read-ahead buffer holds a copy; hidden answers through `rpassword` (its `SafeString` zeroizes); the words are written straight to the terminal; the three words are read hidden. `reads_one_line_unbuffered`. |
| M: create accepts a store holding only a foreign key; CW collapses duplicate keys. | **Fixed in part:** one shape check (`record`) for create, exists and open; `foreign_key_is_corrupt` (failed first). **Answered:** duplicate keys need checksum-valid crafted bytes, i.e. a writer with the owner's access; CW's decoder is not patched. |
| M: a scripted restore reads `/dev/tty` when one exists; an unclear answer picks no recovery phrase. | **Fixed:** standard input is used whenever it is not a terminal (`create` needs one); only y or n is accepted. `unclear_answer_refused` (control: fails with the old rule); the real binary in `scripted_restore_never_shows_words`. |
| M: owner-only applies only to new directories; non-Linux parent syncs. | **Fixed:** an existing `~/.kestrel/wallet` must be a directory, not a link, with no group or other bits (`unsafe_wallet_dir_refused`; control fails). **Answered:** the CLI is Linux-only (decision 0054), where CW's startup `syncfs` makes new parents durable. |
| M: storage tests miss raw CRC damage, extra keys, a sync tear, a production write's count. | **Fixed:** the tests above and `production_record_uses_pinned_count` (the record `create` writes opens at 210,000 iterations, not 209,999). |
| M: `phrase_never_logged` captures only injected stdout, with identical entropy. | **Fixed:** distinct phrases; `refusal_shows_no_word`; the real binary's stdout and stderr for scripted restores (a refusal, a success, a second restore) in `tests/wallet_output.rs`. |

Rules added: two syncs for the key record; refusing an unsafe wallet directory; strict y or n. Removed: none (a fix that deletes was not available: each closes a path that existed).

## Code round 2 (of 3): reject, with 1 High and 4 Mediums; process rule 3 applies

Verbatim in `m1-pr9c2-codex-r2-output.md`. Confirmed: K5, the count, the salt, the cipher, the AAD, the two syncs' replication, the raw reader, the zeroized buffers. The High is round 1's spot (the record's durability), so **process rule 3 applies: nothing below is applied, and no round 3 runs.** The owner's standing rule does not cover it: the cause is CW `Metadata`'s recovery, which the signer record and the trust store share, and no simpler wallet-only design is clear. For the owner.

| Finding | Checked | Proposed ruling (not applied) |
|---|---|---|
| H: a committed record can still read as an empty store: a crash between the two syncs leaves one copy; a recovery truncates a damaged copy without rebuilding it, so later damage to the survivor reads as fresh; two zero-length copies look fresh. | Holds (CW `metadata/storage.rs:104-112, 166-169`). | **Option 1 (recommended for M1):** accept it for the key record. The record is derived from the phrase, and a lost one costs no funds: `create` and `restore` would then run on an empty store, and the phrase restores the same address. W4 says so; the CLI's "no wallet" message points to `kestrel wallet restore`. **Option 2:** a CW patch: `Metadata::init` fails closed when one copy is invalid and the other empty, and rewrites a recovered copy. That would serve the signer record and the trust store too, and goes upstream. |
| M: a damaged blob header or a value that fails to decode aborts the open, even with an intact peer. | Holds. | Under option 2, CW's per-copy recovery covers both. Under option 1, it is corruption and the command stops (fail closed), with restore as the way out. |
| M: `rpassword` shows the prompt before turning echo off; restore falls back to standard input when it is a terminal and `/dev/tty` will not open. | Holds. | Turn echo off before the prompt (`rpassword`'s config, prompt written by Kestrel after); a terminal standard input without `/dev/tty` refuses. |
| M: a writable `~/.kestrel` can swap the wallet directory; a blank answer means no. | Holds. | Check `~/.kestrel` too (owner-only, not a link); require an explicit y or n and change the prompts to `[y/n]`. |
| M: the leak tests miss the real `create` path. | Holds. | A pseudo-terminal test of `create` (text and `--json`) capturing stdout and stderr and checking echo. |

**Owner (2026-12-15):** finish 9c-2 under the standing rule. Option 1 is the one inside it (wallet and CLI only, no CW change), so it is applied: W4 records that a key record CW's recovery loses reads as empty, accepted for M1, since the phrase restores the same address. Option 2 (the CW `Metadata` patch) is not taken. Applied:
- a terminal standard input without `/dev/tty` refuses; standard input is used only when it is not a terminal;
- `~/.kestrel` must not be a link nor writable by group or others (as the wallet directory, which must be owner-only);
- only an explicit y or n, prompts `[y/n]`.
**Answered:** `rpassword` writes its prompt before turning echo off, so only keys typed before the prompt appears could echo; not patched. A pseudo-terminal test of `create` would need a new dependency; the terminal is injected in `create`'s unit tests, and the real binary is tested for scripted restores.

## Code round 3 (of 3, the budget): approve with fixes, no High

Verbatim in `m1-pr9c2-codex-r3-output.md`. Codex confirmed the two syncs' recovery, option 1's scope, the directory hold against racing creates, K5 and W4, and the raw reader. No further round.

| Finding | Ruling |
|---|---|
| M: secret input can echo between `rpassword`'s prompt and its echo-off. | **Later (owner's minimum-overhead ruling):** only a paste inside that window echoes; fixing it means Kestrel's own termios handling. In STATUS's later items. |
| M: the directories are checked after a recursive create, and not for their owner. | **Fixed:** `~/.kestrel` then `wallet` are each created alone (never through a link) and must be owned by the effective user (`libc::geteuid`; `libc` is in the tree). |
| L: `yes`/`no` accepted. | **Fixed:** only `y` or `n`, either case. |
| L: no pseudo-terminal test of `create`. | **Later**, with the echo fix. |
