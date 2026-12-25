PACKET: M3-6d-hand-calls
STATUS: done
REQS: REQ-INST-001, REQ-INST-003, REQ-INST-004, REQ-CAPTURE-008, REQ-STORE-007

Everything up to "Round 2" is the report of the first round. The architect has decided its three questions; see Round 2 at the end.

The packet and the extra point about `a_waiting_drain_does_not_bring_a_deleted_register_back` are done. That failure was **a defect of the product**, not of the test; it comes first.

## The register that came back

**Which:** (a), the product. Two paths made the register's directory again after a deletion. Both are reproduced with a certain order of events and fixed.

1. **The lock.** `wait_for_lock_of_store` (`crates/cli/src/place.rs`) looks whether the store is there and then asks for the lock. Asking created the lock file *and its directory*. If the deletion falls between the two, the drain gets the lock on a new file, looks again, sees no store and ends correctly, but `register/lock` stays behind. In normal running the gap is microseconds. A drain that is taken off the processor in it for the length of the deletion does it every time.
2. **The log.** `log::write` went through `append`, which also made the directory. A drain that stops with something to say after the register went (an unusable setting, a failed Git command, a store that vanished between the two looks of `store_state`) left `register/log`. The lock does not protect this line: it is written before the lock is taken or after it was given back.

I did not see the failure of the Nix sandbox itself, only that path 1 gives exactly its assertion. In that test two drains wait (the one `stop` starts and the one the test starts), and either can be in the gap. Path 1 is the likely one there; path 2 needs a failure that the test does not cause on purpose.

**The order that you asked about:** a drain that starts only after the deletion finds no store and creates nothing. It was never a fault.

**The fix**, in product code:

| File | Lines |
|---|---|
| `crates/host/src/files.rs` | `append` and `open_lock` no longer call `create_parent` (one line out of each, comments) |
| `crates/cli/src/place.rs` | `wait_for_lock_of_store`: "not found" from the lock means `HostError::NoStore` (one `match`) |
| `crates/host/src/host.rs` | the doc comments of `append` and `try_lock` |

`drain.rs` and `drain/` are untouched. `files.rs` and `host.rs` also differ in `.work/m35c`; its change to `files.rs` is another function, so I expect no conflict there. I compared `m35c`, `m26`, `m28`, `m40b` and `m42a` only.

**The other places that create something below the register:**

| Place | Can it bring the register back? |
|---|---|
| `state/tried`, `state/captured/`, `state/sessions/`, `events/failed/` in a round | No, where the file system has locks: the drain holds the lock and the deletion waits for it. Without locks nothing keeps them apart, and yes |
| The log becoming `log.1` | No: without the old file nothing is made |
| `state/drains/` (M3-5d, in `.work/m35c`) | Only used where there are no locks, so as above. I did not test it |
| A hook that writes its event just after the deletion | **Yes, still.** It looks for the store, and then `create_unsynced` makes `events/`. Known: `uninstall` says so when it sees it, and a test covers that. See "Needs a decision" |
| `pause` at the same moment as a deletion | Yes, in the same way; two commands of a person at once |

**Tests:** `asking_for_the_lock_does_not_bring_a_deleted_register_back`, `a_line_in_the_log_does_not_bring_a_deleted_register_back`, `uninstall_finds_no_data_when_the_register_goes_before_its_lock`, `a_lock_that_fails_is_a_line_in_the_log` (all `install/drained.rs`) and `a_lock_and_a_line_need_a_directory_that_is_there` (`crates/host/tests/host/files.rs`). The deletion happens inside the call before the lock, or after an event was read; nothing sleeps. The first, second and fifth were seen to fail on the old code. The old test is unchanged.

**Two changed expectations in the host's tests:**

- `log.rs::a_full_log_becomes_the_older_one_of_two` said "The first failure can come before there is a register" and expected the log to create it. It now expects the opposite, and makes the directory itself.
- `lock.rs::a_second_host_waits_for_the_first` locked a file in a directory that was not there. It now uses one that is.

The in-memory `FakeHost` still made directories for both calls. Round 3 ended that.

## What changed for hand calls

New files, not tracked by Git yet, so Nix does not see them until you stage them: `crates/core/src/install/git/shell.rs`, `crates/cli/src/install/git_hooks/directory.rs`, `crates/cli/tests/cli/install/by_hand.rs`, and this report.

