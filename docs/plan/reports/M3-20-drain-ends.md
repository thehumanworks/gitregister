PACKET: M3-20-drain-ends (after round 4: the end-to-end test on the Mac)
STATUS: done
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-LINK-008, REQ-NFR-004

**It is (b), the test.** The product links the second commit, without any further command. The test looked before the hook's drain was done. I changed only `tests/e2e/tests/drain_ends.rs`; nothing goes to the modeler.

**My earlier end-to-end runs did not show this, and I did not notice why.** The test starts `target/debug/gitregister`, and two different programs can lie there. `cargo build --workspace` puts an unoptimised one there (57 MB). `cargo test -p gitregister`, and also `scripts/gate fast`, replace it with one of the test profile, `opt-level = 1` (13 MB). The binary in `.work/m320` is of the second kind, and your acceptance used the first. For this test the first is about eight times slower.

## The cause

I ran the test as it was, with a temporary look at the disk and at the processes, and after the assertion's place it only watched. All rows are the unoptimised binary, on this machine:

| Run | Load (1 min) | The three commands took | Linked at the assertion | Linked, after the commit |
|---|---|---|---|---|
| 1 | 68 to 76 | 36 s | no | 48 s, no command helped |
| 2 | 58 to 69 | 35 s | no | 37 s, no command helped |
| 3 | 49 to 58 | 34 s | yes | at most 34 s |
| 4 | about 49 | 30 s | yes | at most 30 s |
| 5 | 48 to 64 | 36 s | yes | at most 36 s |

- One process, the hook's drain, has the lock all the time. `sessions` waits its ten seconds, says that the events could not be handled now, and answers. In run 1 both `drain` commands gave up as well.
- At the moment of the failing assertion in run 1: the register's log is empty, no drain has stalled, `tried` names only the person's commit, and the queue has the two commits. The hook's drain is at work.
- After that it ends by itself. `status` then shows 2 commits that wait for a transcript, 0 failed, and no stalled drain. Both wait rightly, for sessions that are open.
- The drain does no needless work. In the same queue inside the CLI tests it needs 3 rounds and reads the large transcript twice. It is slow because it computes: 20 s of processor time in the first 23 s.
- With the release binary, and with the one of the test profile, the commit is linked in 3 to 5 s and `sessions` does the work or waits for it.

## What changed

`tests/e2e/tests/drain_ends.rs`: after the three commands the test waits until the ledger has the link, then until nobody has the register's lock. Each wait has the harness's two minutes. It runs no command meanwhile. It does not use the number of waiting events, as `settled` does, because that number is already 2 before the commit is linked.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`)
- the end-to-end file with the unoptimised binary: 5 of 5 green before the gate, and 5 of 5 after it (61 to 66 s each)
- **The load was only 19 to 33 in those ten runs.** At a higher load I have one green run of the changed test (82 s); the load was 64 a few minutes before it and 72 a few minutes after, and I did not read it during the run. In the slowest run that I saw, the link came 48 s after the commit; the test now gives it about 155 s

**It still bites.** I put three other binaries in its place, all unoptimised, built in temporary directories:

| Binary | Result |
|---|---|
| The product before M3-20 (706e802): the real fault | red, "it never came to this: the commit is linked"; its drain was still going round after two and a half minutes, and I stopped it by its process ID |
| Today's product, with a drain that links and then never ends | red, "it never came to this: the drain ends" |
| Today's product, with no link for a commit in the second worktree | red, "it never came to this: the commit is linked" |

## Not done / known gaps

- Not run: the other end-to-end files, Linux, `scripts/gate full`.
- No series of five at a load of 40 to 90: the machine was quieter by then, and I did not add load of my own because others work on it.
- The 295 green end-to-end tests in my report of round 4 ran with the faster binary, and by the same reasoning probably those of round 3.

## Needs a decision

None for this packet.

## Out-of-scope observations

- **Which binary the end-to-end tests start depends on the last cargo command.** Other tests with a time limit can pass in one agent's copy and fail in an acceptance run for the same reason. One way out: give `[profile.dev]` the same `opt-level = 1`, so that both are alike. Another: a build directory of its own for the end-to-end binary. I tried neither.

---

# Round 4

PACKET: M3-20-drain-ends (round 4)
STATUS: done
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-LINK-008, REQ-LINEAGE-001, REQ-STORE-007

The fault of round 3 is closed. A drain now carries only the place of what waited into its next turn. Whether a commit still waits is what `state/tried` says at that moment, as in the model. When `tried` cannot be read, what was carried counts.

**The new property also found two older faults, which I did not fix** (point 5: nothing else changes). Each needs only one drain. In both, a commit goes on waiting because of a read failure that is already over, until the session's next news or the end of the commit's day. The link is late, not lost. See "Needs a decision".

## What changed

Everything is in `/Users/tomas/experiments/gitregister/.work/m320`, unstaged, on top of your index.

| Point | Change |
|---|---|
| 1. Commits | `Carried` (`crates/core/src/drain/queue.rs`) has a new set, `placed`: what waited in earlier turns, until the first round of this turn. `Carried::is_handled` asks `tried` about it, and `round/commits.rs` uses that. I did not take the auditor's two lines as they are: with one set for both meanings, `tried` would also be asked about what this same turn has just judged. `round/finish.rs` clears the set after a round |
| 2. Rewrites | `round/rewrites.rs` asks the same function, as the model does. See below |
| 3. Probes | Three core tests, and one with the real shell and Git |
| 4. Property | `two_drains_that_take_turns_decide_every_event` |

**Point 2, does the case exist for rewrites?** Another drain can take a rewrite's name out of `tried`: it does so when the judgement of the old commit fails. But nothing is lost by it. Every round looks in the queue for the old commit, and handles the rewrite when that commit is decided. So the change in `rewrites.rs` makes one rule for both and changes no result that I could find: with the old condition put back, all core drain tests and 40,000 cases of the property pass. `a_rewrite_follows_its_commit_when_another_drain_worked_between_two_turns` holds the outcome, not that line.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, about 25 minutes at a load of about 70)
- end-to-end: `nix develop -c cargo test -p e2e`, once: 295 passed, 0 failed
- the new property by hand: 100,000 cases, no failure. The suite keeps 3,000

### Tests added

| Test | Without the fix for commits |
|---|---|
| core `turns::what_a_killed_drain_noted_between_two_turns_is_news` | red, the commit is left |
| core `turns::what_a_killed_drain_noted_is_news_for_a_commit_without_a_marker` | red, the same |
| core `turns::what_a_drain_noted_that_gave_way_as_well_is_news` | red, the same |
| core `turns::a_rewrite_follows_its_commit_when_another_drain_worked_between_two_turns` | red, because its commit is left |
| core `turns::what_waited_waits_on_when_tried_cannot_be_read` | green; it guards the new code (next table) |
| core `properties::two_drains_that_take_turns_decide_every_event` | red at seed 677 of its 3,000 cases |
| CLI `drain::turns::what_a_killed_drain_noted_between_two_turns_is_news` | red, the commit is left |

In the CLI test the other drain is killed inside the test process: it unwinds at its first call after the event's file is gone. It is not a process that gets a signal.

All but `what_waited_waits_on_when_tried_cannot_be_read` have the line `// model: Drain.QuietQueueIsDecided`, so they belong in that row of `verification/models/README.md`. I did not edit it.

