# At most 16 unclaimed shards a peer (decision 0059): review findings and dispositions

Round budget: 1 (measurement); spent. The reviewer agent ran first: no High, one Medium, six Low. The Medium was that the stall run at 64 came from a build without decision 0056's check and failed on it; it was rerun on this branch and passes. The Lows are fixed too, except that the unit test pins figures and not the engine's setting (finding 2 below).

Codex round 1 (output `m1-shard-buffer-size-codex-r1-output.md`): **approve with fixes**, two Low.

| # | Severity | Finding | Disposition |
| --- | --- | --- | --- |
| 1 | Low | A dropped shard was said to always cost a fetch; other shards may still be enough. | **Fixed:** "may". The 2 seconds are named an estimate. |
| 2 | Low | The unit test would pass if the engine went back to 64 while the constant stayed 16. | **Not changed.** The engine builds that configuration inline and exposes none of it; a test would need a new function for one field. The constant is used only there, and is now private. |

Not added: a run that forces a needed shard out. Commonware's own suite covers a full ring, and rules B1 and B3 do not depend on its size.
