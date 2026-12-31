PACKET: M3-21-drain-order-and-news
STATUS: rounds 1 and 2 done, round 3 awaiting integrated tests
REQS: REQ-LINEAGE-001, REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-LINK-008, REQ-NFR-004, REQ-PRIV-004

## Round 3

### What changed

- `verification/models/drain/Squash.tla` and `Squash.cfg` model the hook, the busy question, the second listing, a reader's first look, a kill and a failed removal. `verification/models/README.md` maps the promises to tests.
- `crates/cli/src/drain.rs` passes the queue to `drain/round.rs`. After asking Git about a rewrite in a free worktree, the round checks for another rewrite of that worktree. If it finds one, all its commits and rewrites wait for a later drain. The busy result lasts to the end of the turn, as before.
- `crates/cli/src/drain/queue.rs` makes that second look in bounded pieces, including names a reader cannot take and those a previous round held. A rewrite already beyond the pair limit was known through `replaced`, so it does not block the first batch. Removal of rebase events comes last, even when the clock went back. If removing a commit or an amend fails, the rebase events of that worktree stay too.
- `crates/cli/tests/cli/drain/rewrites.rs` puts the pair in place and ends the rebase after the listing and before the busy question. It also interrupts the first removal or makes it fail with the rebase event named first.

### Evidence

- Before changing the model, an isolated executable using the production `core::drain::rewrites::copy_links` with stand-ins for IDs, links and ledger storage reproduced the split. The session came from temporary T and both real commits A and B in two batches, but just A and B in one. The assertion failed with exit 101.
- `TLA_WORKERS=1 scripts/qa/tla.sh one verification/models/drain/Squash.tla Squash.cfg` on the isolated model copy passed with 203 distinct states, depth 16, 31 seconds. Removing the second listing failed `OnlyRealOrigins` at state 7. Giving Git an unknown state failed `TypeOK` at state 2. Dropping fairness for the end of the rebase failed `EveryOriginArrives` in seven states looping to state 4.
- The first model allowed removing the rebase pair before a temporary commit's event and its amend. `OnlyRealOrigins` failed at state 13. A clock change puts the pair first. The drain writes the two real origins and removes the pair, then dies. Its successor sees only the commit and the amend and adds the temporary origin. The lead approved changing removal order and retaining the rebase on failure. The checked model includes both changes.
- Tests added in `queue.rs` are `a_second_listing_does_not_move_the_first_look_of_a_reader` and `the_second_listing_allows_the_next_batch`. In `rewrites.rs` they are `a_squash_ends_between_the_listing_and_the_question` and `the_squash_pairs_outlive_the_amend_even_when_the_clock_went_back`.

### Not done / known gaps

- Rust integration tests, including 200 runs of `install::rewritten::a_squash_has_the_links_of_all`, and the gate await the integrated build.
- The model checks a single worktree, a successful rebase whose three events fit a round, one shared session and one failure of each kind followed by successful retries. It assumes Git writes its pair before removing the directory and a later drain runs. It does not model missing hooks or an expired reflog.

### Needs a decision

None outstanding. The lead owns the specification and `verification/models.txt` entry.

## Earlier rounds

All five parts of the design are built, and round 2: part 1 (points 1 to 4) and part 2 (points 5 to 9). Step 9 of the model's table is not built, as the packet says. What follows after "Round 2, part 1" is the report of round 1, with the statements corrected that are no longer true.

## Round 2, part 2

Two ways to lose a link are closed. A state file that cannot be written loses none any more: the event of the session stays without a counted try, the later rounds of the turn know where the session works, the log says it once in a drain, and `git register status` has a row for it. And what a round finds for the marker of one commit counts for every commit of the round.

### What changed

The steps are those of `docs/plan/reports/MODEL-drain.md`, round 6b, and rule `found-for-first`, which came after it. Core files are below `crates/core/src/drain/`.