**What the property leaves out.** In it every transcript can be read and the store can be written. Commits that Git cannot answer for, pauses, rebases, sub-sessions, a small room and kills are in it. Without this limit it fails on the two older faults; its comment says so.

No expectation of an existing test changed. The helper `next` in `turns.rs` now asks for the next turn twice, as the shell does (when a turn ends and when the next begins). In `ends.rs` four helpers became public.

### Mutation check, by hand

| Break | Result |
|---|---|
| A carried commit counts as waiting whatever `tried` says | 5 core tests and the CLI test red |
| What was carried does not count when `tried` cannot be read | `what_waited_waits_on_when_tried_cannot_be_read` red |
| `placed` is not cleared after a round | the same test red |
| `placed` is lost when the next turn is asked for twice | the same test red |
| What was carried has no place of its own | `what_waits_gives_up_its_place_for_the_next_turn` and `unreached::commits_that_wait_for_their_pairs_hold_up_no_others` red |
| The old condition for rewrites | **survives**, see point 2 |

### The cost of point 3 of round 3

Measured once with a release build, a transcript of 34 MiB and a commit that waits for a session without events. The load of the machine was about 99, so the times are high; the counts are not affected.

| | Each later start of a drain | Git commands | Reads of the transcript | Lock |
|---|---|---|---|---|
| `captured/` is written | 0.06 to 0.12 s | 0 | 0 | 0 |
| `captured/` can never be written | 2.5 to 3.8 s, of which Git 0.6 to 0.8 s | 23 | 1 | 1 |

This confirms the auditor's count. It happens in the detached drain, not in the hook, but a command that reads waits for it.

## Not done / known gaps

- Not run: Linux, `scripts/gate full`, `cargo-mutants`, Git 2.34.8 by hand, two real processes for the new fault.
- The two older faults below.
- Decision 1 of round 3 (a sub-session that is captured under its own name) is still open.

## Needs a decision

**Two ways in which a commit waits although its transcript was captured.** I reproduced both in the core test world with one drain; the commit was still there after five more drains.

| | A. A failure is remembered too long | B. A fault passes and nobody says so |
|---|---|---|
| What happens | An event of a session fails (its file is not there yet). While the same drain works, the file appears and a later event of the session comes. The next round captures the session, but still calls it unread, so the commit waits. The next drain finds nothing new | A session was captured. Its file cannot be read for a while, a commit is judged in that time and waits. Then the file can be read again, unchanged, and no event comes |
| Cause | `is_unread` in `crates/core/src/drain/round/decision.rs` asks `carried.failed`, which lasts for the whole drain. It is so since 727ad3e | The commit is named in `tried`, and an unchanged transcript is no news |
| The model | The code differs: `Decision` asks only whether the transcript can be read now | No scenario has it: in `Broken` the fault passes too, but that session has ended, so no commit waits for it |
| Remedy | Drop `carried.failed` from `is_unread`. As a trial, taken back since: every other core drain test passes, and the wider property (with these faults in it) goes from failing at seed 1141 to failing at seed 46815, which is B | Do not name a commit in `tried` that was judged with an unread session, or accept it. Not tried |

