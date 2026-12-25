PACKET: M2-5c-host-reads
STATUS: done
REQS: REQ-NFR-005, REQ-NFR-008, REQ-STORE-007, REQ-QUERY-001, REQ-QUERY-005, REQ-LINK-009, REQ-LEDGER-003, REQ-LEDGER-004, REQ-CAPTURE-005

The number of Git processes of every query is now fixed. The time goals are met on this loaded machine for `verify` (plain and `--full`). For `show HEAD` they are met in most runs but not by a wide margin, and for recording a link they are not met (see "Not done").

## What changed

- `crates/host/src/reader.rs` (new): one `git cat-file --batch-command --buffer` is kept open and answers every question about objects. Git before 2.36 gets two readers, `--batch-check` and `--batch`. The `Host` trait keeps its shape: `RealHost::git` recognises the two `cat-file` commands that `Store` already ran and answers them from the reader with the same bytes. So all callers, `drain` and `doctor` too, gain without a change, and the tests that record or disturb commands still see them.
- A reader has no store lock. It ends before this process starts a Git that writes to the store (`fast-import`, `update-ref`, `gc`), and at the latest with the host. An idle one ends by the end of its input, one in the middle of an unwanted answer is killed. After an error or an early end the next question starts a new one.
- `crates/host/src/real.rs`, `lib.rs`: a few lines to hook this in. `host.rs`: the doc comment says what a caller does after a write: ask again, nothing else.
- `crates/host/src/store_io/held.rs` (new): `Store::held` (the manifests of many snapshots) and `Store::sessions_named_by` (the sessions that the records of some commits name), moved from `crates/cli/src/content.rs`. `content.rs` and `show.rs` run no Git any more.
- `Host::create_exclusive` is removed; it had no product caller. Its tests now test `create_unsynced`, which has the same promise except for the wait for the disk.
- Fragile tests:
  - `killed::a_git_that_lost_its_writer_keeps_the_lock_until_it_ends`: the time to wait now only runs while no process of the killed writer is alive. Likely cause of the failure, not reproduced: one `kill` of a process group can miss a process that is just being forked, and the stand-in forks all the time; that one would keep the lock for ever. The signal is now repeated until the group is empty.
  - `an_interrupted_request_for_a_lock_is_made_again_and_no_other_failure_is` (it is in `crates/host/src/files/tests.rs`): gives more time until there was a second request.
- Waits that now end by themselves after five minutes or more, with status 99 (your addition): `hold()` in `crates/host/tests/store/killed.rs`; the child in `crates/host/tests/host/lock.rs`; three stand-ins in `crates/cli/tests/cli/install/{drained,serial}.rs`, through a new `wait_for` in `install/machine.rs`. Also two test processes that were no stand-ins but would have run on in the same way: the `write` job in `crates/host/tests/host/child.rs` and my own `reader::child`. The other loops in `crates/*/tests` and `tests/e2e` had an end already.
- `measure.rs`, `measure_verify.rs`: print the load, and measure a new link. "calls of Git" there now includes questions to the reader.

New files, to be staged: `crates/host/src/reader.rs`, `crates/host/src/store_io/held.rs`, `crates/host/tests/store/reader.rs`, `crates/host/tests/store/held.rs`, `crates/cli/tests/cli/processes.rs`, this report.

## Evidence

- gate: RESULT: PASS
- end-to-end: all targets pass with the release build. Only tests changed after that run.
- host tests: all pass with Git 2.56.1 and 2.34.8. After the last change (the watchdog in `reader::child`) I ran `reader::`, `held::` and `killed::` again on both, and the gate.
- tests added: `processes::*` (7), `reader::*` (10 and the body of the child), `held::*` (4), two unit tests in `reader.rs`. Acceptance 3 is `processes::a_killed_program_leaves_no_git` (the built program; it proved nothing in this round, see Round 2) and `reader::a_killed_process_leaves_no_reader` (idle and in the middle of reads). An object written after the reader started: `reader::an_open_reader_sees_what_is_written_later` (loose, packed, once "missing", moved refs, after a repack).