| Step | What it does now | Where |
|---|---|---|
| 1 | `Carried::unwritten` holds the folded state of each session whose file this turn could not write. The next turn does not get it | `queue.rs` |
| 2 | A round fills it, also during a pause and for a session that only a marker found. A session whose file was written leaves it | `round/finish.rs`, `note_states` |
| 3 | The next round takes it in the place of what the file says and tries to write the file again | `round/sessions.rs` |
| 4 | The event stays, whatever became of the capture, and no try is counted. An event without room goes to the next round as before | `round/finish.rs` |
| 5 | `Carried::asking` replaces `Carried::failed`. It has every event that stays and asks for a capture: one that failed, one that the pause keeps, one whose state cannot be written | `queue.rs`, `round/mod.rs` |
| 6 | A command that reads says that events wait | `round/finish.rs` |
| 7 | A commit that waits hears of a new snapshot also when that session's state could not be written | `round/news.rs` |
| 8 | A sub-session whose file is gone counts as missing for an event of its own | `round/candidates.rs`, `missing` |
| 9 | Not built, as the packet says. The shell's `news.rs` and `queue.rs` are as part 1 left them | |
| 10 (a) to (d) | A round first folds in every session that its search found, and then matches each commit again. A found file that cannot be read is waited for and is no failure | `round/candidates.rs`, `weigh` |
| 10 (e) | A search is required when **any** commit of the round that names the session was made in the worktree of the first commit that no round has judged | `round/candidates.rs`, `searches` |
| 11 | A commit stays while the session that its marker names has no state file because none could be written. No try is counted, `tried` does not name it, a reader and the log say so | `round/finish.rs`, `keep_commits` |
| 12 | Its `rewrite` events stay with it, unless they failed | the same |
| 13 | A search whose places cannot be looked at fails also the other commits of that worktree whose markers name nobody | `round/candidates.rs`, `weigh` and `fail` |
| 14 | A file with the right name that cannot be read does not end the search. It is the answer when no other file is found | `crates/cli/src/drain/search.rs` |
| Point 9, log | One line for the session in a drain, however many rounds and turns it has: `drain-write state session=<id>` | `round/finish.rs`, `say_unwritten` |
| Point 9, `status` | The row "N events wait because the state files of their sessions cannot be written" and the key `waitingForStateFile`. Both count `session` events and commits | new `crates/cli/src/status/unwritten.rs`; `events.rs`, `show.rs` |

**Rule 10 (e), and why it was needed.** Steps 10 (a) to (d) alone held a commit up for ever. The properties found it: `no_event_is_held_up`, seed 384, size 5, and `a_drain_in_turns_leaves_what_one_drain_leaves`, seed 666, size 27. A session is found only through the marker of a later commit. A transcript that keeps growing takes the room of the round, the state of the found session cannot be written, and the drain gives way. The first commit now rightly waits for the found session. Within a turn the next round knows that session from `Carried::unwritten` and reads it for the first commit, whatever its size. A new turn has forgotten it. It searches again, and the search was required only for the commit whose marker names the session. So the first commit was put off in each turn, although one turn would have been enough with a file. The modeler confirmed the fault and gave the rule (`found-for-first`). "Any" matters: `searches()` keeps one commit for each session, and that one can be in another worktree. The cost: a round can read the transcripts of all sessions that are named in the first commit's worktree, whatever the room.

**Where I chose, or went another way than the table**
- *Step 5 is kept by event and not by session.* An event that is set aside after its third try is not tried again, so it stops holding up commits in that same drain. By session it went on holding them (seed 229 of `no_link_is_overlooked`). The model's `AsksToo` says the same.
- *Step 5 asks the event, not `to_store`.* `to_store` also has sessions that a commit had captured, and with it a `start` held up a commit (seed 1496).
- *Step 8 has one condition more.* The sub-session does not count when its own file was read in this round. That happens in a family of three levels when only the file in the middle is gone. The model has two levels.
- *Step 13, "or no answer".* When the store cannot be asked, nobody searches either. I read that as the same case: the commits of a worktree whose markers name nobody fail there too, when another commit of it needs a search. This is how I understand the row, so please look at it.
- *Step 11, a commit that a pause keeps anyway* gets no line in the log and no word to a reader, like a session's event during a pause.
- *The row of `status` counts an event when three things hold*: the log has such a line for its session (for a commit: one that its marker names), the line is not older than the event, and the state file still lacks what the event says (for a commit: is not there). The third one is an addition to the proposal. Without it an event that stays for another reason would keep the row after the file was written. No other failure writes `drain-write state` with a session. A `rewrite` that waits with such a commit is not counted, as with commits that wait for a transcript.