My recommendation: fix A in a small packet of its own, and let the modeler look at B first. When both are settled, the limit in the new property can go.

## Out-of-scope observations

None beyond these.

---

# Round 3


PACKET: M3-20-drain-ends (round 3)
STATUS: done
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004, REQ-LINK-008, REQ-REDACT-003, REQ-QUERY-006 (ARCHITECTURE 5.1 as reworded by DECISIONS D73)

The six points of round 3 are built, and the fast gate and the end-to-end package pass. §5.1 could be built as it is written, and the code needs no step that the model does not have.

Three things to know before you accept this:

- **The sharper property found a gap that this round does not close.** A commit that waits for a sub-session can stay until its day is over, although the drain has captured that sub-session. The link is not lost, only late. It was so before, the model leaves it out, and I changed nothing (decision 1).
- **Two scenarios need care when you read "red first".** `Recreated` was green from the start, because round 2 made its change. My first `BetweenSecrets` was red for a wrong reason, so I wrote it again. Both were then shown red by a hand break.
- **Two product files are outside the packet's list**: `crates/core/src/detect/custom.rs` and `crates/core/src/capture/rules.rs`. The secrets cannot be compared without an equality there. It is derived and nothing else changed in them.

## What changed

Everything is in `/Users/tomas/experiments/gitregister/.work/m320`, on top of round 2 and not committed. Git does not track the new file `crates/cli/tests/cli/drain/scenarios.rs` yet.

| Point | Change |
|---|---|
| 1. Secrets | `Around::go_on_from` (`crates/cli/src/drain/round.rs`) compares the rules with their secrets, the size limit, the excludes and the worktrees. `has_new`, `Before.events`, `Queue::names()` and `Remembered::outlasts` are gone. What is printed of the rules still shows no secret |
| 2. Readers | In `crates/cli/src/drain/queue.rs` a file that came after a reader's first look gets no place in a round. `Found::is_later` says that there is one, and the command then says that events wait |
| 3. No `captured/` file | `crates/cli/src/drain/news.rs`: a silent session that a marker names counts as changed when its file is missing, damaged or of a newer version. A transcript that is gone is still no news |
| 4. Full batch | `Carried::for_next_turn` (`crates/core/src/drain/queue.rs`) carries the commits that waited |
| 5. The property | `every_event_is_decided_by_some_drain` follows the model's `KeptOnPurpose`. That `tried` calls a commit decided is no reason any more |
| 6. Tests | below |

When only the write of `facts/` fails, nothing more was needed: `captured/` is there then and still tells that the transcript grew.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, about 40 minutes at a load of 45 to 200)
- end-to-end: `nix develop -c cargo test -p e2e`, once: 295 passed, 0 failed
- 200,000 generated cases by hand for each of `every_event_is_decided_by_some_drain` and `a_drain_is_bounded_however_the_transcripts_grow`: no failure. The suite keeps 3,000 of each

### Tests added

The five scenarios are in `crates/cli/tests/cli/drain/scenarios.rs`, with real Git and real files:

| Test | Before its change |
|---|---|
| `between_secrets` | Red with the old rule put back by hand: the store had only the snapshot with the second secret. My first version failed because it asked that the old snapshot goes; §5.3 keeps it until `scrub` |
| `late_starts` | Red: "the drain does not end: more than 2250 calls" |
| `silent` | Red when the drain ended after `tried` and before `captured/`: the next one read nothing |
| `full_batch` | Red: 10,001 events were left and not 10,000 |
| `recreated` | Green since round 2. Red when both guards of round 2 are taken out (beginning anew, and asking the store). With one of them it stays green |

The two that the model asked for, and two smaller ones:

- `properties::a_drain_is_bounded_however_the_transcripts_grow` (core): any queue, any failure, transcripts that grow between and during the rounds, up to two events that come meanwhile, with and without giving way. It asserts at most `3 × events + 2 × sessions + 1` rounds.
- `together::a_hook_returns_while_somebody_has_the_lock` (CLI): the test holds `lock` while an agent's hook and a hook of Git run, and lets go only after they returned. Then the drains that they started have to empty the queue. No time is measured.
- `turns::what_waits_gives_up_its_place_for_the_next_turn` and `turns::rules_are_the_same_when_their_secrets_are` (core).

### Existing tests that I changed

| Test | Change and reason |
|---|---|
| CLI `named::a_file_that_says_nothing_is_no_news`, now `a_transcript_that_nothing_compares_is_news` | Point 3: with no `captured/` file, a damaged one or a newer one the commit is settled by the next drain. "Gone" and "damaged state" are as before |
| CLI `turns::a_transcript_is_read_once_in_a_drain_that_gives_way` | Point 1: with a secret that stays the same it is read once and not twice. New row: another secret, read twice |
| CLI unit test `queue::what_was_there_at_the_first_look_is_known` | Point 2: what comes later gets no place |
| CLI `counted::news_for_a_thousand_commits_costs_what_news_for_one_costs` | The expectation is the same. The session now says once that it stopped, or point 3 would decide all commits in one round and the test would lose its subject |
| Core `news.rs` (its cases) | The same reason. The cases without such an event stay, and cases with it are new |
| Core `turns::rules_that_nobody_can_compare_count_for_the_events_that_were_there` | Replaced by `rules_are_the_same_when_their_secrets_are`: its rule is gone |
| Core `world.rs` (the test world) | Follows points 1 and 3, and looks at a file once in a round, as the shell does (`Looker::seen`) |

