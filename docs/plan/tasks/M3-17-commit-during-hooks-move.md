# M3-17-commit-during-hooks-move: a commit that overlaps `init --hooks config` does not fail
Milestone: M3    Agent: implementer    Depends on: M3-14-commit-during-uninstall

## Goal
A `git commit` that runs while `init --hooks config` moves the hooks from own files to the configuration ends as it would without gitregister. Today that move deletes the hook files at once, and the report of M3-14 measured failed commits in 38 of 60 runs with new hook files and in 2 of 60 with files that had run before (Git 2.56.1, load 31 to 34).

## Requirements
- REQ-CAPTURE-008: a hook never fails or blocks a commit.
- REQ-INST-001: `init` installs the hooks in the way that fits the repository.

## Design
ARCHITECTURE 5.9, "A commit that overlaps `uninstall`", is the cure and is fixed: a copy without the executable bits is renamed over each hook file that is ours alone, all of them first; one wait of one second, once; then each file that is still as it was left is deleted. Use the code of M3-14 for it, do not write it a second time.
- Order for the move: all four hooks into the configuration first, then the files out with the one wait. Between the two a commit runs the hook once by the configuration and, while a file is still executable, once by the file; say in the report what the second run does (the queue takes an event twice or once) and add a test for it.
- A move that is interrupted leaves files without the bits beside the configuration: `doctor` and a second `init` must deal with that as after an interrupted `uninstall`. Tests for both.
- The other direction (configuration to files) and `init --hooks files` over hooks of somebody else: say in the report whether a commit can fail there, with numbers; fix only what this design covers and name the rest.
- `init` that changes nothing must not wait.

## Files
May create or change: `crates/cli/src/install.rs`, `crates/cli/src/install/**`, `crates/cli/src/init.rs`, their tests under `crates/cli/tests/cli/install/`, `tests/e2e/tests/commit_during_uninstall.rs` or a file beside it.
Must not change: the specification, `crates/host` (say what is missing instead).

## Acceptance
1. An end-to-end test runs commits in a loop while `init --hooks config` moves the hooks, with both Gits, like the test of M3-14 for `uninstall`: no failure other than the `Permission denied` window that 5.9 names, and that one within the bound the M3-14 test uses.
2. The numbers before and after, with the load of the machine, in the report (at least 60 runs each, new hook files and files that ran before).
3. `init` that changes nothing takes no second: a test that counts the waits.
4. Tests for the interrupted move (`doctor` names it, `init` finishes it).
5. `scripts/gate fast` passes; the end-to-end package passes after `cargo build --workspace`.

## Out of scope
The window that remains (5.9). Agent hooks. Linux numbers (M7-4).
