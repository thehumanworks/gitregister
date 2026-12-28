PACKET: M3-21-drain-order-and-news
STATUS: done
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-LINK-008, REQ-NFR-004, REQ-PRIV-004

All five parts of the design are built, and part 1 of round 2 (points 1 to 4). Part 2 of round 2 is not begun: it waits for its model. What follows after "Round 2, part 1" is the report of round 1, with the statements corrected that are no longer true.

## Round 2, part 1

### What changed

| Point | What it does now | Where |
|---|---|---|
| 1. When the whole store is asked | Only when a commit is to be decided in this round and a session can have made it. `core` says so in one function, `Matched::asks_store`. While commits only wait, a turn that ends costs what it costs on `dev`. `Matched::known` names the families that the round had looked at for a capture, and the shell says of those as well what the store has | `round/candidates.rs`; `crates/cli/src/drain/family.rs`, `look.rs` |
| 2. Size and damage | The store is asked in pieces of 10,000, however many sessions there are. A piece without an answer is halved until the damaged entry is alone, so that one hides only itself. The log says `drain-link damaged sessions=<n>` once in the drain | new `crates/cli/src/drain/pieces.rs`; `view.rs`, `round.rs`, `drain.rs` |
| 2. A fault of Git | An entry counts as damaged only when the question about it alone fails twice and the question about nothing has an answer. Otherwise the fault is Git's: halving stops, and each commit that a session can have made fails with a counted try. The other commits go on | `pieces.rs`; `Matched::answer` |
| 3. The extra drain | The transcripts grow in it too. The property holds for 200,000 cases. The extra drain is still needed: without it seed 3562 (size 1) fails | `crates/core/tests/drain/held_up.rs` |
| 4. `Looked::had_room` | It has a test: `a_transcript_that_failed_comes_before_one_that_was_read` | `crates/core/tests/drain/ends.rs` |
| 4. `is_kept` | The clause "a rewrite may stay when a newer version wrote `tried`" stays, with its reason in the table of changed expectations. Without it `two_drains_that_take_turns_decide_every_event` fails at seed 10, size 11 | `crates/core/tests/drain/properties.rs` |

**Three choices of mine**
- After 500 questions without an answer the store counts as one that does not answer (`MAX_FAILURES`). One damaged entry among 10,000 costs about 14 of them. With more damage than that a commit fails and is set aside after three tries; it is not decided without its session.
- `Family::parents` is new: who started each sub-session, by the ledger. The way up from a session (`Family::line`) took this from `stored`, which is no longer there for a round that decides nothing. The shell reads it from entries that it has asked for already, so it costs no command and no file. It also works past a session in the middle whose file cannot be read.
- A damaged entry of a session in the middle of a family hides those below it only when its own file is gone too. When the file is there, those below it are still found.

### Evidence

- gate: `RESULT: PASS` (`scripts/gate fast` on Linux, on the final code, all eleven lines ok). After it I only wrote this line into the report.
- `core --test drain`: 253 pass. `gitregister --test cli drain::`: 196 pass. Unit tests of the shell's drain: 38 pass.

| Test | Before | What it shows |
|---|---|---|
| `a_turn_that_ends_while_a_commit_waits_asks_nothing_of_the_whole_store` (CLI) | red on round 1: 18 commands of Git | 12 commands, 8 files read, 8 opened, for a session elsewhere and for the session of the commit. The same test on `dev` (`1594ff8`) gives the same three numbers. An entry of another session is damaged, and the log stays empty |
| `a_damaged_entry_hides_only_itself` (CLI) | red on round 1: no link | Three kinds of damage (no record, object gone, object that Git cannot read), each with and without a turn that ends in the same round. The commit has its link, and two rounds write one line |
| `a_commit_never_goes_without_its_session_for_a_fault_of_git` (CLI) | red on round 1: the commit is gone without its link | Each command of Git of the drain fails in turn, or the objects of the store are away from it on. The commit has its link or is still there, no entry is called damaged, and the next drain links it |
| Four unit tests in `pieces.rs` | new code | The size of a piece is a parameter (1, 7, 13 and 10,000). Every place of one and two damaged entries, a fault of Git from some question on, a store that is damaged everywhere |
| `nothing_is_asked_of_the_store_without_need` (`core`), written anew | not run on round 1; the question is another one | Turns end while a commit waits, and the store is asked once: for the decision |
| `the_store_is_asked_about_a_family_that_was_captured_in_the_same_round`, `a_commit_fails_when_the_store_cannot_be_asked`, `a_family_without_its_answer_about_the_store_is_a_failure`, `news_goes_up_past_a_session_whose_file_cannot_be_read` (`core`) | not run on round 1; the interface is another one | The other branches of points 1 and 2. Each fails when its rule is taken back |