### Model lines

Every invariant that you named has its `// model: Drain.<name>` line. These rows of `verification/models/README.md` need new names; I did not edit that file:

| Invariant | Tests to add to the row |
|---|---|
| `ADrainEnds`, `ADrainIsBounded` | core `properties::a_drain_is_bounded_however_the_transcripts_grow`; `ADrainEnds` also CLI `scenarios::late_starts` and the unit test `queue::what_was_there_at_the_first_look_is_known` |
| `QuietQueueIsDecided` | CLI `scenarios::silent`, `scenarios::full_batch`; core `turns::what_waits_gives_up_its_place_for_the_next_turn`. The remark that `is_kept` does not see lost news is out of date |
| `NoEventIsLost` | CLI `scenarios::between_secrets` |
| `NoLinkWithoutItsSession` | CLI `scenarios::recreated` |
| `AHookNeverWaits` | CLI `together::a_hook_returns_while_somebody_has_the_lock` |
| `AnAnswerSaysWhatItLacks` | CLI `scenarios::late_starts` |

The sentence there that no test has its line yet is out of date too.

### Mutation check

15 breaks by hand, each restored. All are caught by the tests named here, among others.

| Break | Caught by |
|---|---|
| rules always the same | `between_secrets`, `a_transcript_is_read_once_...` |
| rules never the same | `a_transcript_is_read_once_...` |
| what comes later gets a place | `late_starts`, the unit test |
| a reader does not say that later events wait; nothing counts as later (2 breaks) | `a_reader_does_all_that_waited_when_it_began`, `a_reader_does_not_wait_for_the_end_of_a_stream` |
| a missing `captured/` is no news, in the shell | `silent`, `a_transcript_that_nothing_compares_is_news` |
| the same in the test world; a round hears no news from the disk (2 breaks) | `every_event_is_decided_by_some_drain` |
| news from the disk is not used when a commit is judged | `news_from_the_disk_counts_once_in_a_drain`. The property does not see this one: the round reads the transcript all the same, and that is news too |
| a snapshot is told to no commit | the same property and seven tests of `news.rs` |
| what waited is not carried | `full_batch`, `what_waits_gives_up_its_place_...` |
| no beginning anew | `turns::what_is_stored_in_a_new_register_is_news` |
| neither guard of round 2 | `recreated` |
| a drain never stalls | `a_drain_is_bounded_...` and two tests of `ends.rs` |
| a hook runs its drain itself | `a_hook_returns_while_somebody_has_the_lock` |

At first only a test of `news.rs` saw two of these breaks (no `captured/` file in the test world, no news from the disk) and the property did not, because its generator made that case too rarely. In half of its cases a drain now runs once more and transcripts then grow with nobody telling, and both are caught.

## Not done / known gaps

- I did not run `scripts/gate full`, a Linux build, TLC beyond what the fast gate runs, or a hand trial with release binaries in this round.
- **A cost of point 3**, from reading the code and not measured: when a marker names a silent session and `captured/` can never be written (a transcript of which only the start is there, or a file of a newer version), every start of a drain takes the lock and looks again until the commit's day is over. Before, such a start asked nothing.
- With secrets that change between two turns, a session is captured again. When its sub-agent has no room beside it, the drain ends stalled, and the next drain does the rest (from reading the code). `between_secrets` therefore looks at the store after a second drain.

## Needs a decision

1. **Should a commit hear of a sub-session that was captured under its own name?** The case: commit A can be by session S and waits for S's open sub-session T. The marker of commit B, in another worktree, names T, so a drain captures T when it grows. A is not decided again, because only sessions that A itself knows as candidates count as news for it, and A knows T only through S. A waits for the next event of S or for its day's end, which decides it. §5.2 speaks of "a session that was open in the worktree", which T is not for A, so I read the text as not covering this. In the property it is written down as an exception. I recommend a small packet with the case added to the model; it needs no change here.

## Out-of-scope observations

- A commit also waits when the event of its session was set aside after three failures, until `repair`, the next event of that session or the day's end. This is the model's `broken`, and the property says so.
- The two seeds beyond 3,000 at which `a_drain_in_turns_leaves_what_one_drain_leaves` fails (round 1) were not looked at again.

---

# Round 1

PACKET: M3-20-drain-ends
STATUS: done
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004, REQ-LINK-008, REQ-CAPTURE-010, REQ-QUERY-006 (ARCHITECTURE 5.1, "A drain ends")

Every drain ends, and every event is decided by some drain. The audit's shape without a fault takes 4 s with the built binary, and the old binary was still running when I stopped it after 30 s. "The drain ends" and "every event is decided" each held for 200,000 generated cases.

