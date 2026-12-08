# Task 2: spec for signer safety, key rotation and coordinated restart

Use the kestrel-dev skill (spec work). Write no code.

**Task:** write `docs/spec/signer.md` using `docs/templates/spec.md`, plus a decision record for each real choice you make.

**Why:** this spec decides what gets signed and stored. It closes the O1 risk (cloned or rolled-back signing state can double-sign) as far as a home validator can.

**Read first:**
- the design's sections Signer safety, Coordinated restart, Releases and upgrades, Security model and Trust anchors;
- `crates/signer/CLAUDE.md`;
- Commonware Simplex's voter and journal code at `2a4fd93`: `consensus/src/simplex/config.rs` (Floor, partition, reporter docs) and `consensus/src/simplex/actors/voter/`.

**Cite file and line for every claim about Commonware.** If the code contradicts the design, stop and report it.

## The spec must define

1. **Journal guarantees.** Exactly what Commonware's vote journal guarantees: when an entry is durable relative to sending the vote, what replays on restart, and how the floor works. Then define what Kestrel adds on top: every signing decision and its exact retransmission bytes, and the cross-view exclusions (never nullify and finalize the same view; never two different votes for one slot).
2. **Restart assumptions** for an ordinary restart, stated exactly: one machine per key, and storage that keeps what it reports as flushed. List what the setup wizard's flush test checks on Linux and on Windows.
3. **Key retirement.** The signals that retire a consensus key:
   - a damaged or missing journal;
   - a journal older than this node's last known state;
   - the same key seen voting from elsewhere;
   - a restore detected by the wizard.

   Retirement is permanent.
4. **Key rotation.** The rotation transaction signed by the offline SLH-DSA authority key: its exact format, its signature context, when it takes effect (the next epoch), and how the retired key is fenced.
5. **Halt detection.** "Available signing weight < Q", with how operators see it.
6. **Coordinated restart by state export.** Step by step:
   - operators report their highest finality certificate;
   - the export at the highest certificate;
   - the new genesis with a fresh chain ID and the replacement keys;
   - the release-key signature;
   - the rule for when to resume;
   - what wallets do;
   - the documented loss case.
7. **Test plan.** Map every rule to S5 tests: a crash at every flush point, restore from backup, two machines with one key, whole-committee power loss, filesystem rollback, Windows sleep and wake, and the restart drill.

## Done when

- The spec is complete per the template, and every rule is testable.
- Open questions are listed for the owner.
- `prompts/codex-review.md` is filled in spec mode for this spec.
- `docs/STATUS.md` is updated.

Stop there. Do not start implementation.