`a_round_with_room_for_all_asks_for_what_it_needs` is unchanged and passes with the numbers of `dev`.

**Mutation by hand**, each in a copy, all caught:

| Taken back | Test that fails |
|---|---|
| `core`: the store is asked whenever a commit is queued | `nothing_is_asked_of_the_store_without_need` |
| `core`: what the store has of the known families is dropped | `the_store_is_asked_about_a_family_that_was_captured_in_the_same_round`, and one more |
| `core`: a fault counts as an empty answer; or all commits fail with it | `a_commit_fails_when_the_store_cannot_be_asked` |
| `core`: a missing answer counts as an empty one | `a_family_without_its_answer_about_the_store_is_a_failure` (this one survived first, and I wrote the test for it) |
| `core`: no `parents`; `Failed` had room | `news_goes_up_past_a_session_whose_file_cannot_be_read`; `a_transcript_that_failed_comes_before_one_that_was_read` |
| Shell: asks always | `a_turn_that_ends_while_a_commit_waits_asks_nothing_of_the_whole_store` |
| Shell: asks only for the sessions it knows; or gives nothing for the known families | `sub_vanishes`, `a_damaged_entry_hides_only_itself`, and one more each |
| Shell: goes on after a fault; or does not check that Git answers | `a_commit_never_goes_without_its_session_for_a_fault_of_git` |
| Shell: does not halve; or writes the line in each round | `a_damaged_entry_hides_only_itself` |

With pieces of one entry in the shell only the test that counts commands fails; every result is the same. I did not run `cargo mutants` again.

**More cases than the suite has**, on the code of part 1: `no_event_is_held_up` holds for 200,000. The other properties of `properties.rs` and `overlooked.rs` ran with 60,000 (`every_event_is_accounted_for` with its 1,500). All hold but one:

- `a_drain_in_turns_leaves_what_one_drain_leaves` fails at seed 45264, size 25. The code of round 1 (`48fa6fc`) fails at the same seed, so part 1 did not bring it. No link is lost: both ways of draining link the same commits to the same sessions. The rewrites of that case lead in a circle, and the reason of one copied link (`codex:three`) is `amend` in the one drain and `rebase` in the other. I did not trace which step chooses it. The test's comment allows one more link for a circle, but not another reason. The suite's 3,000 cases do not reach it, and round 1 did not run this property with more. I changed nothing.

### Checked by the lead

- The failure at seed 45264 of `a_drain_in_turns_leaves_what_one_drain_leaves` is older than this packet: the unchanged code and test of `main` (`1594ff8`) fail at the same seed and size.
- Cost of a drain, release builds, one after the other on the same machine, 1,500 sessions in the store, processor time (median of 7):

| Drain | `main` (`1594ff8`) | Round 1 | Round 2, part 1 |
|---|---|---|---|
| Decides a commit | 333 ms | 513 ms | 535 ms |
| A commit waits for a session that only its marker names, and a turn ends of a session that can have made it | 305 ms | 490 ms | 499 ms |

  The second line is no idle wait: the turn is news for the commit, so it is decided again, on `main` too. A turn that is no news for a waiting commit asks the store nothing (the counted test above). What is left is about 120 ms of processor time for each 1,000 sessions in a drain that decides a commit (5,000 sessions: 409 and 1,005 ms, measured on round 1).

### Not done, not verified

- Part 2.
- No store with more than 10,000 real sessions was drained, and the time of a store with much damage was not measured. The pieces are shown with the size as a parameter, and with a real store by the trial with pieces of one.
- `cargo test` as root fails in three tests that need a file nobody can read. I ran the tests as another user (`.work/_scratch/asuser`).

### Notes for the architect