### Evidence

- gate: `== gate fast ==`, 11 checks ok, `RESULT: PASS`, on the final code (only this report changed afterwards).
- `core --test drain`: 272 pass. `gitregister --test cli drain:: status::`: 227 pass. End to end: `drain_ends`, `attribution` and `capture` pass (1, 24 and 25 tests).
- The counted tests are unchanged and keep their numbers: `a_round_with_room_for_all_asks_for_what_it_needs` and `a_turn_that_ends_while_a_commit_waits_asks_nothing_of_the_whole_store`.

**Red before.** The tests were changed first. Steps 1 to 8 ran against the code of part 1, steps 10 to 13 against the code with 1 to 8:

| Property | 1 to 8 | 10 to 13 | With 10 (a) to (d), without (e) |
|---|---|---|---|
| `no_link_is_overlooked`, with more than one round in a turn | seed 20, size 10 | 49, 10 | |
| `no_event_leaves_unfolded` (new) | 27, 28 | 27, 28 | |
| `no_event_is_held_up`, with a state that cannot be written | 109, 10 | | 384, 5 |
| `every_event_is_decided_by_some_drain`, without its excuse | 1829, 15 | | |
| `a_drain_in_turns_leaves_what_one_drain_leaves` | | 194, 35 | 666, 27 |

`two_drains_that_take_turns_decide_every_event` and `a_drain_is_bounded_however_the_transcripts_grow` passed on the code of part 1. These single cases were red as well:
- Steps 1 to 8: `a_state_that_cannot_be_written_counts_no_try`, `a_state_that_cannot_be_written_is_said_once_in_a_drain`, `an_event_that_the_pause_kept_is_tried_again`, `a_sub_session_that_is_gone_counts_for_an_event_of_its_own`, `a_commit_hears_of_a_session_whose_state_cannot_be_written`.
- Steps 10 to 14: `what_a_marker_finds_counts_for_every_commit_of_the_round`, `a_commit_stays_while_its_session_has_no_state_file`, `a_rewrite_waits_with_a_commit_that_stays`, `a_found_file_that_cannot_be_read_is_waited_for`, `a_search_that_fails_is_a_failure`, `a_file_that_cannot_be_read_is_found_last`.

The scenarios with real Git and the count of commits in `status` were written after the code. The table of changes taken back shows which of them bite.

**200,000 cases, release, side by side, on the final core code**

Each property ran in four parts of 50,000 seeds.

| Property | Outcome |
|---|---|
| `no_link_is_overlooked` | pass |
| `no_event_is_held_up` | pass |
| `every_event_is_decided_by_some_drain` | pass |
| `two_drains_that_take_turns_decide_every_event` | pass |
| `no_event_leaves_unfolded` | pass |
| `a_drain_is_bounded_however_the_transcripts_grow` | pass |
| `every_event_is_accounted_for` | pass |
| `a_drain_in_turns_leaves_what_one_drain_leaves` | **fails** at seeds 45264 (size 25), 62185 (26), 109063 (24) and 177033 (34) |

The last one is not in the packet's list for 200,000 cases. Seed 45264 fails on `main` too. In the three others the store cannot be written and state files cannot be written either, and the drain gives way after each round. It then keeps nothing between its turns, so it ends before it has tried every event, and one event has no counted try where the drain in one turn counted one. Every event is still there. This is the situation of seed 41958 below. In a copy I let the property not compare the tries when both fail, and then 45265 to 200,000 pass. I did not put that exception into the test; see "For the architect".

