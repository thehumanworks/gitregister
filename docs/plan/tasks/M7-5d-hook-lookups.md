# M7-5d-hook-lookups: one time limit for the lookups of an agent's hook
Milestone: M7    Agent: implementer    Depends on: M4-3 (on main), M7-5

## Goal
Item 24 of `docs/plan/tasks/M7-5-hardening.md` is closed (DECISIONS D100 point 7): a workspace path that Git never answers for no longer costs the agent the hook's whole timeout, nor the events of the other repositories.

## Requirements
- REQ-CAPTURE-008, REQ-NFR-004: a hook fails open and is fast. REQ-CAPTURE-010 and the scope `mixed` (ARCHITECTURE §5.3): what is not known to be inside counts as outside.

## Design
1. `record` (`crates/cli/src/hook/agent.rs`) looks up every directory that the input names before it writes the first event. All lookups of one hook call have one time limit together: 2 s, below the 5 s that `init` gives the hook. A lookup that is not finished then counts as one that failed: its directory is outside, the events of the repositories that were found are written with `outside`, and the child is stopped.
2. One slow path must not use up the time of the others. So the lookups must not wait for each other; a limit on how many run at once is fine when the input can name many. Order, `looked_at`, `return_to` and "the machine is where it looked last" behave as before.
3. The hard part is a dead network mount: a process that changes into such a directory sleeps where no signal reaches it. `Command::spawn` in std waits until the child has changed its directory and started the program, so `spawn` itself can hang, and `wait` after `kill` can too. Nothing on the way to the exit of the hook may wait for such a child or for a thread that has it: neither the hook, nor the drain that it starts, nor a file that is held open. Whatever else touches the directory (a canonical name, `metadata`) before or after the lookup is a way to hang as well: go through each step of the hook for a path that never answers, and say in the report what each does.
4. A child that can be stopped is stopped and none is left behind.
5. The same limit for the one lookup of the other agents' hooks and of Git's own hooks, when it comes for free with the function; if it does not, say why and leave them.
6. No new configuration key. The time is a constant beside the others; a test can give another one, as for `PATIENCE` in `real.rs`.
7. In passing: `a_program_that_lost_its_reader_has_failed_and_was_not_killed` (`crates/host/tests/host/process.rs`) fails 3 of 3 times when the test runner inherits an ignored SIGINT (a gate started as a shell job with `&`). Let the test set the signals of its own shells. The product does not change for this.

## Model
none: the lookups come before the first event is written, and the queue's protocol does not change. A directory that was not looked up in time takes the way of a failed lookup, which exists.

## Files
May create or change: `crates/host/src/{discover,process,real}.rs`, `crates/host/tests/**`, `crates/cli/src/hook.rs`, `crates/cli/src/hook/**`, `crates/cli/src/machine.rs`, `crates/cli/tests/**` for hooks, `tests/e2e/tests/*antigravity*`, `tests/e2e/tests/hooks*`, helpers in `tests/e2e/src/`.
Must not change: `crates/cli/src/{named,show,resolve,forge,drain,sync}*`, the queue, the format of an event.

## Acceptance
1. End to end, with a stand-in Git in front of the real one that sleeps for one directory: the event of the other repository is there, says `outside`, the hook ends with status 0 well within its limit, and no child of it is left. The test fails on the old code.
2. The same with the slow path named first, and with a directory that is named twice.
3. A hook whose lookups all answer writes exactly what it wrote before (existing tests), and starts no more runs of Git than before.
4. A test of the host for a program that ignores the polite signal and holds its output open through a child of its own.
5. The cost of a hook without a slow path does not grow: measure before and after (many runs, the minimum), and put both numbers in the report.
6. `scripts/gate fast`, and the end-to-end targets of the hooks and of Antigravity.

## Out of scope
Item 27 (a drain between two events of one call), the lookups of `import` and `drain`.