- New files that Git does not track yet: `crates/cli/src/drain/pieces.rs`, `crates/cli/tests/cli/drain/whole.rs`.
- Not changed, seen while reading: a session that only a marker names and whose file is gone is looked at alone (`Family::alone`), so its sub-sessions whose files are gone as well are not considered.

## What changed

**The rules, in `crates/core/src/drain/`**

| Rule | Where | What it does now |
|---|---|---|
| `fresh-first` | `round/sessions.rs` (`had_room`), `crates/cli/src/drain/family.rs` | `core` tells the shell which sessions had room in an earlier round. The shell looks at what is required, then at the transcripts that had no room yet, then at the others. One that failed counts as one without room. The early return for a main transcript without room is gone |
| `until-read` | `round/commits.rs`, `round/candidates.rs` | Commits wait for the room of a session only until a round of this drain had it. The first commit that no round has judged asks for its transcripts once more, also when they had room before (D92 point 4) |
| `family-news` | `look.rs` (`line`), `round/news.rs`, `round/commits.rs`, `crates/cli/src/drain/news.rs`, new `crates/cli/src/drain/above.rs` | What is new of a session is news for the commits of every session above it, up to 16 levels |
| The last capture | `look.rs` (`stored`, `facts_of`, `gone`), `round/candidates.rs` (`asked`, `missing`), `round/decision.rs`, `crates/cli/src/drain/view.rs` | The shell gives both, the failure and what the store has, and `missing` is the one rule. `carried.failed` counts only while the session cannot be read in this round. A sub-session whose file is gone comes from the `parent` in the ledger |
| Item 90 | `crates/core/tests/drain/turns.rs` | A test. The code was right |

`crates/cli/src/drain/queue.rs`, `look.rs`, `look/facts.rs`, `round.rs` and `drain.rs` carry these through the shell. `facts.rs` got `SessionFacts::parent`, `progress.rs` got `Settled::looked`. `round/finish.rs` writes no log line for a file that no event asked for when the store had what was needed.

**Three choices of mine**
- `core` asks for the sessions above the silent ones (`Captured::silent`, `with_above`) only when a commit would otherwise be decided again for nothing. No promise needs it, as the modeler says; without it a commit that waits for a sub-session alone costs Git and a read in every drain.
- When a commit is to be decided, the question about the ledger's sessions asks for all of them, because an entry says who started a session and nothing says whom it started. (Round 1 asked while any commit was in the queue, and for at most 10,000. Round 2 changed both.)
- While capture is paused, a commit whose session cannot be read is kept, and no try is counted.

**Three faults that the properties or a second reading found, all corrected, each with a test that was red before**

| Fault | Whose | Test in `failures.rs` |
|---|---|---|
| What the store had of a sub-session won over what its file says, when one family had lost the file and another one had it | mine | `what_the_store_has_is_not_taken_for_what_a_file_says` |
| The news of such a sub-session did not reach a commit that was judged in the same round with the last capture | mine; seed 10775 of a run with 40,000 cases, not in the first 3,000 | `what_another_commit_reads_is_news_for_one_that_has_the_last_capture` |
| During a pause a commit was decided without a session whose file could not be read and whose event waited, and the link was lost | `dev` has it (run there) | `a_commit_waits_for_a_paused_session_that_cannot_be_read` |

## Evidence

- gate of round 1: `RESULT: PASS` (`scripts/gate fast` on Linux, on the tree of round 1, all eleven lines ok)

### Rule, test, and what failed before

"Before" is the scenario test on the unchanged product code of `dev`. "Taken back" is one change in the finished code, with the properties at the suite's 3,000 cases; the seed and size are what the property printed.

