# M4-2e-broken-pipe: a Git that loses its remote helper has failed, it was not killed
Milestone: M4    Agent: implementer    Depends on: M4-2d

## Goal
When the program that Git talks to at a remote ends early, Git itself is ended by SIGPIPE (signal 13) in some runs and exits with 128 in the others. The user gets the same answer in both: the remote gave no answer, with Git's words and what to do. Today the first case says `"git" was ended by signal 13. Run the command again.`

Found on Linux on 2026-12-28: `transport::fetch::a_remote_that_gives_no_answer_says_why` fails in 11 of 60 runs on `main` with `Host(Killed { program: "git", signal: 13 })` (in its case `asks::x`, and maybe in others).

## Requirements
- REQ-SYNC-009, REQ-NFR-009: that a remote gives no answer is a result of its own.
- REQ-INST-005: errors say what to do next.

## Design
Fixed: the change is in the one place where the host waits for a program that it converses with (`converse` in `crates/host/src/process.rs`): an end by SIGPIPE is an `Ended` with the status 141 (as a shell reports it) and with what the program wrote to its standard error. Every other signal stays `HostError::Killed`. Our own side never causes a SIGPIPE there: it reads the output to its end or gives up with `OutputTooLarge` before it looks at the status.
Look at every caller that tells statuses apart (0, 1, 128, 129) and say in the report that 141 falls to the side of "failed" in each. `reader.rs` and `forge.rs` have the same `match`: say whether the same can happen there, and change it only if a test shows it.

## Model
none: no step or state of a protocol changes; a failed command stays a failed command.

## Files
May create or change: `crates/host/src/process.rs`; `crates/host/src/{reader,forge}.rs` under the condition above; tests of `crates/host`.
Must not change: the expectations of `a_remote_that_gives_no_answer_says_why`.

## Acceptance
1. A host test, without chance: a stand-in program that writes a line to its standard error and then ends itself with SIGPIPE gives a failed end with status 141 and that line; one that ends itself with SIGTERM still gives `Killed`.
2. `a_remote_that_gives_no_answer_says_why` passes 200 runs in a row.
3. `scripts/gate fast` passes.

## Out of scope
Trying again. Other signals.
