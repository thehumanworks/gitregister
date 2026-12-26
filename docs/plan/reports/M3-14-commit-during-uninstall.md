PACKET: M3-14-commit-during-uninstall
STATUS: done
REQS: REQ-CAPTURE-008, REQ-INST-001, REQ-INST-003, REQ-INST-004, REQ-SYNC-002

A commit that overlaps `uninstall` no longer fails, except in one short window that only Git can close. With commits one after the other, a commit failed in 2 of 640 runs after the change. Before it, that was 234 of 240 runs with new hook files and 37 of 400 with hook files that had run before.

Acceptance 6 (`sync`) is left out as decided.

## The cause

A commit fails only when the *name* of the hook file goes. Git looks for the file, starts it, and then the shell opens it by its path. A replacement by rename never failed a commit in the earlier trials (0 of 120).

| When the name goes | What Git says | Which Git |
|---|---|---|
| After Git found the file, before it starts it | `cannot exec` (2.56.1) or `cannot run` (2.34.8), "No such file or directory" | both |
| While macOS looks at a file that is started for the first time | "died of signal 9" | both |
| After the shell was started, before it opens the script | `/bin/sh: …: No such file or directory` | both |

Only `prepare-commit-msg` stops a commit. `post-commit` fails in the same three ways, but Git only prints it.

**What shows the first-run check of macOS** (`first.py`, load 26):

| Script | Time to run (median, most) | Its name goes 0 to 60 ms after the start, 150 times |
|---|---|---|
| new file, started directly | 153 ms, 403 ms | signal 9 in 150 |
| the same file, second start | 8 ms, 23 ms | signal 9 in 0, "No such file" in 30 |
| new file, as `/bin/sh FILE` | 8 ms, 27 ms | signal 9 in 0, "No such file" in 25 |

- So the check belongs to the first direct start of a file. A file that has run once is safe from signal 9, and not from the other two.
- Which part of macOS does it is not shown: the system log has no line with these paths.
- It is about macOS. Nothing ran on Linux, where I expect the other two only.

## The cure

1. `uninstall` puts a copy that is not executable in the place of each hook file that is ours alone, all four at once, by rename. Git then passes them by.
2. It waits one second, once.
3. It deletes the files, each only if it is still as step 1 left it. A line that somebody added, or an `init` that made it executable again, stays and is reported.

- **Why a copy by rename and not a change of the permission bits:** the host has this operation already, and it checks the content. After one second both are as good (table below).
- **Why one second:** signal 9 and "No such file" still came at 0.25 seconds. At 0.5 and 1 second there were none. The longest first start was 0.4 seconds, so half a second leaves little room on a busy machine.
- **A stand-in content first does not help.** The change from "Git finds it" to "Git passes it by" has the same window whatever the file holds, and the stand-in is a new file that macOS looks at again. Its 0 failures in my trials say little: those commits began before the stand-in, so none met its deletion.
- Nobody waits when no file is deleted: hooks in the configuration, or our lines in somebody's hooks.
- When there is no room for the copy, the file itself loses the bits (see "The three findings of the audit"). When neither works, the file is not deleted, and the step says why.
- On a file system without permission bits the wait does not help, and the files are deleted all the same.

**What a commit prints during the second**, for each of the two hooks that a commit runs, with status 0:

```
hint: The '.git/hooks/prepare-commit-msg' hook was ignored because it's not set as executable.
hint: You can disable this warning with `git config set advice.ignoredHook false`.
```

It cannot be avoided without touching the user's settings. Git prints it whenever the file is there without the bits, and the shell of an earlier Git needs the file to be there. The two ways around it are `advice.ignoredHook` and a `core.hooksPath` that points to an empty directory for that second. Both are settings, and an interrupted `uninstall` would leave them behind.

## What remains

Git finds an executable file, and the file is not executable when Git starts it: `cannot exec '.git/hooks/prepare-commit-msg': Permission denied`, status 1. Every way of making Git stop finding a file has this window.

**The bits go at a random moment of one commit, wait of one second** (load 20 to 41):

| | Git 2.56.1 | Git 2.34.8 |
|---|---|---|
| copy by rename, new files | 17 of 1,200 | 8 of 1,200 |
| copy by rename, files that ran before | 1 of 200 | 5 of 200 |
| change of the bits, new files | 0 of 200 | 6 of 200 |
| change of the bits, files that ran before | 6 of 200 | 9 of 200 |