| Rule | Scenario test | Before | Taken back: property and seed |
|---|---|---|---|
| `fresh-first` | `held_up` | red: the other session's commit is not linked | `no_event_is_held_up`, seed 2, size 3 |
| `until-read` | `held_up`, `held_behind` | red | `no_event_is_held_up`, seed 2, size 3 |
| The first commit asks again (D92 point 4) | `held_behind` | red, also with only the flag changed | `no_event_is_held_up`, seed 15, size 6 |
| `family-news` | `news_elsewhere`, `news_meanwhile` | red: events 2, and 2 or 3, stay in the queue | `two_drains_that_take_turns_decide_every_event`, seed 131, size 12 (news goes to nobody above) |
| The last capture, file unreadable or gone | `vanishes` | red: no link | `no_link_is_overlooked`, seed 1432, size 33 |
| A sub-session whose file is gone | `sub_vanishes` | red: no link | `no_link_is_overlooked`, seed 2147, size 14 |
| The capture has to reach past the commit | `a_last_capture_counts_only_when_it_reaches_past_the_commit` (`core`) | not run | `no_link_is_overlooked`, seed 20, size 1 |
| `carried.failed` only while it cannot be read | `appears` | red: event 3 stays | `two_drains_that_take_turns_decide_every_event`, seed 1622, size 23 |
| `carried.failed` not dropped | none | not run | `no_link_is_overlooked`, seed 13, size 14 |
| Third place: a file that is found and cannot be read | `a_session_that_is_found_and_cannot_be_read_has_its_last_capture` (`core`) | not run | `no_link_is_overlooked`, seed 143, size 24 |
| Item 90, the condition of rewrites | `a_rewrite_does_not_wait_for_a_commit_that_a_killed_drain_decided` (`core`) | green, the rule was there | the old condition: that test fails |

- **`taken` and `newer` were green on `dev`.** They are guards. `taken` fails when `state/facts` counts without the store; `newer` fails when a turn forgets what waited in the turn before.
- **`family-news` has two halves**: the news that `core` passes on and the changed files that the shell finds. Each alone keeps `news_elsewhere` green. With both taken back both scenarios fail, as on `dev`. With the shell's half alone taken back `news_meanwhile` fails.
- **`appears`** was changed after its red run on `dev`, so I ran the new form against the old rule, put back in `decision.rs`. It fails.
- **The table was made with the finished code.** I first had a weaker `no_link_is_overlooked` that let five of the rules go without a failure. It now also says when a commit must fail and when it must not.
- Not every single half has a property that sees it. Without the sessions above in `Round::fresh` alone nothing fails: the commit is then decided one round later, and the result is the same.

### The properties

| Property | Cases | Outcome |
|---|---|---|
| `no_event_is_held_up` | 200,000 | pass |
| `no_link_is_overlooked` | 200,000 | pass |
| `two_drains_that_take_turns_decide_every_event`, without its limit | 200,000 | pass |
| `every_event_is_decided_by_some_drain`, without its exception | 200,000 | pass |

The seeds are 0 to 199,999, run once by hand on Linux on the finished code, all four together in 3,606 s. The suite runs 3,000 cases of each. A first run of the two new properties failed twice, and both were faults of the tests:
- `no_event_is_held_up`, seed 3562: a drain handles an event that says a session began again. Only from then on does every drain look at that session's file, so the next drain decides the commit. The promise of the model has no number of drains. The test now runs one more drain, in which the agent writes on as well (since round 2), when only commits are held up and a commit in the queue names a session that began again in this drain. None of the suite's 3,000 cases uses it (counted), and the rules taken back still fail at the seeds above.
- `no_link_is_overlooked`, seed 44078: in the test world a file's time came from its length alone, so a deleted file that was written again with the same length looked untouched. The time now depends on the content too.

The generators now have two worktrees, three levels of a family, markers and events of sub-sessions, a rebase in one worktree, files that become unreadable, vanish and come back, and a `tried` of a newer version.

Two limits of `no_link_is_overlooked` that a reader should know:
- It does not look at a round in which the state of a session with a waiting event could not be written. That is 13 % (11,980 of 92,560) of the rounds. See "Needs a decision".
- A sub-session whose file is there and whose parent's file is gone counts as gone, so the last capture decides. The model has two levels and says nothing about it.

### Room for all

`a_round_with_room_for_all_asks_for_what_it_needs` counts the commands of Git, the files read and the files opened in four drains. The numbers are those of `dev`: (7, 10, 11), (19, 9, 10), (19, 8, 9), (12, 8, 9). **The time is not the same.** The number of commands is (6 of Git for one commit), but the one question about the ledger's sessions now asks for all of them. I measured one commit with one candidate session, 30 pairs in turns, release builds, macOS on a busy machine; processor time with Git's included:

