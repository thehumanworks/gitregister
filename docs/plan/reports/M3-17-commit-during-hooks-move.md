PACKET: M3-17-commit-during-hooks-move
STATUS: done
REQS: REQ-CAPTURE-008, REQ-INST-001, REQ-INST-003

Round 2 (below) answers the audit. With M3-19 in the same tree the end-to-end tests pass without the repeat, so the packet is no longer `partial`. The sections before "Round 2" are the first report; where they differ, Round 2 counts.

## What changed

- `crates/cli/src/install/git_hooks.rs`, `git_hooks/directory.rs`: `init --hooks config` no longer deletes the hook files at once.
  - `prepare-commit-msg` and `pre-push`, one after the other: the file loses its bits, then the hook goes into the configuration. If the configuration cannot be written, the file gets its bits back and the run ends with status 1.
  - `post-commit` and `post-rewrite`: configuration first, bits after.
  - Then one wait of a second for all, and the deletion of each file that is still as it was left. `uninstall` uses the same code. An `init` that deletes nothing does not wait.
- `crates/cli/src/install.rs`: the message about lost bits names the command that took them (`init` or `uninstall`).
- `crates/cli/src/doctor/hooks.rs` (you allowed it): the new `warn`, words below.
- The rest of finding 4 of the M3-14 audit, for both commands: when a file with a line of somebody's own stays without its bits, the step now says so and gives `chmod +x '<path>'` (in JSON as `byHand`).
- Tests: `install/moved.rs` (new, 10 tests), one more in `install/passed_by.rs`, the end-to-end test of the move with both Gits, and the repeat you decided.
- Outside the packet's list: `crates/cli/tests/cli/disturbed.rs` (test helper) got two fields, `before_each` and `before_refusal`.

## Evidence

**Gate:** `scripts/gate fast`: RESULT: PASS, on the final code. An earlier run was red: my `doctor` warning also came up for one shared hook without bits, which an existing test rightly calls `ok`. The code was corrected, not the test.

**Numbers:** runs with a failed commit, commits in a loop, macOS, all agents at work. `init` always ran with Git 2.56.1, because 2.34.8 refuses `--hooks config`; the column says which Git committed.

| Committing Git, hook files | Before | Packet's order | Agreed order |
|---|---|---|---|
| 2.56.1, new | 60 of 60 | 0 of 60 | 0 of 60, 0 of 60 |
| 2.56.1, had run before | 2 of 60 | 37 of 60 | 3 of 200, 1 of 60 |
| 2.34.8, new | 60 of 60 | 0 of 60 | 0 of 60, 0 of 60 |
| 2.34.8, had run before | 0 of 60 | 1 of 60 | 3 of 200, 0 of 60 |

- Load: 28 to 44 before, 28 to 45 packet's order, 62 to 71 for the first number of the agreed order, 28 to 49 for the second, which is the final program.
- The gain is with new hook files. With files that had run before, failures are rare before and after, and these counts do not show an improvement.
- All failures with the agreed order (3, 3 and 1) are the same hook and words: `fatal: cannot exec '.git/hooks/prepare-commit-msg': Permission denied`, status 1.

**A commit in the window of `post-commit`:** the commit succeeds (status 0) and Git prints `fatal: cannot exec '.git/hooks/post-commit': Permission denied`. Seen with Git 2.56.1 only: 35 commits in 200 runs, 16 in 60 runs of the final program.

**Event once or twice:** when the file and the configuration both run, the queue holds two `commit` events, and they end as one link, the same as one event makes (`a_commit_in_the_middle_of_a_move_is_recorded_once`). In the window above only the configuration's hook runs, so I expect one event; I did not count the queue in those runs.

**Interrupted move:** `a_move_that_is_interrupted_is_named_and_finished` ends the program after each call that changes something.
- Between the two steps of `prepare-commit-msg` or `pre-push`, `doctor` fails with the outcome it already had: `not in effect: <hook> is not executable, so Git does not run it`, fix `gitregister init`.
- `init --hooks config` then ends with all four in the configuration and no file. Plain `init` ends with all four files with their bits and nothing of ours in the configuration.