Three things to know before you accept this:

- **I count one thing as settled that ARCHITECTURE 5.1 does not list**: a round had room for a transcript for the first time in this drain, also when it stored nothing. Without it the second and third rule contradict each other (decision 1).
- **A commit is not judged over several rounds, because it does not need to be.** The transcripts of one commit are read whatever the room is, today and after this change. So one commit with two transcripts of 40 MiB is decided in one round, and that round holds 168 MB (decision 2).
- **The end-to-end test costs 56 to 75 s** on this busy machine, because the end-to-end suite runs an unoptimised binary on 34 MiB.

## What changed

Everything is in the copy `/Users/tomas/experiments/gitregister/.work/m320`. The change applies to `dev` at `e27e963` (`git apply --check`); I built and tested it only in the copy. Git does not track the four new files yet: `crates/core/src/drain/progress.rs`, `crates/core/tests/drain/ends.rs`, `crates/cli/tests/cli/drain/ends.rs`, `tests/e2e/tests/drain_ends.rs`.

Core (`crates/core/src/drain`):

- `progress.rs` (new): `Settled`, what a drain did for the first time, over all its turns. It notes a bounded number of things for each event, session and damaged file. A drain goes on only after a round that noted one, so the queue bounds the rounds. There is no round limit and no time limit.
- `round/finish.rs`: a round that could not do all of its work and settled nothing ends the drain. `Ended::is_stalled` says so, `is_unread` is set, and the log gets `drain-queue stalled events=<n>`. No try is counted.
- `round/commits.rs`: news from the disk counts once in a drain for a commit that has waited (`Carried::waited`).
- `round/candidates.rs`: the commit whose transcripts are read whatever the room is, is now the first one that no round of this drain has judged. It was the first of the batch, so a commit that was judged again and again could take the room of those after it.
- `look.rs`: `Remembered`, which was `to_know` in the shell, so that the shell and the model of the tests use the same rule. New answer `Looked::Remembered`: there is no room for the transcript, but an earlier round read it. Its facts are enough to judge a commit. When the commit is linked to that session, it waits for a round that has room (`round/decision.rs`), and so does a capture (`round/sessions.rs`).

Shell:

- `crates/cli/src/drain.rs`: ends when core says so, also when an event came during that round. What a turn learned of transcripts is kept for the next turn, unless the rules, the size limit, the excludes or the worktrees changed. It is never kept when the user has configured secrets.
- `crates/cli/src/drain/family.rs`: a transcript that a commit must have is looked at again when the same round had no room for it before.
- `crates/host/src/log.rs`: names the kinds of the log, and has `stalled` now. `status` prints any kind as it is (`crates/cli/src/status/last_failure.rs`), so nothing changed there.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, 21 min 52 s at a load of 22 to 33)
- whole end-to-end suite: passes, 295 tests, 8 min 7 s with the build; the new one took 55.9 s there and 75.1 s before
- before the change: both core tests of the audit's cases failed with "the drain does not end", and so did both tests with real sizes, at their limit of 120 s. The commit with two transcripts of 40 MiB already passed.
- 200,000 cases by hand (seeds 0 to 199,999) on the final code: `every_event_is_accounted_for` and `every_event_is_decided_by_some_drain`, 311 s for both. That a drain in turns ends also held for 200,000 cases; that run was before the last changes to the tests and the rename of one method.

### Acceptance

| # | Test |
|---|---|
| 1 | `ends::a_commit_that_waits_does_not_hold_up_a_commit_in_another_worktree`, `ends::a_drain_whose_states_cannot_be_written_ends` |
| 2 | The generator has a second worktree in half of the cases, room for one transcript in half, and a sub-session. The suite keeps 1,500 cases |
| 3 | `properties::every_event_is_decided_by_some_drain`: after at most `1 + 4 × events` drains one changes nothing, and what is left is checked to be there on purpose. In a run before the last change to that test, no case needed more than 8 |
| 4 | `ends::a_transcript_that_grows_in_every_round_does_not_keep_the_drain_going` in core and in the CLI: two rounds, the log line, `status`, `queueNotRead`, and the next drain does the event |
| 5 | CLI `ends::a_drain_with_two_worktrees_ends`, `ends::a_reader_with_two_worktrees_answers`, `ends::a_commit_with_two_large_transcripts_is_decided_in_one_drain` |
| 6 | `tests/e2e/tests/drain_ends.rs`. I did not run this test against the old binary; the hand trial below has the same shape and did hang there |
| 7 | The tests of an idle start are unchanged and pass (for example `scenarios::a_waiting_commit_costs_nothing_until_there_is_news`). The number of rounds: `round::little_room_takes_more_rounds` (3), `round::a_family_is_captured_in_parts` (5), CLI `turns::a_reader_does_all_that_waited_when_it_began` (2), all unchanged |

In item 4 the agent writes before each `fast-import` (`meanwhile`) and not in `after_read`. A file that changes while it is read is read three times and then counts as unreadable, which is another case.

No expectation of an existing test changed. The generator of `properties.rs` did, as the packet asks, and the closed list of log words has one more.

### Tests with real sizes, each run alone at a load of about 33

