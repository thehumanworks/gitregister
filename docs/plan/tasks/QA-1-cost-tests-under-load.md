# QA-1: the kernel's cost tests hold on a busy machine
Milestone: M1 (quality)    Agent: implementer    Depends on: none

## Goal
`cost::k4_replacement_takes_one_pass_after_sorting` compares two wall-clock times and fails on a busy machine (seen three times at a load of 40 to 75: 1 MiB in 104 ms, 8 MiB in 2.39 s, a factor of 23 against the bound of 16). A test that fails without a defect makes every gate worth less. After this packet the cost tests of the kernel pass at such a load and still fail for the defect they were written for.

## Requirements
- REQ-REDACT-001, REQ-VER-002 (K4: replacement is one pass after sorting), REQ-STORE-005, REQ-NFR-008 (a value over the limit is refused before it is written): the tests keep naming them.

## Design
Your choice, within these bounds:
- No product change, and no hook in the product for counting.
- A cost test must fail for the wrong complexity: show it for each changed test with a copy of the kernel in which the work is made quadratic (for K4) or the limit is checked after writing (for the refusals), outside the tree, and give the output.
- It must pass when the machine is busy: 30 runs in a row with a side load of twice as many busy processes as the machine has cores (`yes >/dev/null &`; stop them by their ids afterwards), all green.
- Ways that work: a wider gap between the sizes, so that the bound sits far from both the linear and the quadratic factor; several attempts of which one must meet the bound (noise only ever adds time); process CPU time where `std` can give it without `unsafe` (it cannot today). Not a way: a bound so loose that the quadratic copy passes, or skipping under load.
- The whole test binary `prop` should not take more than about 15 s on a quiet machine.

## Files
May change: `crates/kernel/tests/prop/cost.rs`, `docs/plan/reports/QA-1-cost-tests-under-load.md`
Must not change: `crates/kernel/src/**`, `verification/**`.

## Acceptance
1. The three demonstrations above, with numbers, in the report.
2. `scripts/gate fast` passes.
3. A list of every other test in the workspace that compares wall-clock times or waits a fixed time for another process (search `Instant`, `Duration`, `sleep` under `crates/*/tests` and `tests/e2e`), with one line each: what it waits for, and whether a busy machine can make it fail. Change none of them: other packets own those files.

## Out of scope
The tests in that list; the speed tests of `crates/cli/tests/speed`, which are meant to measure.
