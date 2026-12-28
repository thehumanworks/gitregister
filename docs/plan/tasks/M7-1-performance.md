# M7-1-performance: the performance fixture and its report
Milestone: M7    Agent: implementer    Depends on: M3 closed (hooks, drain), M2-5c, M5-2

## Goal
`tests/perf` holds a program that builds the reference fixture and measures every number that REQ-NFR-004 and REQ-NFR-005 name, and `docs/perf/REPORT.md` holds the numbers of one run on a quiet machine with how they were taken. A number that misses its bound is a finding with its cause, not a changed bound.

## Requirements
- REQ-NFR-004: each Git hook returns within 20 ms (95th percentile, warm cache, on the reference fixture), uses no network and does not scan the repository; processing a commit afterwards stays within the bound PRODUCT.md gives.
- REQ-NFR-005: with a ledger of 100,000 links, `show` for one commit, recording a link, verifying 100 new ledger commits and the other operations PRODUCT.md lists stay within their bounds.

## Design
Fixed:
- `tests/perf` is a workspace member with a binary `perf` and no tests that the gate runs (a measurement is not a pass/fail test on a shared machine). `nix develop -c cargo run --release -p perf -- <command>`; commands `fixture <dir>`, `hooks`, `ledger`, `drain`, `report`.
- The fixture is made by the product's own commands and by plain Git, never by writing store objects by hand: a repository of 10,000 commits, a register of 100,000 links over 20,000 sessions, 200 of them with transcripts (1 MiB each, generated text with no secret shape), sha1 and sha256.
- Each measurement: 200 runs after 20 warm-up runs, the built release binary started as a process (the whole cost a user pays), wall time; reported as median, 95th percentile and maximum, with the count of Git processes of one run (the host can count them: use what M2-5c's tests use).
- Hooks are measured as Git runs them: the hook file `init` wrote, called with the arguments and input Git gives, with and without an agent's marker in the environment.
- The report states machine, OS, file system, Git version (both Gits of the dev shell), load average at start and end, and refuses to write `quiet: yes` when the load average is above 2.
- Pure helper code (statistics) has unit tests.

The implementer's choice: how the fixture is built fast (it may take minutes; it is cached in a directory the caller names), the layout of the report.

Added on 2026-12-25 (audit of M5-4): `resolve` with 100,000 linked commits that the clone does not have took 23 s in a release build (`sessions` on the same register 2.5 s; Git's `cat-file --batch-check` alone about 0.1 ms for each absent ID). Measure where the time goes and bound it.

## Files
May create or change: `tests/perf/**`, `Cargo.toml` (the member line), `docs/perf/REPORT.md`
Must not change: any product crate (a number that misses its bound goes into the report under "Needs a decision" with a profile, and becomes a packet), `scripts/**`, `flake.nix`

## Acceptance
1. `cargo run --release -p perf -- fixture <dir>` builds the fixture twice with the same counts (`status --json` of both agree).
2. `perf hooks`, `perf ledger` and `perf drain` print one line a measurement with median, p95, max and Git processes; `perf report` writes the Markdown table with every number REQ-NFR-004 and REQ-NFR-005 name, each beside its bound and `met` or `missed`.
3. The report in the repository comes from a run the report itself calls quiet, or says plainly that no quiet run was possible and gives the load.
4. `scripts/gate fast` passes; the gate does not run the measurements.

## After the first pass (2026-12-28)
The program and the fixture are landed. Owed: the run on a quiet machine, and the measurements of commands that landed since (`stats`, `export`, `purge`, `scan`, `why` with many sub-agents, `learn_all`), at the close of M7.

## Out of scope
Changing the product to meet a bound. Linux numbers (M7-4). A benchmark in CI.
