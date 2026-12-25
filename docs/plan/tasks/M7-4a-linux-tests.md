# M7-4a-linux-tests: the tests pass on Linux, or each failure is a known fault with a fix
Milestone: M7 (brought forward)    Agent: implementer    Depends on: none

## Goal
The first full runs on Linux (2026-12-25) left a short list of failing tests. After this packet each of them either passes on Linux, because the product or the test was put right, or is written down as a fault of the product with a failing test and a fix. Nothing gets weaker on macOS.

## Requirements
- REQ-NFR-003: macOS and Linux, x86-64 and arm64.
- REQ-CAPTURE-008: a hook never fails or blocks a commit (the hook lines under each shell).

## Where to run
Linux is the owner's NixOS machine (x86-64, 8 cores, 13 GB, Nix's build sandbox on). You reach it only through `scripts/remote -- <command>` from your copy: it copies the tree there, runs the command in the dev shell's place (`scripts/remote -- nix develop -c cargo test ...`), and brings changed files back. One command at a time; it is the only Linux machine and nobody else may be using it, so no loops of whole-suite runs: run the single test or module you work on, and the whole suite once at the end (about 26 minutes). No `ssh`, no other way in. Everything else (editing, the gate before your report) is on this Mac as always.

## What failed (logs in `.work/_architect/beelink/` and `.work/_architect/modal/`, read them)
1. **`Text file busy` (os error 26) when a test starts a program it just wrote.** Seen in `tests/e2e/tests/hooks.rs` (`own_files_of_a_program_that_is_gone`, `a_configuration_of_a_program_that_is_gone`, `added_lines_of_a_program_that_is_gone`: `std::fs::copy` of the binary at about line 549, then the start) and in `fact_01_a_fetch_leaves_out_of_the_store_what_the_code_repository_has` (the start of a `git` that the harness wrote, `tests/e2e/src/transport.rs` about line 330, `tests/e2e/src/run.rs:176`). It comes and goes. On Linux a file that is open for writing in any process cannot be started, and a test thread that starts a child at that moment holds the descriptor in the child until its exec. Find every place where a test writes a file and starts it (all three harnesses), and make it safe in the harness, in one place for each harness. Say in the report whether the product itself ever writes a file and starts it at once (if so, that is a finding with a test).
2. **`install::by_hand::init_takes_its_lines_away_beside_a_call_that_was_added_by_hand`**: `fatal: cannot exec '.git/hooks/post-commit': No such file or directory`. The test writes a hook that begins with `#!/bin/bash`; NixOS has `/bin/sh` and `/usr/bin/env` and nothing else there. Look for every interpreter path that tests write, and decide for each what the test is about. Then the product: does anything that gitregister writes or runs name a path that a system may not have (`/bin/bash`, `/usr/bin/git`, `/usr/bin/env`)? ARCHITECTURE 5.9 says what the hook lines begin with; a deviation is a finding.
3. **Four tests of `crates/cli/tests/install/by_shells.rs` fail under zsh only** (`a_script_gets_its_whole_input_when_the_copy_breaks_off`, `a_script_runs_the_program_wherever_it_is_and_goes_on_without_it`, `the_command_of_an_agent_hands_on_what_the_agent_says`, `the_command_of_the_configuration_gets_the_arguments_that_are_appended`); sh, bash, dash and ksh pass there, and all five pass on macOS. The hook did not run the program at all (`left: []`). Find the cause: the zsh of the dev shell on Linux, a start-up file of NixOS (`/etc/zshenv`), an option, or our lines. The owner's word is that bash is the shell that counts on this machine, so this comes last; but if our lines are at fault under a zsh that people use, it is a fault of the product.
4. **`install::serial::hooks_are_changed_only_under_the_lock`** failed once (expected status 2 and no output from the command that waits, got "This repository has a register already."), in one of two runs. Find out whether the test depends on timing or the product lets a command through that should wait.
5. **Tests that wait for killed processes to be gone** (`processes::a_killed_program_leaves_no_git`, `held::a_test_that_panics_leaves_no_program_behind`, `killed::*`, `reader::a_killed_process_leaves_no_reader`, two of `by_shells`) failed in a container whose first process did not reap orphans, and passed once it did. Nothing to fix in the product. Make the tests say so in their failure message when they find a process that has ended and was not reaped (a zombie), instead of "waited for: every Git ends".
6. **`binary::git_answers_its_own_help_option_without_us`** (`crates/cli/tests/cli/binary.rs:197`, `assertion failed: !output.status.success()`) failed on Ubuntu 24.04 with the dev shell and passes on NixOS and macOS. That machine is gone. By reading: what does the test assume about `git <command> --help` (a man viewer that is or is not there), and can it be made independent of that?

## Files
May create or change: test code in `crates/*/tests/**`, `tests/e2e/**`; product code only where a finding shows a fault of the product, inside the crate it is in, with its test first. `docs/plan/reports/M7-4a-linux-tests.md`.
Must not change: the specification, `scripts/`, `flake.nix` (say what is missing).

## Acceptance
1. On Linux: `scripts/remote -- nix develop -c cargo test -q --workspace --no-fail-fast` after `cargo build --workspace` has no failure, or only failures that the report names with their cause; the whole-suite log is saved under `.work/_scratch/m74a/`.
2. On macOS: `scripts/gate fast` passes and the end-to-end package passes after `cargo build --workspace`.
3. No test expectation got weaker: each changed expectation is listed in the report with the reason.
4. For item 1: a test of the harness's own that would fail without the cure, or the reason why none can be written, and 20 runs on Linux of the three `hooks.rs` tests without a failure.
5. The report has one section for each of the six items: cause, what changed, evidence, and whether the product was at fault.

## Out of scope
`scripts/gate full` on Linux, Kani and mutation testing there, `nix flake check` there, arm64, the hand trial of the user guide (all M7-4). Performance.
