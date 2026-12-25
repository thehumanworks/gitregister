PACKET: M3-11-register-stays-deleted
STATUS: done
REQS: REQ-INST-004, REQ-STORE-007, REQ-CAPTURE-008, REQ-INST-001

Only `ensure_store` creates the register now. A hook, a command or a drain that writes after a deletion creates nothing, and `init` installs no hooks on a lock that it got in a directory about to go.

New file, not tracked by Git yet, so Nix does not see it until you stage it: `crates/host/tests/host/deleted.rs`. `crates/host/tests/host/main.rs` names it, so `nix flake check` fails without it.

## What changed

**The rule** (`crates/host/src/files.rs`, `real.rs`)

- `create_parent` gets the directory of the register. Below it, it creates one directory after another with a plain `create_dir`, and never the register itself. A write elsewhere creates its directories as before.
- **How the rule learns which directory is the register** (yours to hear): the real host knows it from the repository that it has found, and compares the path of the write with it. No caller passes anything. A host that has not found a repository yet has no register to protect and creates as before.
- When a write fails and the store is gone, the answer is `HostError::NoStore`, whatever the system said. "Not found" alone was not enough: under stress macOS also answered "invalid argument" for a file in a directory that was being deleted.
- It holds for `write_file_atomic`, `write_unsynced`, `create_unsynced`, `exchange`, `rename` and `move_unnamed`. `move_unnamed` counts a file that it could not move as not moved, as before, and does not say `NoStore`.
- **The machine in memory keeps creating directories**, as a host without a repository does. Tests that rely on it: those in `crates/cli/src/drain/{queue,announce,files,standing,search,folders}.rs`, `status/{events,last_failure}.rs`, `worktrees.rs`, `real_paths.rs`, `crates/cli/tests/cli/hook/inside.rs` and the host's `contract.rs`. The new tests run on the real host.

**The callers** (`crates/cli/src`)

| Who | With no register |
|---|---|
| Hooks | status 0, no output, no attempt at a log line |
| `pause`, `private`, `allow` | unchanged code; they already said "this repository has no register yet", status 2 |
| `verify` | says the same with the same status. It used to ignore a failed note |
| `uninstall --delete-data` | the sentence about something written meanwhile is gone, with its test |

**The window between the last two steps of a deletion.** I chose to look again under the lock.

- `init` goes on only when the store is there under its lock. A deletion takes the store first, so this holds without locks too.
- A lock counts only when the locked file still has its name (device and file number). After three tries it is accepted all the same, for file systems without fixed numbers.
- I did not choose to keep the lock's file until the directory goes. A gap would stay between removing the file and removing the directory, and it says nothing on a file system without locks.
- The seam is `RealHost::remove_register_in_steps`, which calls back when the directory is empty and about to go.
- A deletion that finds the directory already taken by another one counts it as removed. It was an error before.

**Files beyond the packet's list:** `crates/host/src/real.rs` and `store.rs`, where the writes and the deletion are. `transport/**`, the drain's decisions and the formats are untouched.

## Evidence

- `scripts/gate fast`: `RESULT: PASS`. It ran twice, both green: I added one more host test after the first run, and the second run is of the tree as delivered.
- `cargo test -p e2e`, which the fast gate does not run: every test passed. It ran before that last host test; no product code changed after it.

**Tests added**

| Acceptance | Test |
|---|---|
| 1 | `a_hook_does_not_bring_a_deleted_register_back` (four hooks), `a_command_without_the_lock_does_not_bring_a_deleted_register_back` (`pause`, `private`, `allow`, `verify`, `verify --full`) |
| 2 | `a_drain_without_locks_does_not_bring_a_deleted_register_back` (`state/drains`, `sessions`, `tried`, `captured`, `facts`) |
| 3 | `a_write_creates_what_is_missing_below_the_register` |
| 4 | `a_hook_that_outlives_the_deletion_leaves_nothing` (built binary, real Git) |
| The window | `a_lock_in_a_directory_that_is_about_to_go_installs_nothing` (with and without locks), `a_lock_counts_only_on_the_file_that_has_the_name` |
| The host | `no_write_creates_the_register`, `the_directory_of_the_register_goes_last`, `files_that_go_meanwhile_stop_no_deletion`, `a_deletion_is_final_while_others_write`, `a_register_that_cannot_be_looked_at_is_not_called_deleted`, `moving_unnamed_files_creates_no_register` (Linux only) |

**Seen failing without the change**

