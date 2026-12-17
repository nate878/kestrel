# M2 PR 1c: Codex findings and responses

Round 1 of 1 (CLI and devnet budget). Output: `m2-pr1c-codex-r1-output.md`. Verdict: reject, 1 High. Every verified finding was fixed or answered below; no further round was run (budget).

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | High | Export copied the requested key and the genesis as raw bytes, and `devnet.json` with unknown fields. | Yes. | **Fixed:** the key must decode and be the client that `devnet.json` lists. The genesis passes the wallet's own checks (`chain::pins`). `devnet.json` leaves as parsed (`to_json`). Test: a substituted key file is refused. |
| 2 | Medium | Import never synced the directory holding `dir`; the selector writer never synced `HOME` for a new `.kestrel`. | Yes. | **Fixed:** `dir`'s parent is synced before the marker is removed and the selector written, and the home is synced after `.kestrel` is prepared. |
| 3 | Medium | Exclusive creation pins only the last path component; a replaceable parent redirects later writes. | Yes, in principle. | **Answered, not changed:** the parent is the owner's own directory. Whoever can replace it already runs as the owner and can write the selector directly. Directory-relative I/O would add a mechanism without changing who is trusted. |
| 4 | Medium | The lock and the key came from two opens of the path. | Yes. | **Fixed:** the key is read from the locked descriptor itself (`lock_client` returns both). |
| 5 | Medium | A newline in `dir` could write an unreadable selector. | Yes. | **Fixed:** `selector_line` refuses a path that isn't UTF-8 or holds a line break, before anything is created, and again in the writer. |
| 6 | Low | Export accepted client 1 from a client-2 machine. | Yes. | **Fixed:** only clients 2 and 3, never the machine's own. Tested. |
| 7 | Low | A decodable genesis with a bad committee passed import. | Yes. | **Fixed:** `chain::pins`, the same checks a wallet command makes. |
| 8 | Low | Every selector read failure was reported as "no devnet". | Yes. | **Fixed:** that hint only when the selector is absent; other errors keep their cause. |
| 9 | Low | `--json` gives text for export and import. | Yes. | **Answered:** the same as `devnet init`, which has no JSON form either. Not changed. |
| — | — | Selector accepted `+2` and `02`. | Yes. | **Fixed:** one digit. Test `selector_client_line_strict`. |