Git processes of a command, with the two that find the repository. "Before" is the old code, measured with the same test.

| Command | Things read | Before | After, Git 2.56.1 | After, Git 2.34.8 |
|---|---|---|---|---|
| `show HEAD` | 1, 5, 100 sessions | 12 | 6 | 8 |
| `show <range>` | 1, 50 commits | 16 | 10 | 12 |
| `sessions` | 1, 100 sessions | 8 | 5 | 6 |
| `transcript` | 1 / 20 captures of the session | 11 / 30 | 7 / 7 | 8 / 8 |
| `link` | 1, 100 links | 13 | 9 | 11 |
| `unlink` | 1, 100 links | 13 | 9 | 11 |
| `verify` | 1, 100 new commits | 22 | 9 | 10 |
| `verify --full` | 1, 100 new commits | 36 (52 on the large fixture, from its 50 calls) | 8 | 9 |

Times in ms, release build, 100,000 links; fastest / median of 15 (`verify`: the range of all runs), with the load average of one minute. The load came from other work and moved a lot, so the runs differ. Runs 1 to 3 have the same product code.

| Command | Before | After, run 1 | After, run 2 | After, run 3 |
|---|---|---|---|---|
| `show HEAD` | 96 / 106 (load 40) | 84 / 112 (54) | 73 / 86 (71) | 84 / 97 (36) |
| `show HEAD~1..HEAD` | 136 / 140 (39) | 143 / 200 (54) | 117 / 128 (68) | 121 / 142 (36) |
| `sessions HEAD` | 127 / 132 (39) | 102 / 134 (54) | 86 / 93 (68) | 90 / 106 (35) |
| `sessions` (all) | 1396 / 1510 (34) | 1525 / 2101 (46) | 1545 / 1874 (55) | 1404 / 1772 (44) |
| `transcript` | 1639 / 2866 (41) | 1711 / 2102 (43) | 1325 / 1420 (45) | 1320 / 1529 (40) |
| `link`, already linked | 126 / 159 (43) | 69 / 94 (43) | 44 / 45 (45) | 59 / 86 (40) |
| `link`, a new one | 294 / 369 (46) | 406 / 762 (40) | 105 / 112 (45) | 123 / 166 (40) |
| `verify`, 100 new commits | 475 to 657 (46) | 225 to 235 (31) | | |
| `verify`, nothing new | 136 to 147 (46) | 60 to 64 (31) | | |
| `verify --full` | 5355 to 5897 (46 to 49) | 4147 to 4240 (31 to 34) | | |

An earlier "before" run of `show HEAD` gave 159 / 198 (load 42 to 51). A run of the "after" code before readers ended ahead of writes gave 73 / 84 (52) for `show HEAD`, 132 / 149 (59) for a new link and 353 to 410 (80) for `verify`. I looked into the 406 / 762 of run 1: ending an idle reader costs 0.7 ms, and runs 2 and 3 do not show it again, so I take it for the load of the disk.

- mutation check: `cargo mutants` on the changed lines of `crates/host/src`, both Gits. `reader.rs` and `held.rs`: 86 mutants, 57 caught, 10 timeouts (the mutant makes a read hang), 16 unviable, 3 missed. Two of the missed showed gaps; they are caught by tests that I added (`a_reader_that_lost_its_input_is_followed_by_another`, and a check in `records_that_cannot_be_read_name_nobody` that a blob over the limit is not asked for). The third is equivalent: `unwrap_or(-1)` for a process without a status and without a signal. Other files: 14 mutants, 10 caught, 3 unviable, 1 missed only because my filter left out the tests of `check`; caught with them.

## Not done / known gaps

- `show HEAD` is under 100 ms at its fastest in every run, but the median was 112 ms in one run of four, and it is not "well under" at a load of 35 to 70. I could not measure on a quiet machine. Nearly all of the time left is in Git (67 of 73 ms in run 2). On the fixture with a 30 MiB transcript and a small ledger the three runs gave 112 / 133, 54 / 58 and 112 / 189.
- Recording a new link took 105 ms at best, over the 100 ms of REQ-NFR-005, at a load of 40 to 59. Nine processes, three of them for the write.
- `sessions` over 100,000 links did not get faster, and `transcript` only a little: both read the whole ledger, which takes far longer than the process starts.