**The other direction:** `init --hooks files`, 60 runs per Git, 0 failed: over the configuration (133 and 183 commits) and with somebody else's hooks in place (172 and 64 commits). Measured with the build that had the packet's order; nothing in that direction needed a change.

**End-to-end bound:** at most 3 of 12 runs in the window, as for `uninstall`. The worst case seen was 1 of 12. The move is tested with files that ran before in every run, and also with half of them new.

**The lock:**
- The unchanged M3-14 test against the program of `f6586db`: 2 of 9 rounds failed (load 23 to 53) with "another gitregister command is running; try again."
- In slow runs of 3 to 5 seconds, nothing held the lock for long. My reading is that the drains take turns with it and the command, which asks every 50 ms, loses. A full 10 second wait was not caught in the act. All the slow runs I looked at were with Git 2.34.8.
- Repeats since the test is final, 2 rounds: in the full run, three of the four cases with Git 2.34.8 (both `uninstall` forms and one move) were refused twice in a row, and the fourth (the other move) was refused once and then passed. The file alone, once more (load 46 to 56): passed, 0 repeats.
- The repeat is proven by a trial that is not in the tree: with the lock held for 11 s, 24 of 24 refused commands were run again and succeeded. With 25 s, both tests failed (run before the last correction of the condition for `init`; for `uninstall` nothing changed after it).
- A refused `init` has already printed its three lines about the existing register, so the test expects exactly those on standard output, and exactly your sentence on standard error.

**Mutations:** 18 by hand. 14 were killed at once. Two more are killed by tests I added (bits given back in a shared directory; a line added while the move runs). One showed a needless condition, which I removed. One is left and is equivalent: `doctor` never reaches the new warning with a file that runs, because "installed twice" comes first.

**Order of work:** the first version of the code was written shortly before its tests. The mutations and the end-to-end test against the old program (`died of signal 9`) show that the tests fail without it.

## Not done / known gaps

- Acceptance 5 is open for the reason at the top.
- The window that only Git can close remains, as the packet says.
- Shared directory (`core.hooksPath`): `doctor` warns only when all four hooks are in the configuration. If a move with `--shared-hooks` is interrupted earlier, one shared file can be without its bits and `doctor` says `ok`, since it cannot tell that from somebody's own choice.
- A line that somebody adds between the last look at a file and its deletion is lost with the file. That gap was there before.
- Linux was not measured (M7-4).

## Needs a decision

1. **The end-to-end tests until M3-19.** One repeat is not enough on this machine under load. Either accept M3-17 with this known failure and do M3-19 next (my recommendation: another repeat would only hide what M3-19 is to find), or allow more repeats until then.
2. **Text for ARCHITECTURE 5.9**, in place of the sentence that names M3-17:

> The move from own files to the configuration (`init --hooks config`, packet M3-17) takes the same steps, in an order of its own. Git 2.56 looks for the file of a hook, runs the hook of the configuration, and only then starts the file, so a file that loses its bits in between makes that start fail. `prepare-commit-msg` and `pre-push`, whose failure stops Git, are therefore moved one after the other: the file loses its bits first, and the hook goes into the configuration right after. When the configuration cannot be written, the file gets its bits back, that hook stays as it was, and the run ends with status 1. `post-commit` and `post-rewrite` go into the configuration first and their files lose the bits after, because a lost event is a lost link. Then `init` waits once for all of them and deletes each file that is still as it left it. The cost: a commit between the two steps of `prepare-commit-msg` gets no trailer, and a push between those of `pre-push` is not noted. A commit can run `post-commit` both ways; its event is queued twice and makes one link. When the file of `post-commit` loses its bits in that moment, Git prints `cannot exec '.git/hooks/post-commit': Permission denied` and the commit succeeds. Measured on macOS with commits in a loop: with new hook files 60 of 60 runs had a failed commit before and none of 120 after, with each Git; with files that had run before, 4 of 260 (Git 2.56.1) and 3 of 260 (Git 2.34.8) after, all of them `prepare-commit-msg': Permission denied`.

3. **The new outcome of `doctor`**, if you list it. I found no list of outcomes by name in FORMATS or ARCHITECTURE. Check `git hooks`, `warn`:
   - `the hooks are in effect in <config file>, and files that a move to there left are not deleted yet: <paths>; Git prints a hint about each that it passes by, because they are not executable`
   - fix: `gitregister init --hooks config`, with ` --shared-hooks` when `core.hooksPath` is set