All of these are "Permission denied". No other failure came after one second.

**The real command, commits one after the other** (runs with a failed commit, load 19 to 30):

| | Git 2.56.1 before | after | Git 2.34.8 before | after |
|---|---|---|---|---|
| `uninstall`, new hook files | 54 of 60 | 0 of 60 | 60 of 60 | 0 of 60 |
| `uninstall --delete-data`, new hook files | 60 of 60 | 0 of 60 | 60 of 60 | 0 of 60 |
| `uninstall`, hook files that ran before | 26 of 200 | 2 of 200 | 11 of 200 | 0 of 200 |
| `uninstall`, lines in somebody's hooks | 0 of 60 | 0 of 60 | 0 of 60 | 0 of 60 |
| `uninstall`, hooks in the configuration | 0 of 60 | 0 of 60 | not run by it | not run by it |
| no `uninstall` | 0 of 60 | | 0 of 60 | |

The machine was never quieter than load 19, so no number was repeated on a quiet one.

For the known limit in §5.9 I suggest: "A commit that found a hook in the instant in which `uninstall` makes it not executable fails with 'Permission denied' (31 of 2,800 commits during which `uninstall` did that, both Gits); running it again works. A Git that needs more than a second from finding a hook to running it can fail as before."

## What changed

- `crates/cli/src/install/git_hooks/directory.rs`: `pass_by` makes the files not executable; `take` deletes what it left.
- `crates/cli/src/install/git_hooks.rs`: `uninstall` does that for all files, waits once, then removes.
- `crates/cli/src/install.rs`: `delete` also compares the permission bits.
- `crates/cli/src/init.rs` (acceptance 5): `init` over what is left of a deleted register names `uninstall --delete-data`, status 2, and changes nothing. `--dry-run` says the same.
- `crates/cli/src/lib.rs`, `crates/cli/src/share.rs` (items 7 and 8): `share <remote> none` says "stopped", status 0, also when the register goes meanwhile. `share` with a level looks for the register before each key.
- `crates/cli/src/sync/state.rs`, **beyond the packet's list**: the new test for item 7 found that `share <remote> none` failed with "Cannot list …/state/remotes", status 2, when the register went between two looks at that directory. It now counts as gone.
- `crates/cli/tests/cli/disturbed.rs`: the test machine can refuse to replace a file, and can be a file system without permission bits.

An interrupted `uninstall` needed no new code: `doctor` already says "is not executable, so Git does not run it" with `gitregister init` as the fix, and `init` makes such a file executable again. Both are tested now after every call of `uninstall`.

## The join onto dev `624978f` with M3-11

- The patch went onto `cef3c68` without a conflict, and clippy and the tests found nothing that no longer fits.
- Nothing had to be resolved: `init.rs` has the imports of all three packets, and Antigravity's hooks go through the same `uninstall`, whose tests pass.

## The three findings of the audit

**1. No room for the copy.** `uninstall` now takes the bits of the file itself when the copy cannot be written, and then waits and deletes as always. The copy stays the first way. I had no reason against the change in place, only that the host had the copy already. There are two limits:
- **A file with a second name (a hard link) is not changed.** The hook of another repository could be behind it and would lose its bits for good. It stays as it is, and the step gives the reason why the copy failed.
- **"Permission denied" for the copy changes nothing**, as before. Who may not put a file into the directory may not delete one there, so the hook would stay without its bits and Git would print its hint at every commit.

This needed a new operation of the host, `Host::set_mode` (`crates/host/src/{host,files,real,fake}.rs`). It changes only the file that it has read, and only while that holds what was read before. The host is outside the packet's list.

**3. Excused failures in the end-to-end test.** It counts the runs with a commit in the window and the runs with a commit that failed after more than a second. It prints both when there are any, also when the test passes, and allows each in 3 of 12 runs.

**4. The message.** When a file stays without its bits, the step ends with "; uninstall took its executable bits before, so Git does not run it". That also holds for a file that could not be deleted. It is not said when somebody made the file executable again.

## Evidence

The first three lines are of the M3-14 tree, before the join.