| Sessions in the store | `dev`: median (least) | Now: median (least) |
|---|---|---|
| 20 | 156 ms (104) | 216 ms (100) |
| 1,500 | 94 ms (86) | 207 ms (184) |

That is about 70 ms more for each 1,000 sessions. Since round 2 only a round that decides a commit pays it; I did not measure again. A build of the test profile gave the same (600 sessions: 71 and 115 ms; 1,500: 75 and 180 ms). It is the drain that runs in the background after a hook; the hook itself does not wait for it. See "Needs a decision".

### Changed expectations

| Test | Old | New | Reason |
|---|---|---|---|
| `late_starts` (CLI) | 2 rounds; events 1 to 3; bound (3, 3) | 3 rounds; events 1 to 7; bounds (1, 2) and (7, 3) | Named by the packet: the sub-agent writes on and a commit comes in each round. It still fails when the command takes every event |
| `a_transcript_that_grows_in_every_round_does_not_keep_the_drain_going` (CLI) | 2 rounds | 3 rounds | The sub-agent writes on too. Its transcript has the room of round 2 |
| The same (`core`) | 2 rounds, 2 reads | 3 rounds, 3 reads | The same |
| `what_was_read_before_is_not_enough_for_a_capture` (`core`) | event 21 stays for the next drain | one round does both | D92 point 4: the commit that nobody judged asks once more |
| `an_old_session_that_cannot_be_read_holds_up_no_commit` (`core`) | no link | a link when the store has the session, none when it has not | D82 point 2. The test world answers as the shell does now |
| `two_drains_that_take_turns_decide_every_event` | an excuse for files that fail | no excuse | Named by the packet |
| `every_event_is_decided_by_some_drain` | an excuse for sub-sessions named elsewhere | no excuse | Named by the packet |
| The same two (`is_kept`) | a rewrite that was judged and waits stays only when `tried` says so | it may also stay when a newer version wrote `tried` | Missing in the table of round 1. Nobody can write into the file of a newer version that a rewrite was judged (FORMATS section 6), so the test cannot read it there. The rewrite waits for its minute while its commit is not there, or for the commits before it |

When a newer version wrote `tried`, nobody can count failures (FORMATS section 6), so an event stays for as long as its transcript fails. In that case alone the first property lets every file be readable at its end.

### Mutation

`cargo mutants --package register-core -f 'crates/core/src/drain/round/*.rs' -- --test drain`: 288 mutants in all of `crates/core/src/drain/round/`: 215 caught, 61 do not compile, 12 missed. A second run took the changed lines of `facts.rs`, `look.rs` and `progress.rs`: 22 mutants, 7 caught, 10 do not compile, 5 missed.

To keep the run short, the properties had 100 cases in it (`unreached.rs` had all of its own). I then ran each of the 17 missed ones alone with all cases, and wrote six tests in `failures.rs` for them. 13 are caught now. `cargo mutants` makes none of the condition of item 90 (`round/rewrites.rs:115`). I put the old condition back by hand, and `a_rewrite_does_not_wait_for_a_commit_that_a_killed_drain_decided` fails.

| Still missed | Why |
|---|---|
| `look.rs:380`, `\|\|` to `&&` in `Family::gone` | Equivalent. A member would be given twice, and both callers take the first or ask whether there is one |
| `round/finish.rs:319`, `:326` and `:329`, in `Applied::note_settled` | Code of M3-20 that this packet did not change. They change only what counts as progress in a round. I tried one test for `:319`; it cannot work, because damaged files never fill a round. I did not prove them equivalent |

The six tests (round 2 wrote `nothing_is_asked_of_the_store_without_need` anew): `a_sub_session_whose_file_is_gone_gets_its_link`, `a_session_that_is_found_and_cannot_be_read_has_its_last_capture`, `a_last_capture_counts_only_when_it_reaches_past_the_commit`, `nothing_is_asked_of_the_store_without_need`, `what_the_event_of_the_main_session_reads_is_news_for_those_in_the_middle`, `a_commit_that_waits_for_nothing_is_decided`.

By hand as well: the pause that counts a try, and the sessions above a silent one each fail a test.

### What ran where