| Point | What |
|---|---|
| 1 | `calls` reads a file whose first line names a shell through the new `shell.rs`, which drops comments and the words of `echo` and `printf`. It follows quotes, `$(...)`, backquotes, brackets, redirections (`>&2 echo ...`), assignments, words such as `exec` and `then`, and strings over several lines. What runs inside a printed `$(...)` is still a call. Files of other languages are read as before |
| 2 | One rule in `kept.rs` (`State::keep`), for every way and for both directories. The second check, in `Directory::add`, is gone |
| 3 | `doctor`: a hand call and a section for one hook is a **failure** (status 1) with the fix `gitregister init` |
| 4 | `uninstall` says "left ...: it calls gitregister in a line that was added by hand; take that line out by hand", and that commits are still noted there |
| Split | `git_hooks.rs` went from 471 to 289 lines; what is about one directory is in `git_hooks/directory.rs` |

- **Side effect of the one rule:** a hook that `init` leaves in a `core.hooksPath` directory now always loses the old files of `init` in `.git/hooks`, which Git does not look at. Before, this happened for one of the ways only.
- **Still a `warn`:** lines *of `init`* and a section for the same hook. Two existing tests expect that, and the packet speaks of hand calls only.
- **New limits, in the doc comments:** a document inside a script (`<<END`) is read as if it were commands, and what a shell function prints looks like a call.

**The leftover section** with only `hook.gitregister-post-commit.note`: Git 2.56.1 commits with status 0 and no complaint, `doctor` says "none is installed" (a warning, not damage), and `init` works again. The existing test `a_key_that_was_added_to_a_section_stays` covers it for `pre-push`; the trial below did it for `post-commit`. No change was needed.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, on the final state)
- e2e: 157 passed, 0 failed. After that run only the notation of one number in a test changed.
- Seen to fail before the change:
  - Core: `echo gitregister hook post-commit` counted as a call. The property test failed too.
  - `nothing_is_put_beside_a_call_that_was_added_by_hand`: `["commit", "commit"]`, two events for one commit.
  - Hand call with a section: `doctor` said `warn` where `fail` is expected.
  - Printed words only: `doctor` said the hook was there and three were missing.
  - `uninstall` said nothing about the call.
  - `old_files_go_when_the_call_is_in_the_directory_that_git_uses` was written after the code and not run on the old code.

**Mutation check of the changed lines**

| Part | Mutants | Caught | Do not compile | Missed |
|---|---|---|---|---|
| core | 77 | 71 | 6 | 0 |
| cli | 64 | 48 | 13 | 3 |
| host | 5 | 3 | 1 | 1 |

- The first run of core missed 10. The cases that I added for them also showed a fault in my code: `echo "\$(gitregister hook post-commit)"` was taken for a call. Fixed, and the numbers above are of the run after that.
- Two of the three of cli were in the new `match` of `place.rs`. I wrote two tests for them and made both mutants by hand: each now fails a test. I did not repeat the whole cli run.
- The third (`mode | EXECUTABLE` to `^` in moved code) changes nothing, because the line runs only when no such bit is set.
- The one of host (`open_lock` tries to create the file after any error, not only "not found") was there before; creating it should then fail too.

**Hand trial** with the release build, scratch `HOME`, an environment without Claude Code's variables:

```
=== a call by hand, then init
  left         SCRATCH/code/.git/hooks/post-commit: it calls gitregister already, in a line that was added by hand
  (added to the configuration: the other three)
commit: status 0, events 1
ok    git hooks    1 in SCRATCH/code/.git/hooks, 3 in SCRATCH/code/.git/config; ...
doctor: status 0
=== init, then a call by hand
commit: status 0, events 2
fail  git hooks    installed twice, as files and in the configuration: post-commit
      fix: gitregister init
doctor: status 1
  (init)  removed from SCRATCH/code/.git/config [hook.gitregister-post-commit]
commit: status 0, events 1
doctor: status 0
  (uninstall)  left  SCRATCH/code/.git/hooks/post-commit: it calls gitregister in a line that was added by hand; take that line out by hand
commit: status 0, events 1
=== a hook that only prints
warn  git hooks    none is installed, so commits are not linked to sessions by themselves
  (init)  added to the configuration: all four
commit: status 0, events 1
ok    git hooks    all 4 in SCRATCH/code/.git/config; ...
=== a section that holds only a key of somebody
commit: status 0, events 0
warn  git hooks    none is installed, so commits are not linked to sessions by themselves
```