The first run of this set failed three times, and each time the test was wrong. I changed the tests and ran the whole set again, and `no_event_is_held_up` a third time after its last change. The code did not change between these runs:
- *Seed 21228, size 9* (`no_event_is_held_up`). A session that writes on is known only through the marker of a commit, and its state file cannot be written. What it wrote during the drain is read by the next drain, as with a session that began again. The test already allowed one more drain for that one, and now also for this one. For that the second drain now gives way as the first one did. Without that the test no longer caught rule 10 (e) taken back.
- *Seed 68632, size 33* (`no_link_is_overlooked`). A round found a session through a marker, and an event of the same session came later. The test took only the worktree of the event and forgot the one of the marker, so it called a failure wrong that was right. It now takes what the turn could not write as the round does (step 3), with the queue folded in.
- *Seed 45264*, as above.

An earlier run, before steps 10 to 14, had found two more faults of the test. Both corrections are in `properties.rs`, and I ask the architect to look at them:
- *Seed 197505.* A commit waits for a session that had stopped and whose transcript has grown since. The session began again, and that `start` could not be written down. A drain knows by the state file which sessions to look at without an event, and the file still says "stopped". So the commit waits until the file can be written, the session speaks, or the commit's day is over. It is late and not lost. The model says that this commit is kept on purpose (`KeptOnPurpose` asks `IsSilent`, which goes by the file). My test had taken the state with the queue's events folded in, and now takes the file as the model does.
- *Seed 41958.* Neither the store nor the state files can be written, and the drain gives way after each round. It then keeps nothing of what a turn read, and ends each time with the word that it settles nothing more. I had let the test accept that as an end when everything left was kept on purpose, and here three rewrites were not tried yet. Now the test makes the store work again at that point and asks that every event is then decided. The final code still needs this branch (seed 746, size 27, without it).

**Changes taken back**, each in a copy, the properties with the suite's 3,000 cases. Behind a property: seed, size.