- gate: `RESULT: PASS` (`scripts/gate fast`, load about 20)
- e2e after `cargo build --workspace`: 236 passed, 0 failed
- tests added:
  - `tests/e2e/tests/commit_during_uninstall.rs`: `a_commit_during_uninstall_does_not_fail`. Both Gits, both commands, 12 runs each. It allows the "Permission denied" window in 3 of 12 runs, excuses a commit that took longer than the wait, and accepts no other failure.
  - `crates/cli/tests/cli/install/passed_by.rs`: `uninstall_leaves_the_files_to_a_git_that_found_them`, `only_a_deletion_waits`, `files_of_ours_in_a_shared_directory_are_passed_by_too`, `a_file_that_changes_during_the_wait_is_left`, `a_file_that_git_goes_on_to_find_is_not_deleted`, `a_file_system_without_modes_is_no_reason_to_keep_the_hooks`, `an_uninstall_that_is_interrupted_is_named_and_mended`
  - `crates/cli/tests/cli/init.rs`: `what_is_left_of_a_deleted_register_is_in_the_way`, `only_pieces_without_a_store_are_in_the_way`, `pieces_that_come_before_the_store_are_in_the_way`
  - `crates/cli/tests/cli/went/sharing.rs`: `a_stop_whose_register_goes_has_stopped`, `a_share_whose_register_goes_sets_no_other_key`, `a_share_without_the_state_of_its_remote_agrees_again`
- **Changed expectation:** the case `share origin none --json` left `a_sharing_command_whose_register_goes_says_that_there_is_none`, which expected the sentence and status 2. `a_stop_whose_register_goes_has_stopped` expects "stopped" and status 0 at every moment.
- **Order of work:** the code of the cure and of items 7 and 8 was written shortly before its tests, not after. That the tests fail without it is shown by the end-to-end test against the program built before the change ("died of signal 9" in the first commit, both commands) and by the mutations below.
- after the join and the findings:
  - gate: `RESULT: PASS` (`scripts/gate fast`, load 20 to 34); e2e after `cargo build --workspace`: 236 passed, 0 failed (load up to 69)
  - tests added: `a_full_disk_is_no_reason_to_keep_the_hooks`, `an_uninstall_that_can_write_nothing_deletes_the_hooks` (the built program with a file size limit of 0, as the auditor did it), `whoever_keeps_a_file_without_its_bits_is_told`, `the_mode_of_a_file_is_set_only_for_the_content_that_was_read`, `the_mode_of_a_file_with_two_names_stays`; `a_file_that_changes_during_the_wait_is_left` and `no_change_goes_through_a_link_in_the_register` have a case more. The four that are about `uninstall` failed before the change.
  - mutation check: 11 changes by hand. 7 were caught at once and 3 after a stricter test. One survives: without the look whether the opened file is the one that was looked at. It matters only when somebody puts a link there between two calls, which no test can time.
- mutation check of M3-14: 22 changes by hand in the changed lines. 20 were caught at once. "Delete without comparing the content" and "take a directory that went for another name" survived; I added a case and a test, and both are caught now. Without the first step 6 of the 7 tests in `passed_by.rs` fail, and without the wait 6 of them.

## Not done / known gaps

- Acceptance 6 (`sync`), as decided.
- `install::squashed::a_commit_that_was_amended_before_a_squash_is_decided` failed once in each of two runs of many tests under load (one before the join, one after) and passed each time when run alone. In the second failure the squash had one of its two origins. It is about the drain and not about this change; I did not look for the cause.
- A line that somebody adds after an interrupted `uninstall` and before the next one: that one takes our lines out and says "removed from", and the file keeps mode 0644 without a word about it. The new sentence covers only files that `uninstall` means to delete.
- Nothing ran on Linux.

## Needs a decision

**ARCHITECTURE 5.9 does not name the change in place.** I suggest after "It renames a copy without the executable bits over each such file, all of them first": "(where the copy cannot be written, it takes the bits of the file itself, unless the file has another name too or the directory may not be changed)".

**`init --hooks config` deletes hook files the old way.** When it moves from own files to the configuration, a commit fails as with the old `uninstall`: in 38 of 60 runs with new hook files, and 2 of 60 with files that ran before (Git 2.56.1, load 31 to 34). The packet is about `uninstall`, so I left it. The same two steps can serve it: all four hooks into the configuration first, then the files out with one wait. I recommend a small packet.

## Out-of-scope observations

none
