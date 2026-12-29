# M7-5 hardening checklist

The [task](../tasks/M7-5-hardening.md) mixes defects, measurements, design
questions and observations made before later commits. Each of its 143
numbers appears in the first column once. The decision links cover both
the cases changed and the ones intentionally left as documented limits.
The [integration record](../COMPLETION.md) tracks actual test execution.

| Items | Disposition | Evidence and limits |
|---|---|---|
| 1 | Changed | A complete, unlinked file feeds fast-import. The [cut and descriptor trials](M7-5-1.md) use both Gits. |
| 2, 7, 9, 19, 22, 23, 38, 47, 67 | Earlier work | [Messages and installation](M7-5a-messages-and-install.md) and [remaining cases](M7-5f-ends.md). Item 47 remains the documented last-instant edit race in §5.9. |
| 3, 12, 15, 16, 17, 20, 55, 71, 102, 109, 110 | Earlier work | [Triage](M7-5-hardening.md), M3-15, M6-2 and §7.1. URL rendering, bounded helpers, Git environment, revision errors, failed edit calls and build profiles. TLC retries a JVM crash only once. |
| 4, 11, 34, 40, 82, 115, 121, 141 | Changed | [Transport](M7-5-transport.md). Reject unusable names explicitly, limit a fetch, explain refused publication and restore, recheck a competing reader, compact idle push events in repair. |
| 5, 68, 70, 124, 126, 127, 130, 134 | Changed or retained | [Store outcomes](M7-5-store.md). Report an uncertain .keep without deleting it. Preserve the only copy, bound repair retries and retain the whole transaction on a blocked ref. |
| 6, 8, 52, 54, 81, 118, 135 | Reconciled | [Doctor and repair](M7-5g-doctor-repair.md), including the existing step-six regression for the clone's own sync. |
| 10 | Changed | [Diagnostic inventory](M7-5-10.md). Recovery instructions preserve the spelling used to invoke the program. |
| 13 | Changed | [Capture and cached facts](M7-5-13.md). An excluded file cannot supply new evidence through earlier state. |
| 14, 26, 29, 30, 31, 32, 33, 41, 43, 59, 60, 69, 76, 78, 79, 86, 87, 90, 94, 99, 101, 128, 129 | Changed or retained | [Drain decisions and tests](M7-5-drain.md) cover [ordering](M3-21-drain-order-and-news.md), [lockless drains](M3-22-drains-without-locks.md), [first event after import](M3-24-first-event-after-import.md) and §8 counts. Item 59 retains the cost of reading all transcripts needed for one decision. Item 129 tracks the cost of looking up all sessions needed for a waiting commit. |
| 18 | Changed | Both Git variables reach the sandbox and package tests. An absent Git fails dual-version coverage (402e419). |
| 21, 25, 72, 73, 74, 75, 85, 93, 100, 103, 117 | Changed or retained | [History and resource limits](M7-5-history.md). Original history, gitlink changes, shallow ranges, attribution limits, bounded summaries and export. |
| 24 | Earlier work | [One hook lookup budget](M7-5d-hook-lookups.md). |
| 27 | Changed | D107, [grouped event vectors](../../spec/vectors/local.json), Workspaces model. One event per common Git directory, even for linked worktrees. |
| 28, 39, 44, 58, 83, 84, 92, 97, 111, 114, 122 | Limits | [Transport trials and decisions](M7-5-transport.md), D83, D86, D93 and D94. Includes restored-history model checks. Live server behaviour and multi-ref atomicity remain unconfirmed. |
| 35, 36, 37, 45, 61, 65, 80, 96, 98, 119, 131, 132, 133 | Earlier work | [Resolve, forge and regression tests](M7-5b-resolve-forge-tests.md) and D100. Host aliases requiring execution of user SSH configuration remain outside automatic discovery. |
| 42, 48 | Changed | D108, d41f80e and [Watching](../../../verification/models/drain/Watching.tla) cover a growing silent transcript and retain the marker and time fallbacks. |
| 46, 56, 57, 64, 66, 77 | Limits | [Original triage](M7-5-hardening.md) and D100 retain the hook interruption and viewer limits, the co-author property and the existing lookup budget. |
| 49, 50, 51 | Earlier work | [Session naming, duplicate rows and waits](M7-5c-naming-and-waiting.md). |
| 53, 63 | Earlier work or reconciled | c1a7d8e removed fixture timing dependence. [M2-9](M2-9-store-beside-git.md) handles a young unindexed pack under D80. |
| 62 | External check open | [Compatibility](../../user/compatibility.md). Real workflow identity, API permissions and stored comment bytes need authorised GitHub and GitLab trials. A local stand-in cannot answer these. |
| 88, 104, 112 | Recovery limits | [Maintenance advice](../../user/troubleshooting.md), D80, D90, D96 and [purge round six](M4-4a-purge.md). Git's 12-hour guard, a failed index, retained objects and a late publication followed by removal are distinct cases. |
| 89 | Changed | The [announcement protocol](M3-22-drains-without-locks.md) and the stale-writer tests implement D85. |
| 91, 95, 105, 108, 120 | Changed or documented | [Reading guide](../../user/reading-history.md), [forge addresses](M7-5e-forge-address.md), [comment semantics](../../spec/FORMATS.md). Includes all parts of 95, the limits of Git's memory use and where a prior comment may still be visible. |
| 106, 107 | Changed | D106, [session evidence](M7-5-106-107.md), ended children and evidence across worktrees. |
| 113, 116, 125, 140 | Changed | [Test isolation and cleanup](M7-5-harness.md), eccebb3 and a0d5947. Observe queue progress, reap stand-ins and never share a writable global Git configuration. |
| 123 | Changed | [M4-8](M4-8-removal-without-locks.md) and both unlocked OnDemand configurations. |
| 136, 137, 139 | Earlier work | [Forge address](M7-5e-forge-address.md), [obsolete reader and deterministic deletion](M7-5f-ends.md). |
| 138 | Changed | [Avoid constructing unnecessary pairs](M7-5-138.md). |
| 142, 143 | Changed | [Bounded path lookup](M7-5-142.md), [forge process and unborn branch](M7-5-143.md). |