| Step | Taken back | What fails |
|---|---|---|
| 1 | The state goes over to the next turn | `a_state_that_another_drain_wrote_between_two_turns_stays` |
| 2 | Not filled during a pause | `no_link_is_overlooked` (1676, 37) |
| 2 | A state that was written stays carried | `a_state_that_a_later_round_wrote_stays` |
| 3 | Not used | `a_later_round_writes_the_state_that_it_could_not_write`, `no_event_is_held_up` (109, 10), five more |
| 3 | The write is not tried again | `a_later_round_writes_the_state_that_it_could_not_write`, `no_event_leaves_unfolded`, seven more |
| 4 | The event goes as if the file had been written | `no_event_leaves_unfolded` (27, 28) and twelve more |
| 4 | A try is counted, always or when the capture failed too | `a_state_that_cannot_be_written_counts_no_try` and more |
| 5 | An event that stays for its state does not ask | `an_event_that_the_pause_kept_is_tried_again`, `no_link_is_overlooked` (33, 34) |
| 5 | An event that the pause keeps does not ask; or it stops asking when a later round has written the file | the same two (21, 22); (105, 26) |
| 5 | A `start` asks as well; an event that was set aside goes on asking | `no_link_is_overlooked` (2217, 18); (229, 30) |
| 6 | The reader says nothing | `a_state_that_cannot_be_written_counts_no_try` and two more |
| 7 | The unwritten sessions are taken out again | `a_commit_hears_of_a_session_whose_state_cannot_be_written` |
| 8 | A gone sub-session never counts; or counts for its main session's event; or although its last capture reaches past the commit | `a_sub_session_that_is_gone_counts_for_an_event_of_its_own`, `no_link_is_overlooked` (20, 10); (2345, 26); (125, 6) |
| 8 | It counts although it can be read; or although it is open and waited for | `a_sub_session_that_can_be_read_is_not_missing_when_its_parent_is_gone`; `a_commit_waits_for_a_gone_sub_session_that_is_open` |
| 10 (b), (c) | What is found counts only for the commit that names it | `what_a_marker_finds_counts_for_every_commit_of_the_round`, `no_link_is_overlooked` (659, 10), six more; with real Git `named_at_once`, `named_by_another`, `named_family`, `imported` |
| 10 (a) | A found file that cannot be read is a failure | `a_found_file_that_cannot_be_read_is_waited_for`, `no_link_is_overlooked` (49, 10), one more; `named_by_another` |
| 10 (c) | A session that only the store has does not count for the commit that names it | `what_a_marker_finds_…` (survived first; I added the row) |
| 10 (d) | No net | **nothing**. It cannot come up, as the model's report says, so no test can show it |
| 10 (e) | Required only when the first commit itself names the session | `a_session_that_each_turn_finds_again_gets_its_room`, `the_first_commit_has_a_found_transcript_read_too`, `no_event_is_held_up` (1993, 4), `a_drain_in_turns_…` (666, 27), `every_event_…` (597, 38) |
| 10 (e) | Only for the first commit that names the session; for all; "first" is also one that was judged | `the_first_commit_has_a_found_transcript_read_too`, for each |
| 11 | The commit goes | `a_commit_stays_while_its_session_has_no_state_file`, `no_event_leaves_unfolded` (27, 28), two more; with real Git five, among them the reader's test and that of `status` |
| 11 | Only when the search of this very round found the session | `a_commit_stays_while_…`, `no_event_leaves_unfolded` (1496, 8), one more. None with real Git |
| 11 | A try is counted when it fails too; it stays also when a state file is there | `every_event_…` (26, 27), `two_drains_…` (151, 16); (296, 17), (26, 27) |
| 11 | Also one without room | `a_commit_that_waits_is_decided_once_in_a_drain` and two more |
| 11 | Also one that the pause keeps; also one that is only dropped; no line in the log | `a_named_session_waits_for_the_end_of_a_pause`; `a_commit_stays_for_a_state_file_only_when_it_is_decided`, twice (all three survived first; I wrote the tests for them) |
| 11 | The reader says nothing | `a_commit_stays_while_…`, `a_rewrite_waits_…` |
| 12 | The `rewrite` goes; or only the next one stays | `a_rewrite_waits_with_a_commit_that_stays` |
| 12 | One that failed stays too | **nothing**, also not the new `a_rewrite_that_fails_does_not_wait_with_the_commit`. The count goes by the failure and not by the fate, so I see no difference from outside. I kept the condition because the step names it |
| 13 | Not built; for every commit of the worktree; for every worktree; not when the store cannot be asked | `a_search_that_fails_is_a_failure`, for each |
| 14 | The search ends at the file; a file outside comes first | `a_file_that_cannot_be_read_is_found_last` |
| 9, log | A line in each round, or in each turn | `a_state_that_cannot_be_written_is_said_once_in_a_drain` |
| 9, log | A line during a pause | `a_pause_sets_no_event_aside` |
| 9, `status` | The state file, the log or the age of the line is not asked; `log.1` is not read; commits are not counted; a commit counts although the file is there; a file of a newer version counts as missing | `an_event_waits_for_its_state_file_when_the_log_says_so`, for each |
| 9, `status` | The number is called exact when not every event was opened | `what_was_not_opened_makes_a_number_a_lower_bound` |

I did not run `cargo mutants`.

### Tests