The output is shortened; the whole of it is in `.work/m36d-mut/trial.log`. The trial was made before the last tests were added; the product code is the same.

## Not done

Nothing of the packet.

## Needs a decision

1. **A hook that has both the lines of `init` and a hand call still notes every commit twice**, and `doctor` says `ok` (tried: 2 events). It happens when somebody adds the call after `init --hooks files`. The packet speaks of a section beside the call, not of lines in the same file, so I left it. I recommend a small follow-up: `init` takes its lines out of such a file and keeps the call. In a `core.hooksPath` directory the lines may serve others, so there it could only say so.
2. **A hook that was running during `uninstall --delete-data` can still make `register/events/` with one event.** There is no transcript in it, but the ID of a session and the path of its transcript can be. To close it, the host would create directories only below a register that is there. That changes `create_parent` for every writer, so I did not do it beside the running drain packet. I recommend it as a packet after M3-5d; it would also cover file systems without locks.
3. **Should "installed twice" be a failure for lines of `init` as well?** The harm is the same (two events per commit). I recommend yes; it changes the expectation of two tests, in `install/doctor.rs` and `install/shared.rs`.

## Out-of-scope observations

None.

# Round 2

All three points of round 2 are done: the lines of `init` beside a hand call, "installed twice" as a failure, and here-documents. Decision 2 (a hook that brings the register back) is not touched; its list of writers is below.

## What changed

No new files. Product code, all in the packet's list: `crates/core/src/install/git/{shell,call}.rs`, `crates/cli/src/install/git_hooks.rs`, `git_hooks/{directory,kept}.rs`, `crates/cli/src/doctor/hooks.rs`.

| Point | What |
|---|---|
| Lines and a hand call in one file, `.git/hooks` | `init` takes its lines out and keeps the call, whatever the way. `uninstall` does too |
| The same in a `core.hooksPath` directory | A plain `init` changes nothing in the directory and says that the hook notes everything twice, and that `gitregister init --hooks files --shared-hooks` ends it. With `--shared-hooks` the lines go and the call stays |
| `doctor` | One rule: a hook with two of these (lines of `init`, a section, a hand call) is a failure. The fix is `gitregister init`, or `gitregister init --hooks files --shared-hooks` where a plain `init` would leave the lines |
| Here-documents | `<<END`, `<<-END`, quoted and escaped ends, and several on one line are text. `<<<` and the shift in `$((1 << 2))` begin none |

**What you may want to know:**

- In the shared case a plain `init` ends with **status 0**, while `doctor` ends with 1. Events are recorded and the person was told; nothing was asked for that failed. If you want 1, it is a change of one word (`Left` to `NotPossible`) in `kept.rs`, and of the test.
- The line of `init` says "everything it notes is noted twice" and not "each commit", because the same text serves `pre-push` and `post-rewrite`.
- Lines of `init` that somebody edited count as not in effect, as the architecture says. So `doctor` does not call them "twice" beside a hand call; `init` still takes them out of a file in `.git/hooks`.
- A `$(gitregister hook post-commit)` inside a document with an unquoted end does run in a shell, and so does a document that is given to `sh`. Neither counts as a call, as you asked; both are in the doc comment as limits, beside what a function prints.

**Expectations changed on the architect's decision** (`warn` to `fail` for "installed twice"):

- `install/doctor.rs::doctor_names_each_hook_that_is_not_in_effect`
- `install/shared.rs::init_says_when_the_shared_lines_do_not_work`

`captures` in `install/shared.rs` is now built on a new helper `events`, which gives the number of events; what it accepts is the same.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, on the final state)
- e2e: 157 passed, 0 failed. After that run only one test changed, no product code.
- Seen to fail before the change: the document cases in `call.rs`; `init_takes_its_lines_away_beside_a_call_that_was_added_by_hand`; `uninstall_takes_its_lines_away_beside_a_call_that_was_added_by_hand`; `lines_and_a_call_in_a_shared_hook_are_said`; and the two changed expectations.

