# M5-6-e2e-reading: the commands that read history, tested from the specification
Milestone: M5    Agent: acceptance-tester    Depends on: M4-6b-e2e-deletion (the tester's time), none in code

## Goal
Black-box tests of `log`, `blame`, `resolve` and `check` and of named sessions in `show`, written from the specification before or beside the commands, and the list of what the specification leaves open.

## Requirements
REQ-QUERY-002, REQ-QUERY-003, REQ-QUERY-006, REQ-LINEAGE-002, REQ-LINEAGE-003, REQ-LINEAGE-005, REQ-FORGE-003, REQ-STORE-004, REQ-NFR-008.

## Design
From ARCHITECTURE §5.7, §7.3, §7.5, FORMATS §3.1, §3.2, §7, §8 and DECISIONS D52 and D54 only (D54 changed rules of D52: read both); no reading of `crates/`. The implementers' own e2e tests (`tests/e2e/tests/{log,blame,resolve,check}.rs`) are theirs: write yours in `tests/e2e/tests/reading.rs` and do not read theirs first.

Scenarios, each on both Gits:
1. The life of a lineage: an agent's commit with the trailer is cherry-picked, rebased on a "forge" (a second clone that rebases without hooks and pushes) and squashed; at each step `show`, `log` and `check --policy linked` say what the specification says, and `resolve` in its three ways repairs each.
2. `log`: order, filters, `-n`, `hasMore`, a range, the first commit of a repository, a detached `HEAD`, an empty range, a shallow clone (`rangeIsCut`), SHA-256.
3. `blame`: uncommitted lines, a rename, `-L`, a bare repository, a file that does not exist (status 2), a binary file, a file with CRLF lines.
4. `check`: every cell of the table of §5.7; the precedence of the statuses; every reason of FORMATS §8 appears in at least one test; what ends the command before a verdict; the empty range; the verdict with standard output closed.
4a. `resolve`: every row of its table and every reason of FORMATS §8, with overlapping evidence, answered Voids, a range that holds the commit, and a second write.
4b. `log` while a branch moves (if you can make it move between pieces from outside; say how, or say that you could not).
5. Messages as input: every line form of FORMATS §7 "Reading" that is read and every one that is not, through `show --json`.
6. Nothing is written by a query: the footprint after each command; `resolve` without `--write` makes no ledger commit.
7. Hostile text: a subject, a path and a line of a file with escape sequences and invisible characters.

Planted faults as in M4-6a: for each scenario at least one fault in your stand-in that the test must catch.

## Files
May create or change: `tests/e2e/tests/reading.rs`, `tests/e2e/src/**` (additions), `docs/plan/reports/M5-6-e2e-reading.md`.

## Acceptance
1. The tests compile and pass the lint of `scripts/gate fast`; against the real binary a test may fail only because a command is missing or because behaviour of this milestone is (`show` exists and has no `named` yet); the report lists which tests fail for which of the two. The tests land on `dev` with the packets that make them pass.
2. The report lists, numbered, each place where the specification allowed two readings and which one the test took.

## Out of scope
The forge commands, `why`, `export`, `stats`.