- Each hook, each command and both variants of the window, one by one, on the old code with only the seam and the test machines added.
- The drain test needed a correction: its `state/tried` case did not reach that write at first. It now makes `fast-import` fail, and the test asserts that each write is reached. I then ran all five cases one by one with only the old directory rule put back, and each failed on the register that came back.
- The end-to-end test on a build of the old commit. It fails in its `post-rewrite` half, where the hook is held in the middle. The `post-commit` half, which is what the packet describes, **passes on the old code too**: the hook is held before its first look, and then finds no register. That is why I added the other half.
- Not seen failing: `a_write_creates_what_is_missing_below_the_register` and `the_directory_of_the_register_goes_last` describe what was already right. Mutations below break both. The tests that came from the mutation check were seen failing on their mutation, not on the old code.

**Mutation check**, by hand in a copy of the tree, 25 changes to the changed lines, against the host's and command line's tests that concern them. I did not run `cargo mutants`.

- 22 were caught by the tests as they were, among them: recursive creation, no `NoStore`, no look at the file's number, `init` taking any lock, the hook logging, `verify` ignoring the answer.
- Two survived and have a new test each, which catches them. An entry that vanishes while the register is emptied was an error: `files_that_go_meanwhile_stop_no_deletion`. Any failure to look at the store counted as a deleted register: `a_register_that_cannot_be_looked_at_is_not_called_deleted`.
- One still survives here: `move_unnamed` without the rule. It needs a file name that is not UTF-8, which macOS refuses. `moving_unnamed_files_creates_no_register` is written for it and runs on Linux only. **I have compiled it here but never seen it pass**; the next Linux run is its first.

**Changes to existing tests.** `Disturbed::after_removal` became `while_removing`, and its one user was the removed test. My own `a_deletion_is_final_while_others_write` failed in its first form, because its writers never stopped and the deletion gave up after its ten seconds. They now stop after 0.1 s.

## Not done / known gaps

- Without locks, a deletion that begins while `init` is already installing hooks is not kept away. Hooks can then be left without a register; they write nothing.
- A writer that never pauses can still make `uninstall --delete-data` fail with "directory not empty" after ten seconds, as before. The store is gone by then, and a second call finishes it.
- `link` and `import` can still get a lock in the window. They then find no store and say so.
- The end-to-end test gives `post-rewrite` one second to reach its input. On a very slow machine it would show less, not fail.

## Needs a decision

Nothing blocks. ARCHITECTURE does not state the rule yet that only `ensure_store` creates the register and that a write below it answers "no register"; it now stands only in the doc comment of the trait `Host`.

## Out-of-scope observations

None.

# Round 2 (audit: FIX, two MAJOR)

STATUS: done

All five items are done. The auditor's race that left hooks without a register is gone: 0 of 60 with 6,000 event files, against 21 of 60 on the build of round 1 on the same machine. While I checked it I found a second way to the same damage, and closed it too.

What round 1 says above still holds, with four exceptions: how "gone" is decided, the seam's callback (it now gets the step), `verify` (its own line is gone, the one place below does it) and `pause`, `import`, `link`, `unlink` and `repair` at their lock.

## What changed

**1. A deletion that waited** (`crates/host/src/store.rs`, `remove`)

- After its wait it compares the directory it locked with the one at the path. When they differ it is done, with status 0, and touches nothing.
- **The second way.** A deletion can get `register/lock` on a new file while another one is still emptying the directory. If `init` then makes a new register before it opens the directory, the directory is the right one and only its lock is stale. The auditor's `t2.py` showed it once in 200 runs with the first check alone. So a deletion also checks that its own lock file still has its name.
- **"`git init` failed" has the same cause on the other side.** `ensure` waited for the same lock, got it on a directory that was gone, and built a store in the new directory without a lock on it, where the next deletion took it away. It now tries again, three times at most. This is my reading of the code, and the counts agree: the auditor's logs of runs with two or three deletions have it at least 7 times in 750, and I had none in 600 runs with two.

**2. When the store counts as gone** (`Host::has_no_store` in `crates/host/src/host.rs`)

- Gone means that neither `store.git/HEAD` nor `store.git/config` is there. Only `git init` writes them.
- I chose both and not one, because a store that lost its `HEAD` is damaged: a hook still notes that in the log, and an existing test asks for it.
- In a register without a store nothing is written any more, whatever directories are there: every way to write a file, `rename`, `move_unnamed`, and a line in the log.

**3. The one place** is `place::with_register` in `crates/cli/src/place.rs`. When the register was there as a command began and is gone as it ends, the answer is the sentence and status 2, whatever the command found.

- It holds for `status`, `doctor`, `verify`, `repair`, `import`, `link`, `unlink`, `show`, `sessions`, `transcript`, `pause`, `resume`, `private` and `allow`.
- `log` asks the same question itself, because it writes before it ends. What it has written stays, and its last line or its document says the sentence. A log that has told everything stays as it is.
- `import` and `link` ask it once more, for a register that they made themselves.
- `try_lock` says "no register" for the failures of a directory that went ("os error 22"). A lock file that may not be opened is still said as such.
- `init` keeps its own sentence, "somebody deleted the register at this moment, so no hook was installed", with status 2.

