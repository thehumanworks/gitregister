PACKET: M2-10-session-refs-first
STATUS: partial
REQS: REQ-STORE-007, REQ-LEDGER-001, REQ-INST-006

## What changed
- crates/core/src/plan/refs.rs and mod.rs give a two-part plan its first transaction and the values expected after it. A capture checks the old ledger and installs the sessions first. The second transaction checks those sessions and updates the ledger with the temporary ref deletions. A merge checks the old sessions and records the tombstone first, then checks the new ledger and takes the affected refs away (D78). Single writes, including the separate steps of purge and scrub, keep one transaction.
- crates/host/src/store_io/apply.rs stops on the first refusal. It tests for a moved ref against the right side of the first transaction before diagnosing a lock. Cleanup remains safe on either side.
- crates/cli/src/repair/captures.rs keeps a failed repair from claiming that no capture was half done.
- crates/core/tests/plan.rs checks every partial application of either transaction, including repeated captures and replacements. The generated cases vary one to four sessions.
- crates/host/tests/store/apply.rs, crash.rs and killed.rs exercise a refused or lost session, interruptions in every call and Git killed before, inside and after each update.
- crates/host/tests/store/commands.rs checks both ways of packing after M2-9.
- crates/cli/tests/cli/interrupted.rs and processes.rs check interrupted imports, new captures, replacements and the one extra Git process for a combined write in a round.
- crates/cli/tests/cli/sync/meanwhile/links.rs stops a merge between publishing the tombstone and removing a remote copy.
- verification/models/README.md connects these tests to Store, Drain and recovery.

## Evidence
- gate: pending the integrated build.
- tests added: a_plan_that_is_cut_anywhere_can_be_finished, a_merge_publishes_the_tombstone_before_taking_any_copy_away, a_failed_session_transaction_is_followed_only_by_cleanup, a_session_lost_between_the_two_transactions_stops_the_ledger, a_capture_killed_between_its_transactions_has_a_snapshot_but_no_new_entry, when_the_tombstone_has_just_arrived_the_ref_is_still_there.
- mutation check: in a bare synthetic store, removing an installed session before the second transaction caused Git to refuse the ledger write (128). The original order, retry and tombstone-first removal passed on Git 2.34.8 and 2.56.1, each with SHA-1 and SHA-256, using python3 .work/_scratch/M2-10-session-refs-first/transactions.py. Rust mutation runs pending.
- verification (V packets): no changes to the checked models.

## Not done / known gaps
Rust tests, the gate and end-to-end tests await the shared build. The Git transaction experiment does not exercise the CLI.

## Needs a decision
None.

## Out-of-scope observations
None.

GATE-BLOCKED: waiting for the shared toolchain build and the integrated run.