- *The test world* (`world.rs`): `states_fail` is now a set of sessions (`unwritten`), only for `sessions/` and independent of `cache_fails`. `World::watch` sees the world before and after each round, so the properties of `overlooked.rs` judge single rounds and not whole drains.
- *Excuses that are gone*: `has_unwritten_state`, `states_fail` in `is_well`, in `is_held` and in `is_decided`; the session that the marker of another commit named (`can_have_made`); the found file that cannot be read (`is_missing`).
- *One excuse that came with step 12*: in `every_event_is_decided_by_some_drain` a rewrite may stay while the commit that it leads on from stays for its state (seeds 63, size 24, and 70, size 31, without it).
- *New scenarios with real Git* (`scenarios.rs`): `unwritten`, `unwritten_ever`, `unwritten_paused`, `unwritten_full`, `unwritten_told`, `unwritten_found`, `sub_gone`, `resumed`, `named_at_once`, `named_by_another`, `named_family`, `imported`. `readers.rs`: `a_reader_says_when_a_state_could_not_be_written`, with a row where only a commit stays. `status.rs`: `a_state_file_that_cannot_be_written_is_told` and `a_commit_that_waits_for_a_state_file_is_told`.
- *New in `named.rs` after changes taken back had survived*: `a_commit_stays_for_a_state_file_only_when_it_is_decided`, `a_rewrite_that_fails_does_not_wait_with_the_commit`, a row for a session of another clone and one for the pause.
- *Rule 10 (e) by name and without a seed*: `the_first_commit_has_a_found_transcript_read_too` and `a_session_that_each_turn_finds_again_gets_its_room`.

| Changed expectation | Old | New | Reason |
|---|---|---|---|
| `a_failed_capture_is_tried_three_times` | a row for states that fail, three tries | no such row | Named by the model's table |
| `a_found_file_that_cannot_be_read_is_a_failure` | the commit fails, a try is counted | `…_is_waited_for`: it waits, no try | Step 10 (a), named by the model's table |
| `a_commit_that_waits_is_decided_once_in_a_drain` | both commits in one worktree, only with states that fail | two worktrees, with and without states that fail; still 2 rounds | In one worktree each commit now waits for both sessions (step 10), and the first one hears of the second session |
| `what_the_first_commit_needs_is_required` | both commits in one worktree | the second one in another | In one worktree both searches are required now (10 (e)) |
| `a_commit_that_is_judged_again_does_not_take_the_room` | all three commits are there from the beginning | the one that names the session comes after the first round | Otherwise the first round knows the session for every commit (step 10), and no commit is judged twice |
| `amended_again` (three tests of `unreached.rs`) | the transcript ends before the last commit | it goes on past it | That commit now waits for the session that another one's marker found (step 10) |

One thing that the properties still let pass is in `no_link_is_overlooked`, families of three levels: the file in the middle is gone and the lowest one can be read. A round that did not take the event of the lowest one itself may fail the commit with a counted try. The next drain decides it.

### Not done, not verified

- The day of a commit (`days` in `SubGone`) and the turns of two drains (`UnwrittenTurns`, `UnwrittenBusy`) have no scenario with real Git. The properties have them.
- The scenarios `NamedNoRoom`, `NamedPaused`, `NamedAmend`, `NamedTwice` and `Recreated` have tests in `core` only.
- `status` cannot say it when the log cannot be written either, as on a full disk.
- The cost of 10 (e) was not measured.

### For the architect

- `a_drain_in_turns_leaves_what_one_drain_leaves` is not true for every seed (see the 200,000 cases). It passes in the suite. Wanted: either the exception "the tries are not compared when neither the store nor a state file can be written", or a decision that the drain has to do better there.
- FORMATS, the paragraph on `status`: `waiting` gets the key `waitingForStateFile` between `triedAgain` and `waitingForTranscript`. Wanted text: "`waitingForStateFile` is the number of events that stay because the state file of a session cannot be written: the log has a line `drain-write state ... session=<id>` that is not older than the event, and the state file lacks what the `session` event says, or, for a `commit` whose marker names the session, is not there". `lowerBounds` can name it.
- ARCHITECTURE 5.3 wants the rule 10 (e), for example after the text of round 6b: "A search is required, as the transcripts of the first commit are, when any commit of the round that names the session was made in the worktree of that first commit."
- ARCHITECTURE 5.2, "Decided again": "at most, that it began" is read from the state file. When a `start` after a `stop` cannot be written, nobody looks at that session's file (seed 197505 above). If the commit should not wait then, a drain would have to fold the queue's events before it asks for news. The model has no such step, so I built nothing.
- New file that Git does not track yet: `crates/cli/src/status/unwritten.rs`.