**4. `unlink`** answers the sentence with status 2 where there is no register, before it looks at its arguments, and creates nothing.

**5. Files beyond the lists:** `crates/cli/src/{lib,log,machine,import,repair}.rs` (the calls of the one place), `crates/host/src/lib.rs` (exports the step of the seam).

## Evidence

- `scripts/gate fast`: `RESULT: PASS`, run on the final code and tests. An earlier run passed too, before the last changes to tests.
- `cargo test -p e2e` after `cargo build --workspace`: 232 passed, 0 failed. It ran before the last changes to tests in `drained.rs` and `deleted.rs`; no product code changed after it.

**Tests added**

| Item | Test |
|---|---|
| 1 | `a_deletion_that_waited_leaves_a_new_register_alone`, `a_deletion_with_the_lock_of_another_register_deletes_nothing`, `a_lock_on_a_directory_that_went_is_none` (host), `a_deletion_that_waited_leaves_what_init_made_since` (the commands, with and without locks) |
| 2 | `what_git_makes_again_is_no_register` (host), `a_drain_writes_nothing_where_its_git_left_something` (five files of a drain), `a_waiting_drain_makes_no_lock_where_git_left_something` |
| 3 | `a_command_whose_register_goes_says_that_there_is_none`: 18 calls of 14 commands, the register deleted before each single call to the machine; `a_lock_of_a_deleted_register_says_that_there_is_none`, `a_command_that_loses_the_register_it_made_says_that_there_is_none`, `nothing_waits_in_a_register_that_went`, `without_a_repository_the_register_is_not_what_is_missing` |
| 4 | `unlink_creates_no_register` |

Seven of them were seen failing on the old behaviour, and `a_deletion_with_the_lock_of_another_register_deletes_nothing` with the first check alone. The other five came later and were seen failing only under a mutation: `a_lock_on_a_directory_that_went_is_none`, `a_waiting_drain_makes_no_lock_where_git_left_something` and the last three of item 3.

**The auditor's scripts**, copied to my scratch directory, on this build:

| Script | Result |
|---|---|
| `t8.py`, 6,000 event files | 0 bad of 60 (round 1: 21 of 60) |
| `t2.py`, two deletions and an `init` | 0 bad of 400 with the new Git, 0 of 200 with the old |
| `t7.py`, a drain without locks | 8 of 60 leave something, each time only what Git wrote (`.keep` and `tmp_idx_…`), no file of ours |
| `t6.py` | the same |
| `t10.py` | only what Git wrote; `status` says damaged, a commit still works, `init` refuses (see the gaps) |

In `t8.py` one `init` of 60 gave up after ten seconds with "Cannot lock", status 2, on a loaded machine.

**Mutation check**, by hand in a copy, 22 changes. In the first run 16 were caught and 6 survived: "nobody can tell" taken for "none", the look before the lock, the note about events that wait, the own question of `link` and of `import`, and `move_unnamed`. I added tests for all six, and each is now caught by a named test. The 22 were not all run again after that; no product code changed since.

**Existing tests whose expectation changed**, each because the rule changed:

- `no_command_brings_a_deleted_register_back_with_its_lock`: `import`, `link`, `unlink` and `repair` say the sentence instead of "Cannot lock", and `pause` says it too, where it said that capture is paused.
- `repair_does_not_bring_the_register_back_when_it_asks_again`: the sentence instead of "the store cannot be packed: Cannot lock".
- `digits_without_a_store_are_refused_before_one_is_made` and `the_store_is_created_when_there_is_something_to_write`: `unlink` creates no store.
- `a_full_log_becomes_the_older_one_of_two`: it wrote a log in a register without a store. It makes a store now, and expects `NoStore` where it expected "not found".
- `moving_unnamed_files_creates_no_register` (Linux only): `NoStore` instead of "none moved" where there is no register.
- The machine `Disturbed` does not count the look of `with_register`, so the tests that make each call fail keep their numbers.

## Not done / known gaps

- **A register without hooks after two overlapping deletions and an `init`.** A deletion with a stale lock can still take out the hooks that `init` has just installed, because it removes hooks before it comes to the check. I reasoned this out and did not see it in 660 runs. The register stays whole, and `doctor` says that hooks are missing.
- A write looks for the store and then writes. A complete deletion and a Git that makes the directories again would both have to fall between the two.
- When somebody removes `register/lock` by hand while a deletion holds it, the deletion takes the register for another one, says "Deleted" and deletes nothing.
- **`init` over what Git left** fails with "directory not empty (os error 66)" and advises to look at permissions and disk space, which does not help. A second `uninstall --delete-data` clears it, and `init` works again (tried).
- **Nothing ran on Linux.** `moving_unnamed_files_creates_no_register` is compiled only there. I changed its first expectation from `Ok(0)` to `NoStore`, because item 2 made the old one wrong, and no run on this machine could show that. The refusal itself is now also tested on every system, in `what_git_makes_again_is_no_register`.

