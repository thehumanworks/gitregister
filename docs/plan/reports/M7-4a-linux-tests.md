PACKET: M7-4a-linux-tests
STATUS: done
REQS: REQ-NFR-003, REQ-CAPTURE-008 (existing tests, which now hold on Linux too; no requirement is new)

## What changed
Only test code. No product code changed, because none of the six items was a fault of the product.

- `crates/host/tests/support/mod.rs`: `put_program`, the one way in which the tests of `host` and `cli` write something that is started.
- `crates/host/tests/support/running.rs`: `not_reaped` (words about zombies) and `wait_until_gone`.
- `crates/host/tests/host/process.rs`: two tests of the harness itself.
- `crates/host/tests/host/{git,main}.rs`, `store/{killed,reader,writers}.rs`, `transport/main.rs`; `crates/cli/tests/cli/{doctor,processes,held}.rs`, `fetch/{words,held_back}.rs`, `hook/mod.rs`, `install/{mod,squashed}.rs`; `crates/cli/tests/install/main.rs`; `crates/cli/tests/speed/installed.rs`: they use these.
- `crates/cli/tests/cli/main.rs`, `install/serial.rs`: item 4. `install/by_hand.rs`: item 2. `binary.rs`: item 6. `crates/cli/tests/install/main.rs`: item 3.
- `tests/e2e/src/program.rs` (new), `src/lib.rs`, `src/transport.rs`, `tests/{hooks,concurrency,commands,footprint,harness}.rs`: `put_program` and `copy_program` for the end-to-end tests, and their own test.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, macOS)
- macOS, end to end: `cargo build --workspace`, then `cargo test -p e2e`: every test passed.
- Linux (NixOS, x86-64), whole suite once: `cargo build --workspace && cargo test -q --workspace --no-fail-fast`: status 0, 2,662 passed, 0 failed. Log: `.work/_scratch/m74a/linux-all.log`.
- tests added: `process::a_program_that_was_just_put_can_be_started`, `process::a_process_that_only_waits_for_its_parent_is_named` (host), `a_program_that_was_just_written_can_be_started` (e2e, `harness.rs`); `install::serial::a_lock_that_cannot_be_had_ends_the_command` has one more check.
- mutation check: under each item.

### 1. `Text file busy`
- Cause: as the packet says. The test process wrote the file itself. A child that another test thread was starting had a copy of the open descriptor until its `exec`, and Linux does not start a file that is open for writing.
- Changed: a second process (`/bin/sh`, `cat`) writes the file, so the test process never has it open. Many places did this already, each with its own copy of the shell line. Now there is one function for `host` and `cli` and one for `e2e`. Places that were not safe before: `host/git.rs` (two), `fetch/words.rs`, `fetch/held_back.rs`, `install/squashed.rs`, `speed/installed.rs`; in `e2e` the script writer of `transport.rs`, `hooks.rs` (scripts and the copy of the binary), `concurrency.rs`, `footprint.rs` (two), `commands.rs`. Scripts that a test hands to a shell as an argument (`by_shells.rs`) are only read, and stay as they were.
- Evidence: with the function broken on purpose (`std::fs::write` in the test process) both harness tests failed on Linux in 5 of 5 runs each with `Text file busy (os error 26)`. With the cure each passed 3 of 3 and again in the whole suite. The three tests of `hooks.rs`: 20 runs on Linux, no failure; the whole of `hooks.rs`: 5 more, no failure. On macOS the two tests cannot fail for this reason.
- Product at fault: no. By reading: the only files that it writes and that are started are hooks. It writes them to a temporary file, closes it and renames it. It starts programs from its main thread only (its other threads feed and read pipes), so no child of its own can hold the descriptor. No test was added for that.

### 2. Interpreter paths
- Cause: the test wrote `#!/bin/bash`, which NixOS does not have, and Git ran the hook.
- Changed: `by_hand.rs` writes `#!/usr/bin/env bash`. What the test is about is a hook of somebody that has its own first line, and it still is.
- The others: `#!/bin/sh` everywhere else that something is run. `somebody.rs` has `#!/bin/bash` in `uninstall_leaves_what_was_added_since`, `asked.rs` has `#!/usr/bin/perl`, several have `#!/usr/bin/env python3`: these hooks are read and never run, so they stay. `#!/usr/bin/env bash` in `somebody.rs` runs, and passes on NixOS. The tables in `core/tests/install` are text.
- Evidence: the test failed in both NixOS logs and passes there now.
- Product at fault: no. The one interpreter that it writes is `#!/bin/sh`, as ARCHITECTURE 5.9 says. It starts `git`, `git-register` and `gitregister` by name, and its shell text finds `tee`, `mktemp`, `mkfifo` and `rm` on `PATH`. The other fixed paths that it uses are `/dev/null`, and `/tmp` in the lines of `post-rewrite` when `TMPDIR` is not set (without a place for the file the script keeps its input, which has a test).

