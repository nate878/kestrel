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
