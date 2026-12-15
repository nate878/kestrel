You are checking one fix in Kestrel (Rust, on Commonware v2026.11.0 in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). Read-only. **Narrow fix check, not a review round.**

A narrow check (`prompts/reviews/m1-pr8a-codex-fixcheck-output.md`, item 3) found that aborting `Sync.handle` before its task's first poll skipped building `Owned`, leaving the resolver running. Review only `git show 81cf0ee`: is that closed (an abort at any point, before or after the first poll, aborts the resolver and closes the routes)? Would the new immediate-abort case in `sync_handle_owns_the_resolver` fail without the fix? Check CW's deterministic and tokio runtimes' behaviour when an unpolled task is aborted (is its future dropped?).

Output under about 150 words: verified or not verified, with file:line evidence.