### 3. zsh
- Cause: a start-up file of the system. The `zsh` of nixpkgs reads its own `/etc/zshenv` in every shell, also with `-f`. On NixOS, when `__NIXOS_SET_ENVIRONMENT_DONE` is not set, that sets the whole environment of the system, `PATH` included. The tests start each shell with an empty environment and a `PATH` of their own, so in `zsh` that `PATH` was replaced: the stand-in for `gitregister` was not found, and neither was the stand-in for `tee`. The tests that name the program by its path passed, which fits.
- Seen on the machine: `env -i PATH=/one:/two zsh -c 'echo $PATH'` prints the `PATH` of the system, also with `-f`; with `__NIXOS_SET_ENVIRONMENT_DONE=1` it prints `/one:/two`.
- Changed: `bare` in `crates/cli/tests/install/main.rs` sets that variable, as a session on NixOS has it. No expectation changed.
- Evidence: 15 of 15 on Linux; without the line the same four fail again.
- Product at fault: no. In a session the variable is inherited and `PATH` stays. Without it the hook gets the `PATH` of the system, and our lines then look there, as they should.

### 4. `hooks_are_changed_only_under_the_lock`
- Cause: the test depends on timing. The product let nothing through: it waited its ten seconds, ended with status 2 and "another gitregister command is running; try again", and changed nothing. The harness runs such a command again (`in_the_end`), but first it checked that the refused command had printed nothing. `init` prints the three lines about the store before it waits, so for `init` that check was wrong.
- Changed: `in_the_end` accepts no output, or exactly these three lines ("This repository has a register already.", path, object format). Any word about a hook still fails.
- Evidence: `a_lock_that_cannot_be_had_ends_the_command` now hands its refused `init` to `in_the_end`. Before the change it failed on macOS, every time, with the same message as on Linux.
- Not known: what held the machine up for more than ten seconds in that run. The test normally lets go after 2.3 seconds, and after 3.0 with the whole `install` module running (measured on Linux). It reads its world twice in that time, with a 152 MB debug binary in it, so a busy disk is my guess.
- Product at fault: no.

### 5. Processes that nobody reaped
- Cause: the first process of that container did not take the status of orphans, so killed programs stayed as zombies, for which `kill -0` succeeds.
- Changed: when such a test fails, its message now ends like this: "; process 12 has ended and is a zombie, because its parent, process 1, did not take its status (when the parent is process 1 of a container, start the container with one that does: `docker run --init`)". It is in `processes`, `held`, `killed`, `reader` and the runner of `by_shells`. A zombie still fails the test.
- Evidence: `a_process_that_only_waits_for_its_parent_is_named` makes a zombie and asks for the words (on Linux; elsewhere it checks that there are none, because they come from `/proc`). With the state `Z` changed to `X` it fails on Linux. Not tried: a container whose first process does not reap.
- Product at fault: no.

### 6. `git register --help`
- Cause: Git answers with `man git-register` and ends with the status of `man`. The test assumed that `man` is missing or fails for a page that does not exist. A `man` that ends with 0 gives exactly the failure of the Ubuntu log. The minimal images of Ubuntu have such a stand-in for `man` as far as I remember; that machine is gone, so I could not look.
- Changed: the test puts its own `man` first on `PATH`, which says what it was asked for and ends with 16. The test now expects that Git asked it for `git-register`, and nothing else on standard output. That is more than before (no "Usage: git register").
- Evidence: passes on macOS and NixOS. With 0 in place of 16 it fails with the assertion of the Ubuntu log.
- Product at fault: no.

