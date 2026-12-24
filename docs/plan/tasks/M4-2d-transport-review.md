# M4-2d-transport-review: the findings of the second review of the transport
Milestone: M4    Agent: implementer    Depends on: M4-2a-transport

## Goal
The second model read the transport (`docs/plan/reviews/M4-2a-transport.md`, verdict BLOCK). DECISIONS D51 says what is taken and what is rejected. After this packet each taken finding has a test that fails on today's code and passes, and the rejected one has a test that shows the store stays whole.

## Requirements
- REQ-SYNC-009: transport runs as the user's own Git and leaves nothing in the code repository.
- REQ-STORE-004: gitregister never writes a ref of the code repository (a push that Git takes for a branch writes its tracking ref).
- REQ-LEDGER-005: a remote's ledger that does not descend from the last one accepted is not merged; for the transport this means that a push replaces a remote ledger only where the expected value stands, so nobody's history is replaced unseen.
- REQ-STORE-007: local writes are crash-safe: no state after a kill that the next run cannot continue from. (This packet first named REQ-NFR-006 here, which is about secrets in logs; corrected at acceptance, the tests name REQ-STORE-007.)
- REQ-NFR-006: no command writes a secret to an error message: what Git says about a remote is shown without a password.

## Design
Read the review first, then D51 and ARCHITECTURE §5.5 "Transport" and "What a push did" (both changed with D51). The review is another model's reading: check each claim against Git 2.34.8 and the dev shell's Git before you build on it, and say in the report where it was wrong.

1. **No push to a name that only ends like the ref** (finding 1, D51 point 1). Each change of a push carries `--force-with-lease=<other name>:` (expected absent) for `refs/<ref>`, `refs/tags/<ref>`, `refs/heads/<ref>`, `refs/remotes/<ref>`, `refs/remotes/<ref>/HEAD`, before the lease of the ref itself. Fixed: the outcome (below). Yours: how the command is built. If one of the two Gits does not use the first lease that fits, stop and report `blocked` with what you measured; do not build the fallback without a word from the architect.
   Test, real Git, both versions: the remote has no `refs/register/ledger` and has a branch `refs/heads/refs/register/ledger` at commit X; a push of a child of X with expected value X is not taken; the branch is still at X; the code repository has no new ref, no `FETCH_HEAD`, no new object. The same for a session ref, for a tag of that name, and for a deletion. The existing tests for creation with both names and for the ambiguity stay as they are.
2. **The result is read for the whole name** (D51 points 1 and 6, finding 7). `report.rs` keeps enough of a porcelain line to refuse one that does not fit the change that was asked: another destination name, a deletion flag for an update, an update for a deletion. Such a line is "not taken", and the look that follows decides between moved and refused as today. Replace the fixture lines of `answers.rs` (source `x`, `+` for everything) by lines as each Git prints them; take them from real runs, not from memory.
3. **Only commits of the store are pushed** (finding 2, D51 point 2). Before Git starts: each new value is a commit of the repository's object format that the store holds alone, and the walk from it that stops at the expected value (the whole walk for a creation) finds everything in the store alone. Otherwise the push is not started and the caller gets an error that names the object by its ID. The CLI test that publishes the code repository's `HEAD` as a ledger (`crates/cli/tests/cli/hook/git.rs`, near line 367) is wrong by this rule: make it publish a commit of the store, and add the refusal test for a commit that only the code repository has.
4. **`Whole` for commits only** (finding 3). `is_whole` reads the type in the store first. Tests with a blob, a tree and an annotated tag asked for by ID: none is `Whole`; say in the report which result each gets and why.
5. **The lock during a push in a partial clone** (finding 5, D51 point 4). When the code repository is a partial clone (the test that `crates/cli/src/code.rs` `PARTIAL` already makes; move or share it as fits, without a second reading of the rule), `push` takes the register's lock before Git starts and holds it until Git has ended, also when the push fails. In every other clone a push takes no lock, as today, and a test says so. Test with Git 2.34.8: the push that makes Git fetch (the case of your round-2 report, "Point 1, what is left") runs while the lock is held: a second taker fails during the push and succeeds after it. If `push` is called by somebody who holds the lock already (M4-2c will), it must not wait for itself: fix the interface so that this cannot happen and say how.
6. **Limits by kind of file** (finding 6). The copy path of a session applies the transcript limit to transcripts and the metadata limits to the marker and the manifests, with the same constants as `store_io/session.rs`. Test: one valid small session under `register.maxTranscriptBytes=16` comes through the direct fetch and through the copy path with the same result.
7. **The rejected finding** (finding 4, D51). No change to how the lock is lent. Add the test: a real `git index-pack --stdin` in the store that is fed a pack slowly, the cleanup of leftovers while it runs, the rest of the pack; then the store passes `git fsck` and what the cleanup's caller reads is as before. Both ways the pack writer can end (it fails, it finishes) are fine; the test says which happened on each Git. Every process the test starts has an end of its own (a bound on its loop or a timeout), so that a killed test leaves nothing running.

## Files
May create or change: `crates/host/src/transport/**`, `crates/core/src/sync/transport/**`, `crates/host/tests/transport/**`, `crates/host/src/real.rs` and `crates/host/src/host.rs` only for point 5, `crates/cli/src/code.rs` only to share the partial-clone test, `crates/cli/tests/cli/hook/git.rs` only for point 3, `docs/plan/reports/M4-2d-transport-review.md`.
Must not change: `crates/core/src/sync/select.rs`, `view.rs` and anything else of `crates/core/src/sync/` outside `transport/` (M4-2b works there); `crates/host/src/store_io/**` (M2-5c works there; read its constants, do not move them); the specification.

## Acceptance
1. Each of points 1 to 6 has at least one test that fails on commit `dce0e4b` and passes now; the report lists them by name with the failure each showed before the fix.
2. The tests of points 1, 5 and 7 run against both Gits (`GITREGISTER_TEST_OLD_GIT`).
3. `scripts/gate fast` passes. Mutation testing of the changed files of `crates/core/src/sync/transport/`: no survivor that is not explained.
4. The footprint test of the transport (code repository byte for byte as before) still covers every new case.
5. The report says for each of the seven findings: confirmed or not, with what you ran.

## Out of scope
The several-push-URL refusal (M4-2b, M4-2c). A `.keep` file that a killed fetch leaves (a later packet for `doctor` and `repair`). `sync` itself.
