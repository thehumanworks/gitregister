# M2-10-session-refs-first: the session refs move before the ledger
Milestone: M2 (hardening of the store)    Agent: implementer    Depends on: M3-20-drain-ends, M4-4a-purge, M2-9-store-beside-git (all change what the host does with a plan)

## Goal
A Git that is killed while it moves refs can leave a snapshot without its entry in the ledger, which `repair` completes, and never an entry without its snapshot. Rule 5 of DECISIONS D72.

## Requirements
REQ-STORE-007, REQ-LEDGER-001, REQ-INST-006.

## Model
`verification/models/store/Store.tla`, promise `AnEntryHasItsSnapshot` (fails in today's text in every world, traces of 10 to 12 states) and `RepairSaysInOrderOnlyWhenItIs`. Property test with `// model: Store.AnEntryHasItsSnapshot`: after a kill at any point of a write that has both halves, every SessionEntry of the ledger has its snapshot under the session's ref. The `drain` and `sharing` models have the same step: read their reports before you begin, and stop and report if either needs another order.

## Design
ARCHITECTURE §5.1 step 2: two `git update-ref --stdin` transactions, the session refs first, then the ledger with the deletions of the temporary refs; each ref with the old value the plan was made from. A write with one half keeps one transaction. Fixed: the order, and that a failed first transaction ends the write before the second. The implementer's choice: whether the plan carries two lists or the host splits one. Not for what takes content away: a purge and a scrub keep the orders of D70 and D71.

Added on 2026-12-27 (round 2 of the model): `Store.NoLeftoverStays` is this packet's too (the half that rule 5 keeps out would stay for ever).

## After the model of sharing (2026-12-27, DECISIONS D78)
1. The exception "for what takes content away" has a third member: a merge that brings a tombstone (`merge` in `crates/cli/src/sync/receive.rs` puts the ledger and the session refs that the tombstone changes into one plan). A host that splits every plan into session refs and then the ledger would delete a transcript before the ledger says why. The order of the writes of `fetch` and `sync` stays: the file of §5.6; the copy of the remote's ledger; the local ledger; the refs that a tombstone takes away; `trusted`; and in a write of its own the store's refs of the remote's sessions.
2. "Never an entry without its snapshot" does not hold as written for a session that is captured again: the new session tree leaves out the snapshot that is replaced, and after a kill behind the session ref the older entry is still current with its snapshot gone from the ref. What holds, and what the property test asserts: every current entry that this clone wrote has its snapshot under the session's ref, or a snapshot there names it in `replaces`.

## Files
May create or change: `crates/core/src/plan/refs.rs` and its tests, `crates/host/src/store/**` (what carries a plan out), `crates/host/tests/**`, `crates/cli/tests/cli/**`, `docs/plan/reports/M2-10-session-refs-first.md`.
Must not change: the purge and the scrub; the formats.

## Acceptance
1. A test kills Git between the two transactions (the test machine of `disturbed.rs`) for an `import` and a drain's round: the store has a snapshot without its entry (a merge of `fetch` moves no session ref but for the snapshots that a tombstone takes away; a kill there leaves the copy of the remote's ledger ahead of the ledger, which is M2-9's to name); the next writer or `repair` completes it; `repair` never says "in order" before that.
2. The property test of the Model section.
3. The number of Git processes of a drain's round is one more than before and still fixed (the test that counts them changes by one, and says why).
4. `scripts/gate fast` passes; the end-to-end package passes.

## Out of scope
The transport's own transactions on the remote (the `sharing` model).
