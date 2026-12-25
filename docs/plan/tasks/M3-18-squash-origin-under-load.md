# M3-18-squash-origin-under-load: why a squash sometimes has one of its two origins
Milestone: M3    Agent: implementer    Depends on: M3-15-unreached-commit-waits

## Goal
The test `install::squashed::a_commit_that_was_amended_before_a_squash_is_decided` (`crates/cli/tests/cli/install/squashed.rs:138`) failed three times on a busy machine, in the runs of two agents on 2026-12-25 (bases without M3-15), and passed alone each time after. The last time the squash had one of its two origins. After this packet the cause is known: either the product loses an origin when its drains run late or at the same time, and that is fixed with a test that fails without the fix whatever the load, or the test alone depends on timing, and it no longer does.

## Requirements
- REQ-LINEAGE-001: links follow a commit through amend, rebase and squash.
- REQ-LINK-008: a commit that several commits were squashed into has each of them as origin.

## What is known
- The test: two commits wait for their transcript; a person amends the first in a detached HEAD, cherry-picks the second onto it, the agent squashes the two; nothing reaches the old commits any more; `tells_all_but(&world, 1)`; expected `origins("HEAD")` = both new commits.
- Failures: once in the sync implementer's run of round 2, twice in the runs of the M3-14 implementer (gate and e2e at once on a machine with a load of 20 to 60). Never alone, never in the gate by itself.
- The drains of the hooks run in the background and under one lock; the rules for a commit that nothing reaches (ARCHITECTURE 5.1, the 60 seconds of M3-15) and for the temporary commits of a squash (5.4, M3-12) meet in this case.

## Design
Yours. First reproduce it: the test in a loop under load that you make (other test programs at once, or a drain that is held back at each of its steps by the test machine: prefer the second, it gives the order that fails). Find the order of events in which an origin is lost, and say it in the report as a list of steps. Then decide by the specification whether the product is right in that order.
- The product is wrong: a test that gives exactly that order (no sleeping, no load), failing before the fix; then the fix, inside `crates/core/src/drain/**` or `crates/cli/src/drain/**`.
- The test is wrong (it reads the result before the last drain has ended, or expects an order that nothing promises): make it wait for what it means, without a longer sleep and without a weaker expectation.
If the order needs a decision that the specification does not make, stop and report.

## Files
May create or change: `crates/core/src/drain/**`, `crates/cli/src/drain/**`, their tests, `crates/cli/tests/cli/install/**`, `tests/e2e/tests/**` for new tests, `docs/plan/reports/M3-18-squash-origin-under-load.md`.
Must not change: the hooks' order or what they write; `docs/spec/**`, `scripts/**`.

## Acceptance
1. The report names the order of events that loses the origin, with the evidence (a log of the loop that failed, by counts and names, no transcript text).
2. A test that fails before the change and does not depend on load or time.
3. The loop that failed before (same load, at least 200 runs, both Gits) has no failure after.
4. No expectation got weaker; each changed one is listed with its reason.
5. `scripts/gate fast`; the end-to-end package after `cargo build --workspace`; for a change in `core`, mutants of the changed lines.

## Out of scope
The known limits of M3-15 (M7-5 items 30, 31). Other tests that fail under load: name them in the report.
