# M4-1b-sync-review: the findings of the second-model review of the sharing rules
Milestone: M4    Agent: implementer    Depends on: M4-1-sync-plan

## Goal
`docs/plan/reviews/M4-1-sync-plan.md` (verdict BLOCK) found two ways in which `core::sync` decides wrongly what a remote receives or keeps, one way in which the dry run and the push disagree, and a walk that grows with the square of the ledger. After this packet each finding has a test that failed before and a fix. Nothing calls `core::sync` yet, so its interface may change where a finding needs it.

## Requirements
- REQ-SYNC-003: the dry run names exactly what a sync would send.
- REQ-SYNC-004: a session goes to a remote only with a link that counts there or goes there now.
- REQ-NFR-007: a record of a newer format is kept and nothing is decided over it.
- REQ-PRIV-004: nothing of a private session leaves.

## Design
The review file is the list. The architect's rulings:

1. **A link "is on the remote" only if it counts there.** `View::new` takes the remote's side from the remote ledger's pairs and their counting links, not from every link record. A withdrawn link on the remote never makes a session shareable. Test with two manual links of one person (the review's scenario), and the mirror case: the remote's link counts and the local ledger holds a void for it that cannot go (the commit is `Other`) — say in the report what the selection is there and why.
2. **Step 7 knows what the selection knew.** `sessions_to_visit` and `session_push` get what the merged ledger knows of unknown formats (and whatever else of the merged ledger they need), so that a session with a record of unknown format known here only is left alone on every remote (FORMATS 3.0), with the readable purge as the one exception. The currency of snapshots stays the destination ledger's. One test walks `select`, `after`, `sessions_to_visit`, `session_push` in a row for that case.
3. **The selection sees the state of the remote's tree.** Per session the input says whether the remote has no ref, a readable tree (with its snapshot IDs), a tree of a newer format, or an invalid one; a snapshot that `session_push` would not write is held back with a reason of its own in `Why`. A property test over generated inputs: every snapshot the selection announces for a session is in the tree that `session_push` writes, and every `Leave` has the matching reason in the selection.
4. **Ancestry in one pass.** The parent relation is built once per `View` and the answers (privacy, pending work, purged above) are kept per session, so a chain of n sessions costs about n steps, with cycles, disagreeing parents and the 16-step limit decided exactly as now. Tests: a chain of 20,000 sessions is selected within a bound that a quadratic walk cannot meet (count steps through a counter the tests can read, or bound the time generously; say which), and explicit cases of exactly 16 and 17 parent steps for privacy and for pending work.
5. **Traceability.** `REQ-SYNC-005` (retries, remembered refusals) is M4-2's; remove it from the tests here that do not show it.
6. **A ref that is not visited is left**, also when its tree is empty or holds snapshots without entries: only reading it could tell. Property test: for a session that `sessions_to_visit` does not name, `session_push` on any tree that agrees with the remote's ledger gives `Nothing`.
7. Commit IDs of 64 digits (SHA-256 repositories) in the scenario and generated tests, beside those of 40.

## Files
May create or change: `crates/core/src/sync/**`, `crates/core/tests/sync/**`, `crates/core/tests/sync.rs`.
Must not change: everything else. If a fix needs a new accessor on `Ledger`, say so in the report and add only that.

## Acceptance
1. For findings 1 to 4, a named test that fails on `dev` as it is and passes after; the report says how each failed.
2. The 83 existing tests pass unchanged, or each changed expectation is listed with its reason.
3. `scripts/gate fast` passes. Mutation check on `crates/core/src/sync` with no survivor that is not explained; the output stays under `.work/m41b-mut`.
4. The report lists every change to the public interface of `core::sync`, for the packet M4-2.

## Out of scope
The commands, Git, and the network (M4-2). Over-limit sessions and what a purged session started (M4-4).
