# M7-7-capture-speed: a large transcript is captured within its bound, and the ledger is read faster
Milestone: M7    Agent: implementer    Depends on: M7-1

## Goal
The capture of a 30 MiB transcript, by `import` and by a drain, stays under the 2 s of REQ-NFR-004 on the reference fixture, and what reads the whole ledger (100,000 links) takes at most half of today's time, with nothing else changed: the same bytes in the store, the same findings, the same output.

## Requirements
REQ-NFR-004, REQ-NFR-005. Must hold unchanged: REQ-REDACT-001 to 005, REQ-STORE-002, REQ-STORE-005, REQ-LEDGER-001.

## Design
Measure first (`tests/perf`, `docs/plan/reports/M7-1-performance.md` findings 1 to 3); a profile decides, not a guess. Known:
1. `git fast-import` compresses a pack at Git's default level and Git unpacks it again: `-c pack.compression=1` on that command line (about 1.7 s of 4.4). The exact command in ARCHITECTURE §7.1 changes with it: give the sentence.
2. The search for secrets takes 1.1 s for 30 MiB. `docs/spec/DETECTORS.md` is the contract and does not change. Look for work done more than once (each detector walking the whole text, copies, a check for each byte that one pass can make for all). A property test compares the old search with the new one on generated and on real-shaped texts: keep the old one as the test's reference if it is small, else compare with recorded results.
3. What else a capture does with the text (reading, JSON, hashing, copies): the profile says.
4. Reading a ledger of 100,000 links: Git needs 0.8 s of the 2.4 to 2.9 s. The rest is ours: parsing, checks, maps. Validation is not left out.
No new thread or cache without a measurement that shows its need, no `unsafe`, no dependency. A change in the kernel keeps its contracts: the Kani harnesses that cover a changed function run again (`scripts/qa/kani.sh --harness <name>`).

## Model
none: no step, order or state of a protocol changes.

## Files
May create or change: `crates/kernel/src/**`, `crates/core/src/{detect,json,ledger}*/**` and what the profile names in core, `crates/host/src/store_io/**` (the `fast-import` call and the reading of objects only), `tests/perf/**`, tests of these crates.
Must not change: formats, `docs/**` but the report, `crates/cli/src/{sync,drain,repair}/**` (other pieces are at work there).

## Acceptance
1. `perf drain` and `perf ledger` before and after, on one machine in turns, in the report: the bound of 2 s is met with the machine otherwise idle, or the report says what is left and why.
2. The property test of point 2 (at least 100,000 cases once by hand), and every reference vector unchanged.
3. Memory does not grow by more than a tenth.
4. `scripts/gate fast` passes, and the end-to-end package.

## Out of scope
`sync` (M7-8). A link before the capture. Packing by size (M3-23).

## Second pass (2026-12-28)
By an agent with a fresh context, from the committed first pass (DECISIONS D98). `crates/host/src/reader.rs` and its tests are in the list of files now; the patch at the end of the first report is approved in its idea: inside a large answer the reader lets the pipe fill before it reads, never in a small one, never without a bound, and never after Git has ended or failed. `verification/mutants-accepted.txt` stays as it is.

## Remaining capture costs (31 December)

The [full-size Linux trial](../reports/verification-integration.md#an-open-session-in-the-drain-fixture)
missed the 2 s limit for both capture paths. In addition to the files
above, the measured work includes the Claude reader in
`crates/adapters/src`, its tests and its caller
`crates/cli/src/import/read.rs`. Looking up a session ID alone built a
complete index of calls and replies. Check the result and every error
against the existing reader, including line limits, sub-agents,
compressed input and the other formats. Keep the complete index when
it supplies evidence. Preserve the detector and provider contracts.

Measure how much Git spends unpacking and compressing the same objects
again. Check the two supported Git versions, store contents, repeat
captures, interrupted writes, disk and memory costs. Preserve D102,
the existing object and ref sequence, the complete input to Git and
the checks before every write. Any change to Git arguments belongs in
§5.1 of the architecture with a command test. The timing limits and
the scope exclusions above still apply.