## Needs a decision

Whether `init` over the leftovers of a Git should name `uninstall --delete-data`, or clear them itself. Section 5.9 names only `status` and the second `uninstall`, so I changed nothing.

## Out-of-scope observations

The disk ran full for a while during this round, which broke one script run and part of a mutation run; both were repeated. I deleted only builds of my own.

`crates/cli/tests/cli/went.rs` is a new file that Git does not track yet, so `nix build` and `nix flake check` do not see it until it is staged.

# Round 3 (second audit: one MAJOR, one MINOR)

STATUS: done

`uninstall --delete-data` deletes on a file system without fixed file numbers again, and says "Deleted" only when the register is gone. `fetch` and `share` say the one sentence when the register goes while they work.

**Where:** `.work/m311-r3`, a clone of the audited commit `c00ea0d`, uncommitted. `.work/m311` has an older base without `fetch` and `share`. It now holds only the two changed files of M3-14 (`crates/cli/src/init.rs`, `crates/cli/tests/cli/init.rs`), and this round touched neither.

## What changed

**1. The deletion** (`crates/host/src/store.rs`, `crates/cli/src/uninstall.rs`)

- "It is another register now" needs two looks that agree on another number. Three looks that each show another one say nothing, and then what has the name is deleted. That holds for the directory and for the lock file.
- After the deletion the command looks. When there is still something at `.git/register`, it says that it is still there, names `status` and a second `uninstall --delete-data`, and ends with status 2.
- **So two overlaps end with status 2 now, where they said "Deleted" with status 0:** a deletion that waited while an `init` made a new register, and one after which the Git of a drain has made its directories again. In both the first register is gone.

**2. `fetch` and `share`** (`crates/cli/src/{lib,fetch,share}.rs`, `crates/cli/src/sync/receive.rs`)

- Both run inside `with_register`.
- `fetch` looks for the register after each remote: when it went, no other remote is asked and no key is set. It looks once more at its end, because it can have made the register itself.
- `share` looks before it sets its keys. The consent is still written last, as 5.5 has it.
- The receiving half asks for the lock only while there is a store, so it makes no `register/lock` among Git's leftovers.
- The keys stay as they are, as decided. A key is left when the register goes at the last step of `fetch`, or while `share` sets its keys.

## Evidence

- `scripts/gate fast`: `RESULT: PASS`, on the final tree.
- `cargo test -p e2e` after `cargo build --workspace`: 234 passed, 0 failed, on the final tree.

**Tests added**

| Item | Test |
|---|---|
| 1 | `numbers_that_change_at_every_look_say_nothing`, `a_register_whose_number_always_changes_is_deleted` (`store.rs`), `a_deletion_says_when_something_is_there_again` (`drained.rs`) |
| 2 | in the new file `crates/cli/tests/cli/went/sharing.rs`: `a_sharing_command_whose_register_goes_says_that_there_is_none` (7 calls, a deletion before every step, with and without a Git that goes on), `a_sharing_command_that_loses_the_register_it_made_says_so`, `the_other_remotes_are_not_asked_any_more`, `a_waiting_fetch_makes_no_lock_where_git_left_something` |

All seven were seen failing before the change. The stale-lock test of round 2 passes unchanged.

**Changed expectation:** `a_deletion_that_waited_leaves_what_init_made_since` expects status 2 and "still there" for the second deletion, by the new rule. That the new register stays whole with its hooks is checked as before.

**The auditor's scripts**, on a release build made just before I took one redundant look out of `share` (see the mutation check):

| Script | Result |
|---|---|
| `t22.py` | deleted, status 0, in all six cases (plain, no locks, changing numbers; both Gits) |
| `t23.py` | after the first look for the register, the one sentence and status 2 at every step: 16 of `fetch`, 2 of `share`. Before it, a new register (4.1) |
| `t2.py new 200 1 2` | 0 bad of 200; one deletion said "still there" |
| `t8.py`, 6,000 event files | 0 bad of 50 (30 with the new Git, 20 with the old) |

**Mutation check**, by hand, 13 changes: 11 were caught at once. "`fetch` goes on after the register went" survived; I made its test stricter and it is caught. A last look in `share` survived because no test can reach it: writing the consent refuses by itself. I took that line out.

## Not done / known gaps

- On a file system without fixed numbers a deletion that waited can still delete a register that an `init` made meanwhile. Nothing there tells the two apart.
- Nothing ran on Linux.

## Needs a decision

None.

## Out-of-scope observations

`crates/cli/tests/cli/went/sharing.rs` is new, so Nix does not see it until it is staged.
