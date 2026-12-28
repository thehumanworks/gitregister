PACKET: M7-4b-sandbox-tests
STATUS: done
REQS: REQ-TOOL-002, REQ-NFR-003 (the build itself); REQ-NFR-001 and REQ-STORE-003 (two assertions about a Git that repeats a question)

`nix build` and `nix flake check` pass on x86_64 Linux with the Nix sandbox on. The copy is `/home/user/gitregister/.work/m42e`; nothing is committed and there is no new file but this one.

One fault in the product was found on the way and corrected, with the architect's leave: see "The product fault".

## What changed
- `crates/cli/tests/cli/install/mod.rs`: `for_bash`, the first line of a hook that is run: `#!/usr/bin/env bash`, or the path of the `bash` on `PATH` where `/usr/bin/env` does not exist.
- `crates/cli/tests/cli/install/by_hand.rs`, `somebody.rs`: use it.
- `crates/cli/tests/cli/hook/message.rs`: the half with `core.sharedRepository` first asks whether a directory can get the set-group-ID bit. Only "permission denied", or a bit that is not there afterwards, leaves the half out; any other error fails the test.
- `crates/host/tests/support/running.rs`: `kill`, the one command that sends a signal, for a shell with or without `--`; `signal` uses it.
- `crates/cli/tests/install/main.rs`, `crates/cli/tests/cli/repair.rs`, `crates/host/tests/host/child.rs`: use it in place of a `kill … --` of their own.
- `crates/host/tests/host/process.rs`: the script of a detached process asks for its group in both ways.
- `crates/host/tests/host/discover.rs`: the made-up Git prints with `printf --`; one more case for `discover`.
- `crates/host/src/discover.rs`: the check of the first answer, in both readers.

The packet lists `crates/cli/tests/**` and `tests/e2e/**` only. The architect allowed `crates/*/tests/**` and the one check in `crates/host/src/discover.rs` while the work went on.

## Why `held` failed: not a missing `kill`
With `procps` in the check inputs the test still failed. `/bin/sh` in the sandbox is busybox, whose `kill` is built in and takes `--` for a process number: it sends the signal, says "invalid number '--'" and ends with 1. So `signal` always said that there is no such process, and `wait_for_end` and `wait_until_gone` waited for nothing there.

Failures of the same kind that the packet does not name, because the build had stopped before the `host` tests:
- `process::a_detached_process_has_no_streams_and_a_group_of_its_own`
- `store::a_creator_that_is_killed_leaves_a_whole_store_or_none`

`procps` is not what made `held` pass. Whether another test needs it in the build was not tried.

## The product fault
A Git that does not know `--path-format=absolute` repeats it as the first line of its answer. `read_answer_for_hook` and `read_answer` then took each line for the answer to another question and said `UnsupportedPath` ("Move the repository to another path"). Now a first line that is neither `true` nor `false` is `GitFailed`.
- The hook reader is reached by a Git older than the option, because a hook does not ask for the version. `discover` refuses a Git below 2.34 before it asks, so there the case needs a program that states a wrong version.
- The test for it, `discover::a_hook_tells_a_bad_worktree_from_a_bad_repository`, had never tried it: `printf '--path…'` is an invalid option in dash and bash, so the made-up Git printed nothing and only failed. busybox prints the text, which showed the fault.
- With `printf --` and without the check, both tests were red in the ordinary dev shell: `Err(UnsupportedPath { directory: "/" })`, and the same from `discover`.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`)
- `nix build --option sandbox true --option sandbox-fallback false`: exit 0, 39 minutes, 3,385 tests passed, 0 failed, 0 ignored, in 129 test programs.
- `nix flake check` with the same options: exit 0, "all checks passed!", its gate `RESULT: PASS`. It checked x86_64-linux only.
- Both ran without the `setpriv` prefix, as the architect allowed: under it Nix as root cannot write into the build directory of a `nixbld` user. The builder ran as `nixbld1`, and eleven tests of files without rights were looked up in the log of `nix build` and passed, for example `init::a_directory_that_cannot_be_written_is_named` and `lock::a_lock_in_a_directory_that_may_not_be_read_is_an_error`.
- dev shell: the four tests of the packet pass. That the halves still run there was shown by breaking them (below).
- With busybox as `/bin/sh` and no `/usr/bin/env`, in a mount namespace of its own: `install` 15, `host` 150, and 25 chosen tests of `cli` pass; before the change three of `host` and `held` failed there.
- tests added: none with a new name; a case in `discover::a_missing_old_or_unknown_git_is_an_error_each`.
- mutation check, each put back:
  - `kill` with `--` in both branches: `held::a_test_that_panics_leaves_no_program_behind` fails under busybox.
  - without the check of the first line: the two `discover` tests above fail, one for each reader.
  - `for_bash` gives `#!/usr/bin/env no-such-bash`: both hook tests fail in the dev shell, so they use that line there.
  - the last assertion of `the_message_file_keeps_its_mode` turned round: it fails in the dev shell, so the second half runs there.

## Not done / known gaps
- macOS was not tried. Its shell gets the same `kill -s … -- …` as before, after one `kill -s 0 -- $$`.
- In the sandbox the second half of `the_message_file_keeps_its_mode` does not run, as the packet says, and the test does not say so in its output.
- The end-to-end tests ran inside `nix build` only, not again in the dev shell with the old Git.

## Needs a decision
none

## Out-of-scope observations
- Product code and busybox: no file in `crates/*/src` sends a signal or asks for a process through a shell. `crates/host/src/process.rs:86`, `reader.rs:191` and `forge.rs:469` end their own child through the standard library. The shell text of `init` (`crates/core/src/install/shell.rs:61-140`) passed the `install` tests with busybox as `/bin/sh`, but `mktemp`, `tee`, `mkfifo` and `rm` came from coreutils there; busybox's own were not tried.
- `docs/plan/CLOUD.md:9` still says to put the prefix in front of `nix build` and `nix flake check`. As root without a Nix daemon both fail with it at once.
- `/etc/nix/nix.conf` here has `sandbox-fallback = true`: a build whose sandbox cannot be made goes on without one and does not fail. A check that means the sandbox should pass `--option sandbox-fallback false`.
- At about 05:10 UTC the kernel ended a `cbmc` that held 8.3 GB (process 7102), for lack of memory. It is not mine; a Kani run beside this work may have lost a harness.
- A failed first try left the empty directory `/nix/var/nix/builds/nix-4822-903326123`; the architect said to leave it.