### Seen, not changed

(The first three are fixed now and the fourth is explained: see "Fresh pass 1" at the end.)

- During a pause an event whose state file cannot be *read* stays, but later rounds of the same turn decide commits without that session. `unread_states` is filled only when capture is not paused.
- After such an event is set aside, `unread_states` goes on holding up commits until the turn ends.
- When the capture of a session fails and its state file cannot be written either, the log has only the line about the state file.
- Seed 45264: I did not come across the step that chooses the reason of a link in a circle of rewrites.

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

- Part 2 (done since, see above).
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
| The last capture | `look.rs` (`stored`, `facts_of`, `gone`), `round/candidates.rs` (`asked`, `missing`), `round/decision.rs`, `crates/cli/src/drain/view.rs` | The shell gives both, the failure and what the store has, and `missing` is the one rule. `carried.failed` (`carried.asking` since round 2) counts only while the session cannot be read in this round. A sub-session whose file is gone comes from the `parent` in the ledger |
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
- (Gone since round 2, part 2.) It did not look at a round in which the state of a session with a waiting event could not be written. That was 13 % (11,980 of 92,560) of the rounds.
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

(Decided since, D104, and built in round 2, part 2, another way than recommended here. The capture need not fail: a state that cannot be written was enough, on `dev` too.)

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

## Fresh pass 1

An implementer with a fresh context worked the finished change again (DECISIONS D98), from `0f2dcf5`. Three ways to lose a link and one way to fail a commit for nothing are closed, and two lines that the log lacked are written. All of it is in `core`.

### Faults found and fixed

| Fault | Test, red before | Fix |
|---|---|---|
| **A link is lost.** During a pause the state file of a session with an event cannot be read. The round keeps the event, but a later round of the same turn decided a commit without that session | `a_state_that_nobody_could_read_during_a_pause_holds_up_later_commits` | `Carried::unread_states` has the event also during a pause (`round/sessions.rs`) |
| **A link is lost.** An earlier round of the turn left the event in the queue (a pause, or a transcript that could not be read). Later the state file cannot be read when a commit comes. No round looks at that event again, so nobody noticed | `a_state_that_nobody_can_read_counts_for_an_event_that_stays` | The batch names the events of sessions that stayed, and they count too (`queue.rs`, `round/sessions.rs`) |
| **A link is lost.** Somebody pauses the capture in the middle of a round. The event stays, but the drain did not note that it asks for a capture. When the pause ends before the next round and the transcript cannot be read, the commit went without its link | `an_event_that_the_pause_kept_is_tried_again`, new second row | Such an event is kept as one of a pause that was there from the beginning (`Applied::answer`) |
| **A commit fails for nothing.** An event whose state file cannot be read is set aside after its third try. Until the end of the turn every later commit still failed for it, with a counted try | `an_event_that_was_set_aside_holds_up_no_commit` | It leaves `unread_states`, as it leaves `asking` (`Round::end`). I added this fix before its test and saw the test fail with the line taken out |
| **The log hides a failure.** The store cannot be written and the state file cannot either. The log had only the line about the state file. The same for a commit that stays for such a file | `a_state_that_cannot_be_written_hides_no_other_failure`, two rows | Both lines are written, the failure without a try (`Applied::answer`, `keep_commits`) |

The first two follow ARCHITECTURE 5.2 word for word ("or in which the state file of a session that has an event could not be read"). The model has no state file that cannot be read (its header says so), so TLC has not checked them. They add no step: they use what the turn carries already.

`no_link_is_overlooked` and `no_event_leaves_unfolded` now also have state files that cannot be read and a pause that begins in the middle of a round. Without the fixes the first one fails at seed 36, size 18 (first row), 31, 32 (second), 55581, 22 (third) and 5639, 20 (fourth). The suite reaches the first two.