## Needs a decision

- ARCHITECTURE.md line 454 still lists `create_exclusive`. Recommendation: remove the line. 7.1 could also say that a reader ends before a write.
- REQ-NFR-005 for `show` and `link` should be measured on a quiet machine before it is called met.

## Out-of-scope observations

- The end-to-end suite found a fault in my first version: `leftovers_are_gone_after_the_next_write_and_foreign_files_stay` failed because its stand-in kills the program when a Git ends, and the reader only ended with the program. That is why readers now end before a write. I ran an import that is killed at each of its Git calls in turn, and every step is still reached. No end-to-end test was changed.
- `crates/cli/src/named.rs` (`ids_below`) still runs `ls-tree` itself; the file is not in the packet's list.
- My mutation runs left seven test processes behind, which I stopped by process ID. They are why `reader::child` has a watchdog thread and not only a bounded loop.

## Round 2

On current dev (`d0f1703`). Every program that this process starts and that can change the store now has no reader of this process beside it. The gate passes, after two red runs that are explained under "Evidence".

### What changed

- `crates/host/src/real.rs`: one function, `end_readers`, is called before each of these. The first two rows held already.

| What can change the store | Reader ends before it |
|---|---|
| `fast-import`, `gc`, `index-pack`, `update-ref` on the store (`store_io`, the drain's `gc --auto`, the transport's `index-pack`) | yes, since round 1 (`index-pack` through dev's `STORE_WRITERS`) |
| `remove_register` | yes, since round 1 |
| `fetch` and `fetch` alone on the code repository | new |
| `push`: an old Git in a partial clone can fetch during it | new |
| `spawn_detached`: this program in the background, which may drain | new |
| `ensure_store`: `git init` | new |
| `ls-remote`, and what `run` starts (`gh`, `glab`, `curl`, `ps`, version questions) | no, they do not change the store |

- A fault of round 1, found by a new test: after `discover_for_hook` moved a host to another repository, an open reader still answered from the first store. It ends there now. I know of no command that asks before it moves.
- `crates/host/tests/store/writers.rs` (new, to be staged): one list with a writer of each kind, and a check that every command of `STORE_WRITERS` is in it. For each: no reader runs when the writer starts, and the next question finds what it brought (both object formats). With a Git that kills its caller when a reader ends, no writer has started and the store is unchanged.
- `crates/cli/tests/cli/processes.rs`: the count for `drain`, and the corrected test below. `install/mod.rs`: `machine` is `pub`, for its `wait_for`. `reader.rs` and `host.rs`: comments only.

### Your merge

All four conflicts are right as you merged them. The early return for a question loses nothing: `lent` is only set after it, and only for writers, and a question never needs the objects of the code repository.

### `a_killed_program_leaves_no_git`

It was neither (a) nor (b): dev changed nothing here, my fixture was wrong from the start. Its transcript had no header line of the generic format, so `transcript` ended with status 2 and "is damaged, so nothing of it is printed", which is the right answer. The test passed only while the machine was slow enough for the program to be alive when it was killed. So in round 1 it was no evidence for acceptance 3; `reader::a_killed_process_leaves_no_reader` was.

A larger output would not have been enough: the program ends its Git before it prints. The test now holds the program with a Git that waits, once in a question that is not answered yet and once at `ls-tree` with an idle reader. It checks each time that the program and its readers are running before the kill. It also checks that no reader is open while the program prints. No step depends on a time.

It fails when a reader is left behind: with a mutant in which another process keeps the reader's input open, it ends with "waited for: every Git ends". (Removing the code in `Drop` would show nothing, because a killed process does not run it.)

### Readers on dev

Everything that goes through `Store` is recognised, from the drain, `doctor`, `repair` and `import` too. That is from reading the code; I counted only the commands in the table. Not recognised, each a fixed number of processes:

- `Store::is_ledger_newer` runs `cat-file blob <commit>:format`, once in a drain. I left it.
- `code.rs` and `drain/standing.rs` ask the code repository, which is not the store.
- `transport/fetch.rs` asks both object directories at once.

`named.rs`, `ids_below`: not changed. It is one `ls-tree` for any size of the register.

Processes on current dev, the same for every size tested:

| Command | Git 2.56.1 | Git 2.34.8 |
|---|---|---|
| `show HEAD` | 6 | 8 |
| `show <range>` | 10 | 12 |
| `sessions` | 5 | 6 |
| `transcript` | 7 | 8 |
| `link`, `unlink` | 9 | 11 |
| `verify` | 9 | 10 |
| `verify --full` | 8 | 9 |
| `drain`, nothing to do | 2 | 2 |
| `drain`, a new session and its commit | 15 | 17 |
| `drain`, one more commit of that session | 15 | 17 |

`drain` was counted with 1 and with 100 sessions in the register.

### Evidence

- gate: RESULT: PASS (the last of three complete runs). The two before it failed on one test, `install::serial::a_register_that_is_deleted_meanwhile_stays_away`; see "Needs a decision".
- end-to-end: 220 passed, 0 failed (debug build). An earlier run had one failure of my making: I rebuilt the program while the suite was using it.
- host tests and `processes::`: all pass with both Gits.
- tests first: before the change, three of the new tests in `writers.rs` failed for the expected reason.
- mutation check by hand: each of the six calls of `end_readers` removed, and `push` and `fetch` alone left out: 8 of 8 caught. I did not run `cargo mutants` in this round.
- not run: `nix flake check` and `nix build`, because the new file is not tracked yet.

### Needs a decision

- A race in dev, in `crates/cli/src/place.rs` and `install.rs` (not in this packet's files). Somebody deletes the register between the look at the store in `wait_while` and `try_lock`. Then `try_lock` makes the directory and the lock file again, `take_lock_of_hooks` takes that for a register without a store, and `init` installs hooks and ends with status 0. The test named above failed for this in two of three gates here and in 1 of 48 single runs; plain dev passed 48 of 48. With 100 ms of waiting put between the two steps, plain dev without my work fails in 41 of 48. Recommendation: a small packet for it. Until then a gate can fail on this test.

### Out-of-scope observations

- `is_ledger_newer` could ask the reader, which would save one process in each drain.

## Round 3

Two tests of the host that failed now and then: `writers::whoever_is_killed_after_its_reader_has_written_nothing` and `partial::a_push_from_another_clone_has_no_lock`. In both the test was at fault and the product is right, so only tests changed. They have different causes.

A run between 22:54 and 23:40 on 2026-12-24 counts for nothing here (the process table of the machine was full). I repeated everything that I had measured then.

### 1. `writers::whoever_is_killed_after_its_reader_has_written_nothing`

**The host.** It closes the input of its reader and then waits for the process that it started, with no time limit. Only after that it starts the writer. What it waits for is the process and not the pipe. A child that such a process left behind would not be waited for; `cat-file` on the store starts none.

**The window.** The stand-in sent the kill and ended. A process does not stop at the moment when the signal is sent: when the thread that waits is not the main thread, as in every Rust test, it can go on for a moment. A small program that does only this went on in 499 of 18,000 rounds. It never did when the main thread waited, nor when the killer stayed until its parent was gone (0 of 18,000 each).

**Both sightings fit.** The three objects in a pack are one of the fetches. The four loose objects that became one pack are the writer `gc --quiet`: with four loose objects it leaves exactly that. Git's automatic maintenance is turned off in every command that the host runs here. So the comparison of the store is the right one: it did find a writer at work.

**On purpose.** With a kill that lands 10 ms or 200 ms late the old test failed 6 of 6 times. With a kill sent from the background it also gave the picture that was reported: a clean log and a changed store.

**The change**, in `crates/host/tests/store/writers.rs`: the stand-in waits half a second before the kill, so that a host which does not wait for it shows itself, and then stays until its caller is gone, for a bounded time.

**It still catches a wrong host:**

| Broken by hand | Failed |
|---|---|
| `Drop` of the reader does not wait | 8 of 8 |
| `end_readers` does nothing | 5 of 5 |
| No `end_readers` before a fetch or push | 3 of 3 |

### 2. `partial::a_push_from_another_clone_has_no_lock`

**The cause.** No push and no child of the product had the lock. The first question of the test took the lock and gave it back by closing the file. A program that another test was starting at that moment had a copy of the open file until it ran, and with it the lock, so the second question found it busy.

**What the test said when it failed**, with the output that you asked for:
- In the whole suite, as it is: 2 failures in 6 runs. The loop had seen the lock free on its first question, after 2 and 5 ms. When `lsof` had run, half a second later, nobody had the file open.
- Alone, with 8 threads that start programs: 4 failures in 8 runs, with the same picture.

This confirms the auditor's reading. It is why fast runs failed more often: more programs start at the same time.

**The change**, in `crates/host/tests/transport/partial.rs`: `is_free` opens the file itself and releases the lock before it closes it, which counts for every copy. So a question leaves nothing behind, and one question is enough; the loop of 20 seconds is gone. Under the same noise it passed 8 of 8.

**It still catches a wrong host:** when every push takes the lock, this test fails. When no push takes it, three other tests of `partial.rs` fail.

**The same shape elsewhere:**
- `Clone::push` in `crates/host/tests/transport/main.rs`: a push from a partial clone asks for the lock once and does not wait, and a copy from the push before could answer `Store(Busy)`. This failed in 3 of the same 6 runs of the suite, in `partial::a_push_from_a_clone_that_lacks_something_changes_nothing_in_it` and `settings::settings_about_branches_and_objects_change_nothing`. Side by side under the same load, the second one failed 46 of 80 times with threads that start programs and 0 of 80 without. The helper now pushes again while the answer is `Busy`, for two minutes at most; nothing was done then. With it: 0 of 80 and 0 of 80. The tests that expect `Busy` use `push_with` and are not touched.
- `fetch.rs` and `killed.rs` ask three times for `Busy`. A copy cannot make them fail.
- Every other place in `transport/` and `store/` where a lock was given back before waits for it already (`hold`, `wait_until`).

**What a user would have seen:** nothing. The program starts its programs one after the other, and each start is over before it goes on, so no copy is left when it gives a lock back.

### One cause?

No. The first is a signal that takes effect a moment after it was sent. The second is an open file that a program inherits while it starts. The process that is killed in the first test runs one test alone, so nothing starts beside it.

### Evidence

- gate: RESULT: PASS, on the final tree. An earlier run of this round failed on one test of another crate, see below.
- the whole transport binary 10 times in a row, beside the gate: 10 of 10 pass (99 to 499 s).
- `writers::` 10 times in a row, both Gits: 10 of 10 pass.
- `crates/host/src` is as on dev.

### Needs a decision

None.

### Out-of-scope observations

- `install::drained::repair_does_not_bring_the_register_back_when_it_asks_again` (`crates/cli`) failed once in a gate, before the outage: the lock was asked for 4 times and not 3. Alone it passed 5 of 5. It has the same shape, a count of questions that a passing copy of the lock raises by one, but I did not show that. Not changed.

## Round 4

The tests of `crates/cli` that failed now and then under load. **No fault of the product was found, and no file of a product crate changed.** There are three causes, all in the tests.

| Test | Cause | Shown by |
|---|---|---|
| `install::drained::repair_does_not_bring_the_register_back_when_it_asks_again` | inherited copy of the lock file | noise; the reported `(4, 2)` came back |
| `pause::a_pause_waits_for_the_drain_that_runs` | the same | noise; the reported `Busy` for `Held` came back |
| `install::serial::uninstall_between_the_two_keys_of_a_hook_waits_for_init`, `install::drained::deleting_the_data_*`, `import::several_first_imports_make_one_store` | real time limit: the 10 seconds that a command waits for the lock | a slowed Git; an old log has the same message |
| `hook::git::a_push_of_many_refs_succeeds` | real time limit, in the test: an event had to be less than 600 s old | two old gate logs, both at that line |
| `killed::a_git_that_lost_its_writer_keeps_the_lock_until_it_ends` (in `crates/host`) | a signal that lands late | came back by itself once in 72; forced, it came at once |
| `install::serial::a_register_that_is_deleted_meanwhile_stays_away` | was the race in the product that M3-6d (`0f59228`) has repaired (corrected by the architect on 2026-12-25 from the agent's own answer: the row named M3-11, which is not worked yet) | with 100 ms put into the window: 0 of 40 fail, and 25 of 40 with the old line put back; it was 41 failures of 48 in round 2 |

### 1. The inherited copy

"Noise" is 6 threads of the same test binary that start programs. Runs with and without it went side by side.

| Test | Old, with noise | Old, without | New, with noise | New, without |
|---|---|---|---|---|
| `repair_does_not_bring…` | 1 of 60 failed | 0 of 60 | 0 of 80 | 0 of 80 |
| `a_pause_waits…` | 6 of 60 failed | 0 of 60 | 0 of 60 | 0 of 60 |

One failure in 60 is too rare for 0 of 80 to prove the repair of the first test. The new test `disturbed::a_command_is_not_told_of_a_lock_that_goes_at_once` shows it without chance.

Where the lock is open in the test process:
- `Disturbed` (`disturbed.rs`) runs the command in the test process on a host of its own, so each lock that the command takes and gives back is open there. `repair` gives it back and the drain asks at once. A busy answer made one request more, and the test deleted the register at the third request, which was then the one of the drain and not the one to pack.
- `pause.rs` asked once, right after a `pause` in the same process had given the lock back (lines 85 and 105 of the old file).

What changed:
- `Disturbed` asks again by itself when the lock is busy and the test did not say so. The command hears nothing of it, so `locked`, `pauses`, `calls` and `before_lock` no longer depend on other tests. That covers every test that counts requests. Its `pause` takes no time any more. A lock that the command itself keeps ends the test after two minutes.
- `take` in `main.rs` waits for a lock that was given back. It replaces three loops of the same kind and the two single questions in `pause.rs`.
- `a_lock_that_is_held_for_a_moment_is_waited_for` has a real holder and used `Disturbed`. It now uses the real machine, and the lock is held for 2 s and not 300 ms.
- The end of `a_pause_waits…` ("it did not keep the lock") could not fail, because the machine was gone by then. The machine now stays.

### 2. The time limits

With a Git that takes 3 s for `fast-import` and for each setting of a hook, the old `uninstall_between…` and `several_first_imports…` failed with "another gitregister command is running; try again." With 12 s, `deleting_the_data_waits…` failed too. The new ones pass in both cases. `deleting_the_data_is_final…` did not fail here with 12 s, so for that one the cause is read from the code. An earlier log (`.work/m36d-mut/mut4-cli.log`) has the same message for `uninstall_between…`.

- `World::run`, `World::start` (new) and the import test run a command again when it says that, as ARCHITECTURE 5.1 tells a person to. Each refusal must have taken the full ten seconds (at least 9.95 s) and printed nothing else, and after two minutes the test fails. So a command that does not wait is still caught.
- An event of the hook tests must now be from the time since the fixture was made. That is a closer bound than 600 s and does not depend on the load.

### 3. The late signal

The old test sent one kill to the writer and its Git together. When the Git died first, the writer went on for a moment and started another `update-ref` to discard its temporary refs. The stand-in stopped that one too, nobody killed it, and it had the lock: "waited for: the lock".
- The test from before round 1, 72 runs under load: 1 failed with exactly that, and 4 times a writer said that its Git was killed.
- With the writer killed 0.2 s after its Git, that test failed in its one run, at the same line.
- Since round 1 the kill is repeated, so the long wait was gone. With the late kill it still failed 4 of 4, on the leftovers after `update-ref`.
- `kill` now ends the writer first and waits for its end, and then ends the Git, which stands still meanwhile. 72 runs under load: 72 pass, and no writer went on.

My guess in round 1, that a signal misses a process that is just being started, was not confirmed: 0 of 4,000.

### Can it happen to a user?

No path of the product keeps a lock after it was given back.

- **Files.** `File::open` and `try_clone` open close-on-exec on macOS and Linux, so a started program loses its copy when it begins to run. Only a file given as a standard stream stays open.
- **`Command`.** It uses `posix_spawn` when it can, and fork and exec when, for example, the program is a bare name and `PATH` was set for the child. The product always names its programs by a path; the test helpers use a bare name.
- **Measured on macOS**, one thread, the lock given back right after `spawn` returned and asked for at once: 0 of 12,000 busy with a path. With a bare name 5 of 12,000, for 0.08 to 1.2 ms. So my sentence in round 3, "each start is over before it goes on", is not quite true for a fork.
- **Linux, not measured.** From what I know of the kernel, `spawn` can return there a moment before the close-on-exec files are closed. The program would need to give the lock back in that moment. Every request of a command is repeated after 50 ms, so the cost would be 50 ms. `doctor` asks once and could say "held right now".
- **Paths that hand the lock on.** Only the deliberate ones of D31: the Git that writes to the store has it as standard error, a fetch or a push as standard input. The host waits for that Git. What such a Git leaves behind keeps the lock on purpose, and automatic maintenance is off. By my reading of Git, helpers that stay in the background, such as the credential cache, do not get that input. I could not try a fetch with such a helper, because the hook for network commands refused it.
- **The drain in the background** is started only by hooks and `resume`, which have no lock then. Its streams are null. `lock::a_child_does_not_inherit_the_lock` covers it.
- **Threads.** The program starts programs from one thread only. That would change if a viewer with several threads took the lock.

### The same shapes elsewhere in `crates/cli/tests`

- Counts of requests or pauses in `drained`, `repair`, `import`, `link`, `pause`, `drain/*`: covered by `Disturbed`.
- One question after an unlock: only `pause.rs`. `status.rs`, `readers.rs` and `hook/mod.rs` also ask once, but nobody had that lock before.
- `World::hold_queue` gives the lock back by closing. Who asks next is a program that waits, so a copy costs it 50 ms.

### Each changed test on a product broken by hand

| Broken | Failed |
|---|---|
| `open_lock` makes the directory again | `repair_does_not_bring…`, `no_command_brings…`, `asking_for_the_lock…` |
| `repair` keeps the lock for the drain | `repair_does_not_bring…` |
| `pause` keeps the lock; `pause` does not wait | `a_pause_waits…`, both times |
| events with an old time | `a_push_of_many_refs…` |
| the lock is asked for once | 6 tests of `serial`, both `deleting_the_data_*`, `several_first_imports…`, `a_lock_that_is_held_for_a_moment…` |
| hooks change without the lock | 6 tests of `serial`, `deleting_the_data_waits…`, `the_data_is_deleted_only_when_asked` |
| `import` keeps the lock | `a_busy_lock_is_waited_for…` |
| the look at the lock always says held | `the_lock_is_free_or_held…` |
| the writing Git is not lent the lock | `a_git_that_lost_its_writer…` |
| `Disturbed` passes a busy answer on (the test machine, not the product) | the new test in `disturbed.rs` |

### Evidence

- gate: RESULT: PASS, twice, on the final tree.
- the whole cli test binary 5 times in a row, beside those gates: 5 of 5, 573 tests each, 493 to 720 s.
- Machine load 40 to 100 throughout. In a first mixed run of the old tests, two runs failed because my own build replaced the program at that moment. They are not counted.
- No product code changed, so there is no mutation run.

### Needs a decision

None.

### Out-of-scope observations

- `of_two_drains_one_does_the_work` still gives the second drain 300 ms to reach the lock. On a slow machine it passes without testing that (noted in QA-1).
