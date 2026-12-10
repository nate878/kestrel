# vendor/

Commonware crates that Kestrel carries with its own patches. The only one is `commonware-consensus`. Every other Commonware crate comes unmodified from crates.io. Spec: `docs/spec/consensus.md`, rules F1–F3.

| Path | What it is |
| --- | --- |
| `commonware-consensus/` | The published `commonware-consensus` 2026.11.0 crate (git `2a4fd93`), byte for byte, with the patch files applied. The workspace uses it through `[patch.crates-io]` in the root `Cargo.toml`. |
| `commonware-consensus.patches/` | One patch file per Kestrel patch, applied in numeric order (see its README). |
| `commonware-consensus.source` | The crate's name, version, git commit and `.crate` SHA-256, read by the scripts below. |

## Rules

- Never edit `commonware-consensus/` by hand. Change a patch file, re-apply the patches to a fresh copy of the published crate, and replace the tree. `scripts/vendor-check.sh` must pass.
- A new diff against upstream needs a spec update and owner approval first (F3).
- The tree is not a workspace member, so workspace lints and Kestrel's tests do not run on it. Commonware's own suite does run, through `scripts/vendor-upstream-tests.sh`.
- `.gitattributes` turns off line-ending conversion here, so Windows checkouts stay byte-identical.

## Checks

```bash
scripts/vendor-check.sh                     # F1: published crate + patches = vendored tree
scripts/vendor-upstream-tests.sh [cw-dir]   # F2: Commonware's consensus tests on the vendored source
```

CI runs both (jobs `vendor-check` and `vendor-upstream-tests`).
