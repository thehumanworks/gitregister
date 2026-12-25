# M5-2b: a part of the ledger is read level by level
Milestone: M5    Agent: implementer    Depends on: M5-2

## Goal
`read_ledger_part` of the host asks Git only for directories that the directory above really has. Today it asks for two paths for each wanted session and commit, also for those that are not in the ledger, and a `log --json` or `show --json` whose messages name 64,000 different sessions spends 15 s there (report of M5-2 round 2: 15.1 s before, 0.3 s with a trial of this change).

## Requirements
- REQ-NFR-005: `show` for one commit answers in under 100 ms with a ledger of 100,000 links. The change must not make the common case (a few wanted commits and sessions, all of them there) ask Git more often than it does today; say what it asks before and after.
- REQ-QUERY-002, REQ-QUERY-006: `log` and `show` with many named sessions stay usable.
- REQ-STORE-004, REQ-NFR-008: what a part of the ledger is refused for (a tree that is too large, a wrong shape, a name that is no record, the limit on bytes over all trees of one reading) stays exactly as it is, with the same errors for the same ledgers.

## Design
Fixed: the signature and the result of `Store::read_ledger_part` and what `LedgerPart` holds; the limits and their order (the bytes of all trees read for one part count together against the limit, as `check_bytes` does today); no new Git subcommand (the closed list of ARCHITECTURE §7.1).
The implementer's choice: whether the directories below are asked for by path, as today, or taken by the ID that the tree above lists (which needs no question by path at all); how many rounds of questions a reading takes (at most one for each level of the ledger's tree, FORMATS §3).
The trial patch of the M5-2 agent is `.work/_architect/m52-host-ledger-by-level.trial.patch` in the main tree: a starting point, not finished code.

## Files
May create or change: `crates/host/src/store_io/ledger.rs`, its tests under `crates/host/tests/store/`, the two tests of `crates/cli` that count what Git is asked (`show::queries_only_read_and_ask_git_little`, `log::a_named_session_is_looked_up_once_or_not_at_all`) and only their counts, `docs/plan/reports/M5-2b-ledger-part-by-level.md`.
Must not change: `crates/core`, the other readers of the store, any limit.

## Acceptance
1. A host test that fails today: a part with 10,000 wanted sessions of which none is in the ledger asks Git for no path of a session (count the questions through the test host or a Git stand-in, not time).
2. A property or table test: for ledgers with sessions and commits there and not there, on every level, the part read is equal to the one that the old way reads (keep the old function in the test as the reference, or compare with `read_ledger` cut down to what was wanted).
3. Every refusal that the existing tests of `read_ledger_part` know still comes, with the same error. A tree on the way that is a file, a link or a submodule entry is handled as today.
4. The changed counts of the two `crates/cli` tests are each explained in the report (which question went, which came).
5. The table of the M5-2 report (1,000 commits with 64 different names each: `log --json`, `show --json`) measured again, and `show` for one commit with the fixture of `tests/perf` when the machine allows it; otherwise say that it was not measured.
6. `scripts/gate fast` passes; mutants of the changed lines are caught.

## Out of scope
Any other way to make `log` faster; the memory that macOS's allocator keeps.