| CLI test in `drain::ends` | Seconds |
|---|---|
| `a_commit_with_two_large_transcripts_is_decided_in_one_drain` | 7.3 |
| `a_drain_with_two_worktrees_ends` | 14.6 |
| `a_reader_with_two_worktrees_answers` | 14.8 |
| `a_transcript_that_a_commit_must_have_is_looked_at_again` | 5.3 |
| `a_transcript_that_grows_in_every_round_does_not_keep_the_drain_going` | 15.3 |

Each has its own limit of 120 s, which the test's machine checks before every call. (Round 2 replaced it with a count.)

### Mutation check

19 breaks by hand, each restored; all are caught.

| Break | Caught by |
|---|---|
| rule 1 removed | `news_from_the_disk_counts_once_in_a_drain` |
| rule 2 removed; a second store counts as settled; turns forget what is settled | `a_transcript_that_grows_in_every_round_...` (core) |
| `known` dropped in the shell; turns forget it; kept over other rules, another limit or other excludes (5 breaks) | `turns::a_transcript_is_read_once_in_a_drain_that_gives_way` |
| core remembers nothing of what was not stored | `what_was_read_before_is_enough_for_a_commit_without_a_link` |
| a link, or a capture, without the bytes (2 breaks) | `what_was_read_before_is_not_enough_for_a_link`, `..._for_a_capture` |
| no priority for a commit that was not judged | `a_commit_that_is_judged_again_does_not_take_the_room` |
| a first look counts nothing | `what_the_store_has_already_does_not_end_the_drain` |
| turns forget which commits waited | `news_from_the_disk_counts_once_in_a_drain` |
| waiting commits in a full batch count nothing | `round::a_full_batch_of_waiting_commits_does_not_hold_up_the_rest` |
| a stalled drain does not say that events wait; the shell goes on when stalled | `a_transcript_that_grows_in_every_round_...` (core, CLI) |
| a required transcript is not looked at again | `a_transcript_that_a_commit_must_have_is_looked_at_again` |

Two of them, the priority and the last one, first survived. I rewrote their tests, and both are caught now. I did not break the comparison of the worktrees between two turns.

### Hand trial with release binaries, real Git, 34 MiB, stopped after 30 s

| Shape of the audit | This change | Before |
|---|---|---|
| without a fault: `sessions` | answers in 3.9 s, the commit is linked | no answer |
| a line every 0.3 s, two commits in two worktrees | quiet after 8.7 s, two drains, each with a `stalled` line | still running |
| a line every 0.3 s, one `Stop`, one sub-agent | quiet after 2.7 s, one `stalled` line | still running |

`status` shows `drain-queue: stalled`. A reader during the writing answers in 2.7 to 4.2 s and says that events wait. After the writing stopped, the next command did the rest. The scripts are in `.work/_scratch/m320` (`trial.py`, `mutate.py`).

## Not done / known gaps

- "What a round has learned of a transcript for a commit is not read again in this drain" holds when there is no room for the transcript. When there is room and the store does not have it, it is read again, as before. Otherwise an ordinary queue would take other rounds.
- With configured secrets nothing is kept between two turns, because nobody can tell whether they are the same. From reading the code (not tried), such a drain can end stalled where one without secrets goes on, and the next drain does the rest.
- When a stalled round also left out events because its batch was full (more than 10,000), the number in the log line does not include them.

## Needs a decision

1. **Add to the list of what a round settles: "or a transcript is looked at for the first time in this drain".** Take a session with four sub-sessions that the store already has, and a user who configured secrets, so that nothing says they are unchanged. Each round has room for one of them, finds it unchanged and stores nothing. By the list as written the drain ends there, and every later drain ends at the same place. The bound stays: once for each session. I recommend the addition. The same holds for two smaller cases that the code counts once: a session event that is kept for the first time (capture paused), and a waiting commit that gives up its place in a full batch.
2. **Say in the third rule that the transcripts of one commit are read together, whatever the room is.** The rule says "one transcript after the other", and the text before it says that a round holds at most 64 MiB. Judging one commit over several rounds needs more than carried facts: the bytes of every linked transcript have to be there to be stored. I stopped there, as you asked. The cost of the present way is memory: 168 MB for two transcripts of 40 MiB, and more with the limit of 128 MiB for each.

## Out-of-scope observations

- `a_drain_in_turns_leaves_what_one_drain_leaves` passes with its 3,000 cases, but with the new generator it fails beyond that, at seeds 4948 and 45264. At 4948 an event that had failed before only waits in the one drain and fails in the next turn; the comment of the test allows that and its assertion does not. At 45264 rewrites that lead in a circle give a copied link another label (`rewrite:amend` or `rewrite:rebase`). In both, the drain and the drain in turns do the same rounds and reads, and nothing I changed takes part in the difference. I did not run these seeds on the old code.
- A drain reads the configuration before it waits for the lock. A setting that changes while it waits, such as a new secret to redact, does not count for that turn. This was so before.
- The older test `drain::killed::a_drain_in_which_a_call_fails_is_completed_by_the_next_one` takes more than 60 s here.

---

## Round 2