| What | macOS | Linux |
|---|---|---|
| `scripts/gate fast` | not run | PASS on the final tree |
| `core --test drain` | 248 pass, final tree | in the gate |
| `gitregister --test cli drain::` | 193 pass, final tree | in the gate |
| Clippy for both crates, format | clean, final tree | in the gate |
| End-to-end package | not run | 437 pass. After it only tests of `core` changed; `hooks` and `concurrency` passed once more on the final tree |
| 200,000 cases of four properties | not run | pass on the final product code. After it only tests of single cases were added |
| Rules taken back | yes, 3,000 cases | not run |
| Mutation | yes, one cargo at a time, in a temporary copy with this copy's `target` | began there; stopped because one build took six minutes |
| Time against the store's size | yes | not run |

The tests of `tests/e2e/tests/hooks.rs` that measure time, each run alone on Linux (whole test):

| Test | Time | Its limit |
|---|---|---|
| `a_hook_only_notes_what_happened` | 0.43 s | 10 s for four hooks |
| `own_files_of_a_program_that_is_gone` | 0.72 s | three times the work without hooks, and 20 s |
| `a_configuration_of_a_program_that_is_gone` | 2.89 s | the same |
| `added_lines_of_a_program_that_is_gone` | 2.68 s | the same |

One run of the gate before the last failed in `drain::turns::of_two_commands_that_wait_each_gets_its_turn_before_the_drain`: event 1 was still in the queue. I did not change that test. In it a drain waits for the lock with 200 real pauses of 50 ms while two imports work, and the machine was so busy then that a build took six minutes. It passed in the gate before and in the last one, and here. I take it for a limit of time under load and did not prove it.

## Not done / known gaps

- No new end-to-end case. The packet allows one and does not ask for it.
- `scripts/remote` is changed in this copy, and not by me. I left it.
- Four mutants are still missed (above).
- The guard hook refused two of my commands: a search whose pattern held the words of a commit command, and a look at the running processes whose pattern named a network program. I ran neither in another form.
- Not verified: a real agent, a family of three levels in the shell, a store with more than 1,500 sessions.
- The Mac's disk was full from 16:25 to 16:40. I repeated what fell into that time or ended at its edge: the trial of the open case below, a first measurement, and a first gate whose end never reached my log. The files that I wrote then are whole.

## Needs a decision

**1. A session's state cannot be written, and its capture fails, in the same round.** The event stays and is tried again by the next drain. But the later rounds of this drain do not know where the session works. A commit without a marker is then decided without it, and the link is lost for good. I ran this in the test world, here and on `dev`: both lose the link. The model has no step in which `state/sessions/` cannot be written, so I built nothing (D66).

(Corrected in round 2: the audit showed that the capture need not fail. A state that cannot be written is enough, on `dev` too. This is for part 2.)

*My recommendation:* treat it as a state file that cannot be read is treated. `Applied::answer` in `round/finish.rs` would add the event to `carried.unread_states`, one line. I tried it: the link is kept, and all 242 tests that `core`'s drain had with the one for this case pass. The cost is that commits of other sessions wait for the next drain as well. The model should get the step first.

**2. The time of a drain that decides a commit grows with the store** (the table under "Room for all"). An entry of the ledger says who started a session and nothing says whom it started, so a sub-session whose file is gone is found only by asking for all.

| Option | For | Against |
|---|---|---|
| Leave it, and give it to M7-1 (recommended) | Nothing more to build. Ordinary stores have hundreds of sessions, so the cost is tens of milliseconds in the background | A store of 10,000 sessions costs about 0.7 s for each commit, by the same rate; not measured |
| A state file that lists what each session started | The cost no longer grows | A new format in `state/`, one more file that can be lost or be old |

## Out-of-scope observations

- A sub-session is found by walking down from the main one through the files. When a file in the middle is gone, those below it are not found, although they are there. The last capture decides for them. This matters only for families of three levels.
- A commit that is decided in the same round in which another commit's marker names a session for the first time is decided without that session. The model does the same.
- `crates/cli/src/drain/queue.rs` has more than 1,000 lines and `crates/core/tests/drain/properties.rs` about 870. I put the two new properties into files of their own (`overlooked.rs`, `held_up.rs`).
- New files of round 1, committed since: `crates/cli/src/drain/above.rs`, `crates/core/tests/drain/overlooked.rs`, `crates/core/tests/drain/held_up.rs`, this report.