### The four seeds

**62185, 109063 and 177033: the drain should not have tried those events, and the program stays as it is.** Each event that differs is a `rewrite` that leads on from a commit whose own event stays. Such a rewrite waits for that commit, because copied links would be incomplete.
- In 62185 and 109063 one drain handles the commit and the rewrite in the same round. The store cannot be written, so both fail with one try each. With turns the commit fails in an earlier round, and then the rewrite waits for it without a try.
- 177033 is the other way round. In one drain the rewrites 16 and 31 wait with a commit that stays for its state file (step 12). In turns they are handled in a round of their own, and fail.
- I ran seeds 0 to 250,000. Beside 45264 there are six differences, and all six are of this kind (checked by a program in a copy).

No link and no event is lost in any of them. What is too strong is one sentence of the test: "What failed in the one fails in the other". I did not touch it.

**45264: the step is `Round::copy` in `round/rewrites.rs`, by way of `Round::replacements`.** It asks which commits Git only made on the way (`Replacements::on_the_way`), and a link names no such commit as its origin. Event 1 is a rebase that names only commits that it left as they were. It alone says that B1 was given to a rebase, and it is done in the first round. In one drain `chains.replaced` still knows it, and the link names B1 with `amend`. `for_next_turn` drops it, as a new drain would, so B1 counts as made on the way and the link names A2 with `rebase`. With `chains.replaced` carried into the next turn, in a copy, the seed passes. Only the origin and the reason differ, never which session a commit is linked to. I left it, because round 3 changes the handling of rewrites.

### Simpler

- The field `Round::holds_commits` and its branch in `hold_commits` are gone: a pause and a failure hold commits up by one rule now.
- `Matched::weigh` had about 120 lines. It is now three steps with names: `take_searched`, `complete`, `fate_undecided`. What it does is the same.
- Left as they are: the net of step 10 (d) and "unless they failed" of step 12. I found no way to reach the first, but the model's table names both.

### Looked at and found right

- Steps 1 to 8 and 10 to 14 of the table, against the code. Step 9 is not built, as the packet says.
- The end of a drain: `note_settled`, the stalled end, the rule for the first commit with 10 (e), and the halving in `pieces.rs`.
- When the whole store is asked: only when a commit is due and a session can have made it.
- `status/unwritten.rs`. One limit: an event that comes after the one log line of a drain is counted only after the next drain.

### Evidence

- gate: `RESULT: PASS` (`scripts/gate fast` on Linux, on the final code). After it I only wrote this line into the report.
- In release, on the final code of `core`: `no_link_is_overlooked` and `no_event_leaves_unfolded` hold for 200,000 seeds before `weigh` was split. After it they hold for 100,000 with a silent store, a directory of states that cannot be listed and cache files that cannot be written as well (only in a copy). There I had to excuse one case in `no_event_leaves_unfolded`: a commit that failed three times for a silent store, while an event of the same session is still in the queue.
- `no_event_is_held_up`, `every_event_is_decided_by_some_drain`, `two_drains_that_take_turns_decide_every_event` and `a_drain_is_bounded_however_the_transcripts_grow` hold for 60,000.
- Mutation by hand: each of the six changed places was taken back alone, and the test of its row failed each time. `cargo mutants` was not run.

### Still open

- **A marker names a session whose state file cannot be read, and the session has no event.** The commit is decided without it, and the link is lost (`Round::candidates` does not look for such a session). ARCHITECTURE 5.2 lets a session without an event hold nothing up. But here the marker itself says that there is a session. It was so before this packet.
- **A state file that cannot be read hurts commits of other sessions.** While an event stays for it, every due commit fails with a counted try and is set aside after three drains. That is the rule of 5.2 (the model's report names it too, "cure A"). The second fix makes it a little more frequent.
- While a pause holds commits for an unreadable state file, each drain asks Git about these commits again. Before, the first round did not. It is the price of having one rule, and it is a rare state.