Both findings of the audit are fixed. What a drain keeps between two turns is now checked against the store, a register that was made again starts the drain anew, and a drain with configured secrets goes on after it gave way.

### Finding 1: what one turn keeps for the next one

The probe is now `turns::what_was_stored_in_a_register_that_is_gone_is_stored_again` in the CLI tests. It failed on 001318f and passes now.

- **The fix.** A remembered "the store has this transcript" counts only while the ledger has that snapshot as a current one and its files are in the store. Otherwise the transcript is read again. When there is no room for it, its facts can judge a commit but link none.
- **The register itself.** Two more cases came out of the search below, and the check of the snapshot does not catch them. So a turn also compares when the store was made (the time of `store.git/HEAD`, which Git writes once). When it differs, nothing is kept and the drain begins anew, as the queue is a new one too.

What the next turn keeps, against everything a gitregister command can do while the lock is away:

| Kept | Can it become untrue? | Test |
|---|---|---|
| The store has the transcript | Yes: the register is made again, or the snapshot is lost or replaced | the probe; `turns::what_the_store_has_lost_between_two_turns_is_stored_again`; core `turns::what_the_store_had_counts_while_it_has_it` |
| The transcript is left out for `register.exclude` | Yes: a relative name was excluded for a directory that only the deleted register knew. The session was then not captured | `antigravity::a_new_register_knows_nothing_of_an_excluded_directory` |
| Which snapshots were news (`told`) | Yes: in a new register a commit was judged without the session and waits. The session was stored again and was not news, so the link was lost for good | `turns::what_is_stored_in_a_new_register_is_news` |
| The transcript is refused, or its facts were read | No: it follows from the files, the settings and the directories, and the first two are compared. The directories go only with the register | the settings table of `turns::a_transcript_is_read_once_in_a_drain_that_gives_way` |
| The session is purged | No: this is asked of the ledger first, at every look | none needed |
| Which commits waited, what was settled, what failed | They can be out of date, but they only make this drain do less. The event stays in the queue and the next drain begins with nothing. A failed event that is gone from the queue is dropped already | `turns::what_another_command_did_between_two_turns_counts` (it was there before) |

In the same register I found no way to make `told` untrue. A session leaves the store only by a purge, and a purged session is never linked. When only its files are lost, the ledger still names it.

### Finding 2: configured secrets

I built (c), what was found out is kept, with one condition. The specification is right that every event is decided by some drain. The code was wrong for turns with secrets.

| Option | Result |
|---|---|
| (a) unread transcripts first | Not enough. A session's event is done only when the session and its sub-agents are in the store in the same round. The turn that reads the sub-agent has no room for the session, and the next turn is the other way round |
| (b) forget which transcripts were looked at | Not enough either, and worse: every turn would read the same transcript and count it as progress, so nothing bounds the turns |
| (c) keep what was found out | Works. While no event is new, a transcript that is stored is not read again |

**Why (c) is safe.** Only facts and "the store has it" are kept, in memory, and no transcript text. The one risk is that the user changes a secret while the drain gives way. So with secrets it is kept only when the queue has no event that the earlier turn did not see. That turn could have done all of these events itself, by the rules it had, as a drain that never gives way does. An event that came later makes the next turn read again, by the rules of now.

**Cost.** None without secrets. With secrets and new events in every turn, the drain reads again as before, and can end stalled. The promise is about a queue that no longer changes, so it holds.

**The property.** `every_event_is_decided_by_some_drain` now also draws secrets, drains that give way after every round, state files that cannot be written, and up to three more sub-sessions. The suite has 3,000 cases, up from 1,500.

- With the old rule put back, 1,056 of 40,000 queues never became quiet when every round gave way, and none with whole drains.
- With the new rule none of 200,000 cases fails (seeds 0 to 199,999, 312 s).

The larger generator showed two places where the test itself was too strict. I changed both:

- "One drain changes nothing" now includes what `tried` says. One queue needed a further drain only to note a decision (seed 164865).
- A rewrite whose old commit is still in a rebase now counts as waiting on purpose. Only the new commit counted before (seed 186674).

The core model had two differences from the program, also corrected: a store that fails did so even when there was nothing to write, and it kept what it knew between turns with secrets, which the program did not. The second one is why round 1 did not find this.

### The test that failed in the Nix sandbox

**It was slow, as far as I can show; the drain ends.** The failed run left no counts, so I cannot prove it for that run. Everything I measured says so. The number of rounds never changed, and the 120 s were for the whole test: the clock started once and then ran over a drain, `status`, `sessions` and another drain.

`a_transcript_that_grows_in_every_round_does_not_keep_the_drain_going`, run by hand:

| Run | Rounds of the two drains | Calls of the machine: drain, `sessions`, drain | Time of the test |
|---|---|---|---|
| alone, load about 27 | 2 and 2 | 153, 234, 265 | 9.8 s, about 9 s of it processor time |
| alone, load about 70, three runs | 2 and 2 | 153, 231 to 237, 256 to 261 | 28 to 51 s |
| each call made 300 ms slower | 2 and 2 | 153, 237, 258 | 210 s |

The third run is the fixed load you asked for: a sleep before each call of the `Disturbed` machine. It takes more than 120 s from the first drain to the last, so the old limit would have failed it, although it does the same work.