### Changed expectations
| Test | Before | Now | Reason |
|---|---|---|---|
| `in_the_end` (harness of `cli`) | a refused command printed nothing | nothing, or exactly the three lines of `init` about a store that is there | the old one was never true for `init` (item 4) |
| `git_answers_its_own_help_option_without_us` | output without "Usage: git register" | output is exactly `asked for git-register` | stricter, and independent of the machine |
| `init_takes_its_lines_away_beside_a_call_that_was_added_by_hand` | hook begins with `#!/bin/bash` | `#!/usr/bin/env bash` | the test's own input; what is checked is the same |

Two helpers no longer look at the mode after writing (`transport/main.rs`, `processes.rs`): the shared function sets the mode by `chmod` and fails when that fails.

## Not done / known gaps
None of the packet. Two causes are not proved: what delayed the run in item 4, and which `man` the Ubuntu machine had (item 6).

## Needs a decision
None.

## Out-of-scope observations
- `ps` is not in the dev shell. `tests/e2e/tests/monitor.rs` uses it, and on NixOS it comes from the system. `pkgs.procps` in `flake.nix` would close that.
- The comment at `run_and_repeat_input` in `crates/core/src/install/shell.rs` says of opening a named pipe for both ends "macOS is tested here; Linux in milestone M7". It is tested on Linux now.
- The debug binary has 152 MB on Linux, and each `World` of the `cli` tests copies it. That is much of what these tests write to the disk.

## Join
On `339d74b` (dev with M3-15, then M3-16, M3-11, M3-14). The numbers above are of the tree before it; those here are of the joined tree.

### Conflicts
Ten files, twelve places, all of the same kind: M3-16 had put `.envs([ceiling()])` on a shell that writes a script, and this packet had replaced that shell by `put_program`. Each place now calls `put_program`, and the one shell in `put_program` has the ceiling. So has the one in `tests/e2e/src/program.rs`. The other lines of M3-16 are as they were. Its table of places names some shells that are gone now.

The tests that this packet added start programs too, so they have the ceiling as well: `host/process.rs` (two places) and `e2e/tests/harness.rs`. I searched the three harnesses for each `Command::new` without `ceiling()` in the lines after it: none is left.

### Tests that came with the other packets
| File | Writes something that is started? | Changed |
|---|---|---|
| `e2e/tests/hooks.rs`, `a_hook_that_outlives_the_deletion_leaves_nothing` | yes: a copy of the binary, then a stand-in for it | `copy_program`, `put_program` |
| `cli/install/passed_by.rs` | no: hooks written there are only read, or handed to `/bin/sh` as an argument. That shell was started without the ceiling | `ceiling()` added |
| `cli/install/amended.rs` | yes, through `World::put` | nothing: that is `put_program` now |
| `cli/went.rs`, `went/sharing.rs`, `host/deleted.rs`, `cli/init.rs`, `cli/install/drained.rs`, the three `apart.rs`, `support/outer.rs` | no | nothing |
| `e2e/tests/commit_during_uninstall.rs` | no: `init` writes the hooks, in its own process | nothing |

None of them has an interpreter path that NixOS lacks: only `/bin/sh`.

### Comment
`crates/core/src/install/shell.rs`, at `run_and_repeat_input`: it says now that the tests of `cli` run on Linux and macOS. This is the only change outside of tests. `ps` is left to the architect.

### Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, macOS, 22 minutes at a load of 30 to 40).
- Linux (NixOS), whole suite once, `cargo build --workspace && cargo test -q --workspace --no-fail-fast`: status 0, 112 test programs, 2,752 passed, 0 failed, 0 ignored. Log: `.work/_scratch/m74a/linux-all-joined.log`.
- `commit_during_uninstall` on Linux: 1 of 12 runs had a commit in the window that only Git can close, with each of the two Gits, for `uninstall --delete-data`. The test allows 3.
- macOS, end to end: 238 passed, 1 failed, so the whole run was not green. `own_files_of_a_program_that_is_gone` (`hooks.rs`) failed on its time limit only: 31.0 s with the hooks, 2.5 s without, and the limit was 27.5 s. The output comparison before it had passed. Load about 30, from other work. Repeated once alone: passed in 3.2 s, at the same load. Logs: `mac-e2e-joined.log`, `mac-e2e-joined-repeat.log`. The time is of Git with the hooks that `init` wrote; no function of this packet runs in it.
- mutation check: not repeated for the join, which adds no new check. By reading, not tried: no test would fail without the ceiling in `put_program`, because that shell starts no Git.