**Events per commit** (each asserted by a test; the rows without a section also in the hand trial)

| Case | Before | After plain `init` | After `init --hooks files --shared-hooks` |
|---|---|---|---|
| Lines and call in `.git/hooks` (also with `--hooks files` or `config`; the file ours or somebody's) | 2 | 1 | not needed |
| Lines and call in a shared directory, and a section too | 3 | 2, and it says so | 1, also for the other repository |
| Lines and call in a shared directory | 2 | 2, and it says so | 1 |
| A hook that prints a help text from a document | 0 | 1 | not needed |

`init --hooks config --shared-hooks` gives 1 in the shared case as well.

**Mutation check of the lines of this round**

| Part | Mutants | Caught | Time limit | Do not compile | Missed |
|---|---|---|---|---|---|
| core | 39 | 37 | 1 | 1 | 0 |
| cli | 20 | 15 | 0 | 3 | 2 |

The one at the time limit makes the loop over a document endless, so it counts as noticed. The two missed were both in `State::calls_twice`. I added a check to the test of the shared case (lines and a section without a call: the fix is a plain `init`) and made both mutants by hand; each now fails it. I did not repeat the whole run.

The output of the hand trial is in `.work/m36d-mut/trial2.log`.

## The writers below the register, for the later packet

"Makes a directory" means that the call creates what is missing above its file, the register included. Those with a "yes" go through `Temporary::write` or `rename` in `crates/host/src/files.rs`, which call `create_parent`; `ensure_store` calls `create_dir` itself.

| Writer | What | Makes a directory | Holds the lock |
|---|---|---|---|
| `hook.rs`, `record` | `events/<name>` | **yes** | **no** |
| `pause.rs` | `state/paused` | **yes** | **no** |
| `private.rs` (`private`, `allow`) | `state/sharing/<id>` | **yes** | **no** |
| `verify.rs` (M2-6, read in `.work/m26`) | its note of what was verified | **yes** | **no** |
| `drain/announce.rs` (M3-5d, read in `.work/m35c`) | `state/drains/<name>` | **yes** | no, it is for file systems without locks |
| `drain.rs`, `drain/round.rs` | `state/tried`, `state/sessions/`, `state/captured/`, in M3-5d also `state/facts/` | yes | yes |
| `drain/queue.rs` | `events/failed/<name>`, by `rename` | yes | yes |
| `import.rs` | `state/captured/<id>` | yes | yes |
| `repair/events.rs` (M2-6) | `state/tried`, events back into the queue | yes | yes, as far as I read it |
| `host/log.rs` | `log` | no, since round 1 | not needed |
| `host/log.rs` | `log.1`, by `rename` | only if the old log is there, so no | not needed |
| `place.rs`, `try_lock` | `lock` | no, since round 1 | |
| `ensure_store` (`init`, `import`, `link`) | the register and the store | yes, that is its purpose | its own lock |
| Git in the store (`fast-import`, `update-ref`, `gc`) | the store | no: it needs a store that is there | yes |

So the packet is about the first four without a lock, and about all of them where the file system has no locks. One place to mend it is `create_parent`: below the register it would make single directories and never the register itself.

## Not done

Nothing.

## Needs a decision

None. The status 0 above is a choice that you can turn.

## Out-of-scope observations

- Two stand-in `git` scripts of tests have been running on this machine since 04:11 and 06:44 (process IDs 75379 and 8157, in `gitregister-test-99363-10` and `gitregister-test-76900-22`). They use processor time. I did not start them (this copy's first tests ran after 09:00), so I left them.

# Round 3

Base: dev at `9b56fd3` with rounds 1 and 2 on it (`52f111a`), in `.work/m36d-r3`. **One test failed, and its expectation about the directory was wrong. The search through the callers also found one real fault, in `uninstall`, which is mended.**

## Every failure, before anything was changed

`cargo test --workspace --no-fail-fast` (without e2e): 1871 passed, 1 failed. `-p e2e --no-fail-fast`: 220 passed, 0 failed.

| Failure | Is the test right? | What I did |
|---|---|---|
| `contract::only_names_that_are_not_utf8_are_moved` | No. It is about `move_unnamed`, and used `append` only to get a file in a new directory. No hook call, drain or reader needs that | It writes the file with `write_file_atomic`, which makes the directory. What it checks is the same |

There was no failure because of time.

## The callers

Only two host calls lost the promise: `append` and `try_lock`. `probe_lock` never made anything.

| Caller | Did it rely on the directory? | Now, when the register goes just before the call | Test |
|---|---|---|---|
| `host/log.rs`, `write`, called by the hooks and the drain | Yes, before round 1 | No line, no register | `a_line_in_the_log_does_not_bring_a_deleted_register_back`, `a_full_log_becomes_the_older_one_of_two` (round 1) |
| `drain` | Yes | Ends quietly | `asking_for_the_lock_does_not_bring_a_deleted_register_back` (round 1) |
| `import`, `link`, `unlink`, `repair` | Yes | Status 2, "Cannot lock ..." and what to check | `no_command_brings_a_deleted_register_back_with_its_lock` (new) |
| `init` | Yes | Status 2, "somebody deleted the register at this moment" | the same |
| `pause` | Yes | Status 0. It says that a drain may still be finishing | the same |
| `repair`, which asks a second time after its drain | Yes | "the store cannot be packed: Cannot lock ..." | `repair_does_not_bring_the_register_back_when_it_asks_again` (new) |
| `uninstall`, and `init` through the same function, where the register has no store in it | **Yes, and it was wrong after round 1:** status 2 with "Cannot lock" instead of "There is no recorded data here." | Finds no data, status 0 | `uninstall_finds_no_data_when_a_register_without_a_store_goes` (new, seen to fail) |
| The transport (M4-2a) | It calls neither | | its tests pass |
| `move_unnamed`, `drain/announce.rs`, `verify` | They call neither. The last two make directories by other calls: the table of round 2 holds on this copy | | |

The first new test runs each command with locks and on a file system without them. All but the `uninstall` one passed at once: those commands were right, and now a test says so.

**Product code changed:** `take_lock_of_hooks` in `crates/cli/src/install.rs`, and nothing else. `files.rs`, `real.rs` and `lib.rs` are untouched, so M2-5c and M3-7a do not meet this round there.

## The fake hosts

| Host | Before | Now |
|---|---|---|
| `FakeHost` (`crates/host/src/fake.rs`) | Made the directories for `append` and `try_lock` | Refuses as the real one: not found, or not a directory below a file. A test makes a directory with the new `create_dir` |
| `Disturbed` | With real locks it passed the call on, so it was right. With `busy` or `without_locks` it answered without a look at the disk | Both answers need the directory. Without locks the file is made too, as the real host does. `before_lock` now also runs without locks |
| `With` (`machines.rs`) | The same for `without_locks` | The same |
| `Watched` (`crates/host/tests/store/watched.rs`) | Panics at both calls | Unchanged |
| core | Has no fake host | |

Tests: `contract::a_lock_and_a_line_make_no_directory` runs one body on the real host and the fake (seen to fail on the old fake); `no_machine_of_the_tests_has_a_lock_without_its_directory` does it for the machines of the cli tests.

Two differences are left. A `Disturbed` that says "busy" does not put the lock file there, because five tests compare the whole directory before and after. `FakeHost` does not follow links when it writes, which its comment said before.

**Tests that relied on the old fake:** they used `append` to put a file somewhere. They now use `write_file_atomic`, or make the directory first. No expectation changed. They are in `drain/{announce,files,folders,queue,search,standing}.rs`, `import/neutral.rs`, `real_paths.rs`, `status/{events,last_failure}.rs`, the cli tests `doctor`, `status` and `hook/inside`, and the host tests `contract`, `log` and `store/passing`.

One test was added for the changed function: `a_lock_that_fails_stops_the_commands_for_hooks` (a lock that cannot be had for another reason is an error, with and without a store).

## Evidence

- `scripts/gate fast` on the final code: **PASS**.
- `cargo test -p e2e --no-fail-fast`: 220 passed, 0 failed. After it only `FakeHost::create_dir` and tests changed, nothing in the program.
- Seen to fail first: the contract test on the old fake, and the `uninstall` test on the old `install.rs`.
- Mutation check of the changed lines (`install.rs`, `fake.rs`), in `.work/m36d-mut/`:

| Part | Mutants | Caught | Do not compile | Missed |
|---|---|---|---|---|
| cli | 6 | 4 | 1 | 1, now caught by the added test (repeated for the two guards: 2 caught) |
| host | 5 | 4 | 1 | 0 |

**Failures because of time.** An earlier gate run, beside the mutation run on the loaded machine, took 50 minutes for the cli tests and failed two of them; the mutation run's own baseline failed a third. All three passed three times without the other tests, and in the gate run that passed. I changed none of them:

| Test | What ran out |
|---|---|
| `install::drained::deleting_the_data_is_final_while_drains_run` | The 10 seconds that a command waits for the lock (200 times 50 ms) |
| `install::serial::uninstall_between_the_two_keys_of_a_hook_waits_for_init` | The same |
| `hook::git::a_push_of_many_refs_succeeds` | The test wants the time of the event to be less than 600 seconds ago |

## Not done

Nothing. I did not run `nix flake check`; the gate in the sandbox is yours to run. There is no new file, so nothing has to be staged for Nix.

## Needs a decision

None.

## Out-of-scope observations

- `pause` on a register that goes between its two steps says "Capture is paused", although there is nothing left to pause. It makes nothing again, so I left it.

# Round 3, second part: tests that left processes behind

This part did not apply to dev any more. Round 4 below has what is on dev now; the names of files and types here are those of round 3.

Only test code changed. **Three tests could leave programs behind for ever. Now their programs end with the test, also when it panics, and by themselves when the test program is killed.**

## Which tests, and why

| Test | What stayed |
|---|---|
| `install::serial::a_register_that_appears_meanwhile_is_waited_for` | `gitregister uninstall`, its stand-in for Git (`config --get-regexp`) |
| `install::drained::deleting_the_data_waits_for_a_drain_at_work` | `gitregister drain`, started by a hook, and its stand-in (`fast-import`) |
| `install::serial::uninstall_between_the_two_keys_of_a_hook_waits_for_init` | `gitregister init`, and its stand-in. You did not find this one, but it does the same |

The stand-in waited for the file `go`. Whatever ended the test before it wrote that file left the loop without an end:

- **An assertion or `wait_until` that fails before the release.** The directory went with the test, so the file could never come. A slow machine does this, and mutation testing does it on purpose. My own mutation runs of these files are a likely source of some of the 26.
- **A kill of the test program** (a gate or a mutant that is stopped). The directory stayed and nobody wrote the file.

A side effect: the programs also held the output of `cargo test` open. When I piped it, the command did not end for ten minutes, until I stopped them.

## What changed

| File in `crates/cli/tests/cli` | What |
|---|---|
| `install/held.rs` (new) | `HeldGit`, the only stand-in that waits. One function writes the loop: it ends when the directory is gone, or after 1,200 looks 50 ms apart. After that later calls do not wait either, because one `uninstall` asks Git several times. When the test ends without a release, `Drop` ends the stand-in and the program that called it, so also a drain that the test never started itself |
| `running.rs` (new) | `Running`, a program that a test started, in a group of its own. `Drop` ends the group if the program still runs |
| `install/serial.rs`, `install/drained.rs` | Use both; the three copies of the loop are gone |
| `install/mod.rs` | `World` waits for a drain at work before its directory goes also when the test panics, for 10 seconds at most. Before, it did so only after a test that passed |
| `drain/together.rs`, `hook/failing.rs` | Use `Running`. Their programs end by themselves, but could outlive the test |
| `main.rs` | Names the new module |

`install/machine.rs` has no loop and is unchanged. No assertion of an existing test changed.

## How it was shown

| Trial | Before | After |
|---|---|---|
| Each of the three tests made to panic by hand just before its release | Six processes alive ten minutes later | None |
| The test program killed with signal 9 while all three were held | Not tried | All six ended by themselves; none left when I looked after 80 seconds |

Two tests stay: `a_test_that_panics_leaves_no_program_behind` (a program of the test, and a drain of a hook) asks for the processes while the directory is still there, and `a_script_that_waits_ends_by_itself` tests both ends of the loop. Without the `Drop` the first fails; without the look at the directory the second does.

`scripts/gate fast` with these changes: `RESULT: PASS`. After it no process of a test directory was left. I did not run e2e again: the program did not change.

**For Nix:** `install/held.rs` and `running.rs` are new and not tracked, so stage them.

## Not done

- The loops in `crates/host/tests` are outside this item. Those in `transport/` and `host/process.rs`, and one of the two in `host/lock.rs`, have a bound. The other in `host/lock.rs` (line 48) and the one in `store/killed.rs` end when their directory goes, but not when the test program is killed.

# Round 4

The stand-ins are merged onto dev (5d77931), and the host's tests use the same guard. Only test code changed. **A test that panics leaves no program behind. After a kill with signal 9 every program ends by itself, within about five minutes on this loaded machine.** `scripts/gate fast` passes; the run before it failed on one test that this packet does not touch (see "One failure in the gate").

## What changed

| File | What |
|---|---|
| `crates/host/tests/support/running.rs` (new) | `Running`: a started program in a group of its own, which `Drop` ends with its group. The cli tests include the same file by `#[path]`, so there is no copy and no new crate |
| `crates/cli/tests/cli/held.rs` (new) | `Held`: the only loop in the cli tests that waits for a file. It ends when the test's directory is gone, or after 2,400 looks 50 ms apart. Round 3 had 1,200, but a test here may wait two minutes. `Drop` ends the stand-in and the program that called it |
| `install/machine.rs` | `hold_git` puts `Held` before Git. `wait_for`, dev's loop with a bound of five minutes, is gone |
| `install/{mod,drained,serial}.rs` | Merged by hand. Dev's additions stay |
| `processes.rs`, `drain/together.rs`, `hook/failing.rs` | Use the guards |
| `crates/host/tests/host/child.rs`, `store/{killed,reader}.rs` | The second processes are `Running` |
| `store/killed.rs` | The stand-in gives up after 12,000 looks, not 30,000. With 30,000 it was still there after 11 minutes |

No assertion of an existing test changed.

## The files you named

| File | Finding |
|---|---|
| `drain/readers.rs`, `drain/killed.rs`, `store/watched.rs` | Start no program that they do not wait for, and have no stand-in that waits. Unchanged |
| `store/writers.rs` | Its stand-ins do not wait, and its one detached program is `git --version`. Unchanged |
| `install/machine.rs` | Had the loop, used by `drained.rs`, `serial.rs` and `processes.rs`. Replaced |
| `processes.rs` (not on your list) | `a_killed_program_leaves_no_git` could leave a program and its Git. Fixed |
| `store/killed.rs` | A panic left the second process, which sleeps for up to ten minutes. Fixed |
| `host/lock.rs` | Dev already gave the loop a bound of 6,000 looks, and it ends when its file is gone. Loop unchanged; its second process is now `Running` |

This replaces "Not done" of round 3's second part.

## How it was shown

The trials ran in a copy of the tree. I stopped 11 tests by hand while their programs ran: your three, four more of the cli and four of the host.

| Trial | Result |
|---|---|
| All 11 panic | 11 failures "by hand"; right after them no process and no directory left |
| Test programs killed with signal 9 while the programs were held | The cli's programs were there after 65 seconds and gone after 125. The host's second processes were gone after 5 seconds. The stand-in of `store/killed.rs` was gone after 297 seconds, measured again with the new bound |
| After the gate that passed | No process of a test directory without a parent |

Mutants of the two helpers, by hand: all four fail a test in `held.rs`. They were no `Drop` for `Held`, none for `Running`, no look at the directory, and no file made at the bound.

## One failure in the gate

`writers::whoever_is_killed_after_its_reader_has_written_nothing` (from M2-5c) failed once in a full gate run at a load of about 70, and passed five times alone and in the next gate run. The store had a pack of three objects more than before, which looks like one of the test's fetches. My guess, not shown: the process went on for a moment after its reader's script had sent the kill, and started the fetch. I changed nothing there.

## Not done

- e2e and `nix flake check` were not run. The program did not change.
- After a kill with signal 9 the directories of the tests stay, as before.

**For Nix:** stage `crates/cli/tests/cli/held.rs` and `crates/host/tests/support/running.rs`.

## Needs a decision

None for this packet. Whoever has M2-5c should look at the failure above: if my guess is wrong, a write began before its reader had ended.