**The calls differ by a few from run to run, and not with time.** Each round lists the directories of loose objects in the store. Their names are the first two digits of the object IDs, and the IDs hold the path of the test's directory. The commands of Git were the same in each run (26, 73, 111).

**Does anything in a drain's decision to go on read the real clock?**

- The decision itself reads no clock. It is `batch.more`, the postponed events and what the round settled.
- The time that a round gets is `machine.now()`, which is the made-up one here. The pauses of this machine do not sleep.
- One real time is in the test: the time of the transcript after the agent wrote to it. It is later than the made-up clock in every run, however slow. It says whether a later drain has to read the file again, and the size changes with each line anyway.
- The host has patience limits of its own (for locks and leftover files). They end in a failure, which is counted, and not in another round.

In real use a slow round lets more events come in, and these get their rounds. Each event and session is still counted, so the bound holds for the events that came.

**What I changed.** All tests of `drain/ends.rs` now have a count as their verdict. By the rule of ARCHITECTURE 5.1 a drain has at most `3 × events + 2 × sessions + 1` rounds: an event is judged, waits and leaves the queue once each, and a session is looked at and stored once each. Each command may make 250 calls for each of these rounds, and 250 more for what it does beside its drain. The most I counted for one round is 167. The tests that name the exact number of rounds still do.

The clock is left as a backstop of 30 minutes, with the message "a backstop, not the verdict" and the number of calls so far.

With rule 2 removed, the test of the growing transcript fails with "the drain does not end: more than 3000 calls for (2, 2)", after 40 s for all of `drain::ends`.

**Not changed.** The end-to-end test `drain_ends.rs` has only the limits of the harness, two minutes for each command and for each wait. Its program runs from outside, so its rounds cannot be counted there. I corrected its comment, which said that no test depends on the speed of the machine. The limits are in `tests/e2e/src`, which is not in this packet's file list. I recommend raising them there for all end-to-end tests.

### For the modeler

A turn that begins compares the store with the one of the turn before. If it is another one, it starts with nothing: no failures, no news told, nothing settled, nothing known. If it is the same, it takes over what was told, waited, settled and failed, and also what is known of transcripts, under a guard: the settings are the same, and, when secrets are configured, no event is in the queue that the earlier turn did not see. Known never means more than "read": before each use as "stored" there is a check that the store has that snapshot now. The environment may, between two turns, add events, change settings, take a snapshot away, or replace the register with an empty one, which also empties the queue. Two invariants carry the findings: a link that this drain writes names a session that is in the store after the same step; and for a fixed queue every event is decided or kept on purpose, also when every round gives way.

### Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, about 19 min at a load of 50 to 70)
- whole end-to-end suite: passes, 295 tests. After the change of the time limits (tests only) the gate ran again, `RESULT: PASS`, and of the end-to-end tests `drain_ends`, which passes
- 9 breaks by hand, each restored; all are caught:

| Break | Caught by |
|---|---|
| the files of the snapshot are not checked (in core, and in the shell) | `what_the_store_has_lost_between_two_turns_is_stored_again` |
| the snapshot need not be current; a replaced one counts as current | `what_the_store_had_counts_while_it_has_it` |
| no room: the lost snapshot still counts as stored | the same |
| nothing is kept with secrets | the property, `ends::a_drain_goes_on_from_what_it_stored`, `rules_that_nobody_can_compare_count_for_the_events_that_were_there` |
| new events do not matter with secrets | `a_transcript_is_read_once_in_a_drain_that_gives_way` |
| the snapshots that are remembered are not looked for | `ends::a_drain_goes_on_from_what_it_stored` |
| the register is not compared | the two tests of a new register |

The one before the last first survived. `a_drain_goes_on_from_what_it_stored` has a case for it now: 34 MiB, `captured/` cannot be written.

No expectation of an existing test changed in `turns.rs` or `ends.rs`, but for the time limit above. The helper `interrupted` there is split, and what the waiting command does now happens once: on a slow machine it could happen twice.

### Known gaps

- The new tests of deletion delete the register and run `init` in between. `purge` and `scrub` do not exist in this tree, so they were not tried between two turns. A replaced or scrubbed snapshot is covered by the core test alone.
- A file system that keeps times by the second cannot tell two registers apart that were made in the same second. The check of the snapshot still holds there, so no commit is linked to a session that is not stored.
- With more files in the queue than a drain remembers, and with secrets, a turn counts as having new events and reads again.

### Needs a decision

**ARCHITECTURE 5.1, third rule.** It says that what a turn learned is kept "never when secrets are configured". I propose: "and, when secrets are configured, unless an event came that the earlier turn did not see. What it says of the store counts only while the store still has that snapshot as a current one. When the register was made anew in between, the drain begins anew." The code already does this. If you want the old sentence, the promise at the end of the same rule has to exclude configured secrets.

### Out-of-scope observations

- `turns::a_sign_that_is_no_file_is_not_used` failed once in seven runs of these tests, at a load of about 75: a lock that was let go of was still busy for a moment. I did not change that test. The cause is not confirmed; a program that another test starts at that moment can hold the lock.