## Out-of-scope observations

- For M3-19: with commits in a loop and Git 2.34.8, a person's command can miss the lock for more than 20 seconds (two waits of 10). The waiting is in `crates/cli/src/place.rs` (200 tries, 50 ms apart).

## Round 2

All seven findings are dealt with. After the change no commit lost its link: 0 of 1,990, against 12 of 2,286 with the program from before.

### What changed

1. **The lost event (MAJOR).** `init --hooks config` waits a second between writing `post-commit` and `post-rewrite` into the configuration and taking the bits of their files. Then it waits the second time, as before. It takes about 2.2 seconds when nothing else runs. The first wait comes only when Git can still start such a file: after an interrupted move there is one wait, and an `init` that changes nothing has none. The comment in `git_hooks.rs` now says what is true.
2. **A slow hook of the user's own:** confirmed, sentence below.
3. **`chmod +x` hint:** in JSON it is `command`, with `reason`, and no longer `byHand`.
4. **"Run … again"** names the way of the hooks: `gitregister init --hooks config --shared-hooks`, or as much of it as was given.
5. **`doctor`, hooks moved in part:** "prepare-commit-msg and pre-push are in effect in <config>, and the others in <directory>, …".
6. **`doctor`, lines of somebody else that Git does not run:** a new `warn`. The fix is `gitregister init --hooks config && chmod +x '<path>'`. You asked for the `chmod` alone. With that alone the file would run our lines too, everything would be noted twice, and the next `doctor` would fail. `init` takes our lines out first.
7. **Quoting:** a test with a path that has a quote, spaces and `$(…)`. It runs the printed command in `/bin/sh`.

### Evidence

**Lost links**, commits in a loop during the move, Git 2.56.1, hook files that had run before:

| Program | Runs | Commits | Without a link | Failed commits | Load |
|---|---|---|---|---|---|
| Before Round 2 | 160 | 1,283 | 8 | 1 | 28 to 52 |
| Before Round 2, random start | 45 | 1,003 | 4 | 0 | 57 to 38 |
| Round 2 | 140 | 1,532 | 0 | 9 | 26 to 55 |
| Round 2, random start | 45 | 458 | 0 | 1 | 38 |

- **Failed commits:** 9 in 140 runs against 1 in 160 looks worse. I have the message of 6 of the 10 failures of the new program: each is the known window of `prepare-commit-msg` (`Permission denied`). Round 2 does not change that step. In the 60 runs where I have the times, all 5 were the first commit, which starts together with the move; with a random start it is 1 in 45 runs. My reading is that the common start makes the difference; that is not proven.
- In 15 of the 45 random-start runs of the old program the move was refused the lock, so these runs were longer.

**Git 2.34.8**, 20 runs each: commits with a link during a move 372 of 918, before Round 2 44 of 425. In all others no way ran `post-commit`. The six of each set that I printed began after the first files had lost their bits; I did not look at the times of the rest. That is the limit that `init` announces: this Git runs no hook of the configuration.

**The test without load:** `a_commit_that_began_before_a_move_is_noted`. A real commit is held in `pre-commit` from before the move and let go in the first wait. Its event is in the queue before the bits go. It fails without the first wait.

**Finding 2, one trial per case, repeated:** with a hook of the user's own of 4 seconds in the configuration, `pre-push` and `prepare-commit-msg` failed both times with status 1 (`cannot exec …: No such file or directory`). It is a little wider than the audit says: a hook of 0.2 seconds that runs when the bits go fails too (`Permission denied`, once each). `post-commit` prints the line and the commit succeeds.

**Mutations:** 24 by hand. 23 are killed, 5 of them by assertions I added. One showed a condition that can never matter, which I removed.

**Gate and end-to-end:** as in the report of M3-19: PASS, and 239 of 239.

**Changed expectations of existing tests:**
- `install/moved.rs`: three tests expect two waits instead of one, and that the files of `post-commit` and `post-rewrite` keep their bits in the first.
- `install/moved.rs` and `install/machine.rs`: "run 'gitregister init' again" has the option that was given.

