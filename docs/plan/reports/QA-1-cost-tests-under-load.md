# QA-1-cost-tests-under-load

Written down by the architect from the implementer's report (the agent returned it as a message).

STATUS: done. REQS: REQ-REDACT-001, REQ-VER-002, REQ-STORE-005, REQ-NFR-008 (named by the same three tests as before).

## What changed
Only `crates/kernel/tests/prop/cost.rs`; no product change; the three test names are the same.

- Smaller inputs: a run takes about 6 ms at most, so most runs end before the system interrupts them.
- Best of 10 runs for each work, taking turns, so a busy moment does not fall on one side only.
- K4 compares 1 KiB with 128 KiB (before: 1 MiB with 8 MiB). Bound: a factor under 1,536. Right code measured 119 to 156 under load; quadratic code 20,000 or more.
- The refusals use 256 Ki control characters (before: 4 Mi). Bound: a refusal is 16 times cheaper than writing (before: 8). Right code measured 663 or more; code that checks the limit after writing measured 1.0.

## Evidence (the agent's; macOS only)
Side load: 28 cores, 56 busy processes on top of the other agents' work, load average 110 to 135.

| Kernel and tests | Runs | Result |
|---|---|---|
| New tests, whole `prop` binary | 30 | 30 passed |
| Old tests, whole `prop` binary | 30 | 3 passed, 27 failed, all in the K4 test (factors 7 to 52 against the bound of 16) |

Broken copies of the kernel (outside the tree), under the same load:

| Copy | What is wrong | Caught by | Runs failed |
|---|---|---|---|
| `scan` | `replace`: every byte searches the merged spans from the start | K4 test | 3 of 3 (factor 41,000 to 42,500) |
| `shift` | `replace`: every span is spliced in and moves the rest | K4 test | 3 of 3 (factor 20,300 to 21,600) |
| `encode-late` | `encode_with` checks `max_bytes` after writing | `a_value_over_the_limit_is_not_written_first` | 30 of 30 |
| `string-late` | `Assembler::json_string` checks after writing | `a_json_string_over_the_limit_is_not_written_first` | 30 of 30 |

The whole `prop` binary took 0.92 s at most over the 30 loaded runs (up to 7.4 s before). `scripts/gate fast`: PASS.

## Known gaps
- Not measured on a quiet machine. Only macOS.
- In `encode-late` the test stops at the long text, so the long-key case was not shown to fail by itself.

## Other tests that depend on time (read from the code, not run under load)
A busy machine can make these fail:

| Test | How |
|---|---|
| `crates/host/src/files/tests.rs` `an_interrupted_request_for_a_lock_is_made_again…` | retries within 20 ms and asserts more than one request; one 20 ms pause gives one. The most fragile |
| `crates/cli/tests/cli/install/drained.rs` `deleting_the_data_waits_for_a_drain_at_work` | `uninstall` gives up if the drain needs more than about 9 s to end |
| same file, `deleting_the_data_is_final_while_drains_run` | `uninstall` gives up if the drains hold the lock for 10 s |
| `crates/cli/tests/install/main.rs` (every command of that binary) | 60 s for a command, 15 s for its processes; only at extreme load |
| `crates/host/tests/host/process.rs` `a_detached_process_has_no_streams…` | only after a stall of 20 s |
| `crates/host/tests/host/store.rs` `events_that_come_meanwhile…` | only after a stall of 5 s |
| `crates/core/tests/link/tool_commit.rs` `a_command_of_a_mebibyte…`, `crates/core/tests/sync/walk.rs` `a_chain_of_twenty_thousand…` | absolute bounds of 20 s and 60 s |

Tests that can pass without testing what they are for when the machine is slow: `drain/together.rs` `of_two_drains_one_does_the_work` (300 ms for the second drain to reach the lock), `install/drained.rs` `a_waiting_drain_does_not_bring…` (500 ms and 300 ms).