Test helper: `disturbed.rs` got `lacks`, a program that is not there.

### Not done / known gaps

- A commit that needs more than a second from its start to its `post-commit` still loses its link; see the sentences.
- Not measured: a `rebase -x` over the move, new hook files, Linux.

### Needs a decision

**Sentences for ARCHITECTURE 5.9:**

> `post-commit` and `post-rewrite` go into the configuration first, and `init` waits a second before their files lose the bits, because a Git reads the configuration once, at its start: one that began before knows only the file. Then it waits the second time, for all four, and deletes the files. The move takes about two seconds, once. What remains: a commit that needs longer than that second from its start to its hook (an open editor, a slow hook of the user's own, a long `rebase -x`) finds neither, and has no link until `scan` finds it.

> A hook of the user's own in the configuration widens the window of the other two. Git finds our file, runs the user's hook, and only then starts the file. A push or commit whose own `pre-push` or `prepare-commit-msg` hook is running when our file loses its bits or goes fails with status 1 (`cannot exec '.git/hooks/pre-push': No such file or directory`, or `Permission denied`). Run again after the move, it works.

**`status` counting twice:** worth half a sentence, and now for commits rather than for pushes. In the first wait both ways are there for a second, and 593 of the 1,532 commits above ran `post-commit` twice.

> Until the drain has handled them, `status` can count the event of such a commit twice; it becomes one link.

## Round 3

`init --hooks config` now also waits when every hook file has somebody's own line. With the real program, a commit that began before the move was noted in 30 of 30 tries, against 0 of 30 before.

### What changed

`crates/cli/src/install/git_hooks.rs`, `git_hooks/directory.rs`: the first wait depends on our lines in `post-commit` or `post-rewrite`, and no longer on a file that is ours alone. It comes when Git runs the file and `init` can take the lines out.

| Hook files | Waits | Why |
|---|---|---|
| All with somebody's line | 1 | For a Git that knows of our hook only by these lines. No file is deleted and none loses its bits, so the second wait has nobody to wait for |
| At least one of ours alone, and our lines in a post hook | 2 | The second is for the files that go |
| Lines that Git does not run, or damaged ones that stay | 0 | Nothing is taken from Git |
| A call added by hand beside our lines | 0 | The call stays, so Git still finds it |

### Evidence

**Real commits under a real move** (Git from the dev shell, new repositories, macOS; a `pre-commit` hook makes the commit slow; it starts 0.1 s before the move):

| Files | Commit takes | Noted before | Noted now | Move before, now |
|---|---|---|---|---|
| All with somebody's line | 0.3 s | 0 of 15 | 15 of 15 | 0.1 to 0.4 s, 1.1 s |
| All with somebody's line | 0.6 s | 0 of 15 | 15 of 15 | 0.1 s, 1.1 s |
| Somebody's line in the two post hooks | 0.6 s | 10 of 10 | 10 of 10 | 1.1 to 1.2 s, 2.1 to 2.3 s |
| All ours alone | 0.6 s | 10 of 10 | 10 of 10 | 2.1 to 2.2 s, 2.1 s |

- No commit failed, and none got its trailer twice, though `prepare-commit-msg` can run both ways in that second. Load 7 to 25.
- The second row group was safe before too, because the wait for the deleted files came first.

**Tests** (`install/moved.rs`): `a_commit_that_began_before_a_move_is_noted` runs a second time with somebody's line in all files. `a_move_that_only_takes_lines_out_waits_once` and `a_move_does_not_wait_for_lines_that_do_not_matter` hold the table above.

**Gate and end-to-end:** PASS, and 294 of 294; see Round 3 of the M3-19 report.

**Mutations by hand:** 6 on the changed condition, all killed.

**Changed expectation:** `an_init_that_deletes_no_file_does_not_wait` is now `an_init_that_takes_nothing_away_does_not_wait`. It holds: no wait when nothing changes, for a plan, and from the configuration to files, also those of a person. Its last case, lines taken out of a person's files, moved to the new test and waits once.

### Not done / known gaps

- `uninstall` is unchanged: it takes lines out without a wait. A commit under it is not to be noted any more.
- Not run on Linux.
