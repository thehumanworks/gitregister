PACKET: M4-7-sharing-after-model
STATUS: done
REQS: REQ-SYNC-002, REQ-SYNC-004, REQ-SYNC-005, REQ-SYNC-006, REQ-SYNC-007, REQ-PRIV-001, REQ-PRIV-002, REQ-PRIV-004, REQ-PRIV-005, REQ-LINK-009, REQ-LEDGER-001, REQ-LEDGER-002, REQ-LEDGER-005, REQ-STORE-007

## Where it stands

Every row of the packet's table is built and tested. On the joined base (`5aa58b8`, with M4-5a and M4-4a) and with the changes of the second pass, `scripts/gate fast` passes and so does the whole `e2e` package. `gate full` and mutation testing as a whole were not run.

The second pass found one fault of weight in the first: `--restore` could put a ledger on the remote that no clone reads any more, because two histories were joined without asking for their common size. It is corrected, with four smaller faults, two gaps of the property test and one test that the join had left red.

`crates/cli/src/sync/valid.rs` is a new file and has to be staged. The signatures of `Steps::{begin, look, take, end_merge}` are as they were.

## Second pass (2026-12-28)

An implementer with a fresh context read the text, the model and the code before this report, on the joined base (`5aa58b8`, with M4-5a and M4-4a). **No record was lost, no older ledger came back and nothing private went in any case that was tried.** One fault of weight was found, four smaller ones, and one test that the join had left red.

### What was wrong and is changed

| | Fault | Now | Test that shows it |
|---|---|---|---|
| 1 | `--restore` joined two histories without asking whether both together are over a limit of ARCHITECTURE §7.2 (`restore_once`). Each side can be under it and the join over it. The remote would then have had a ledger that no clone reads any more, in the place of one that all could read | The join is measured before the push, in a dry run too, and refused with the sentence of a merge over the limit. The remote stays as it is | `two_histories_are_not_joined_over_the_limits` (`meanwhile/restored.rs`) |
| 2 | The name of the fork's branch, which is only shown, could stop the whole `sync`: when Git failed at that question (or printed over 256 MiB, which I estimate for a fork with about three million commits of its own), nothing was sent and the remote counted as "not tried" | Without a name the session is held back all the same, the sentence says "a branch of another remote", and the rest goes | `a_branch_that_cannot_be_named_stops_nothing` (`meanwhile/links.rs`) |
| 3 | For a remote-tracking branch that no remote fetches any more (the remote was removed from the configuration, or `git remote set-branches`) the advice was `git fetch --prune --all`, which never drops it. Whoever followed it was held back for ever | The sentence says that no remote fetches the branch and gives `git branch -d -r '<name>'`, with the name quoted for a shell (DECISIONS D101), because whoever pushed the branch chose it | `work_on_a_branch_that_no_remote_fetches_is_held_back` (`meanwhile/links.rs`), which also runs the command |
| 4 | After an ended merge, "nothing was changed here" (missing) and "nothing was merged" (replaced, and after five looks) were not true | "What is recorded here stays." and "it was not merged", which hold in both cases | two assertions in `a_merge_that_was_cut_is_ended_before_anything_else` and `a_push_is_not_noted_over_what_was_accepted_meanwhile` (`meanwhile/cut.rs`) |
| 5 | A `--restore` that put transcripts back beside a ledger that was there also said "nothing to restore: it has a ledger." | It says so only when no transcript goes | assertions in `a_second_restore_finishes_the_first` (`meanwhile/restored.rs`, a transcript that only others captured) and `a_missing_history_is_restored` (`history.rs`, one of this clone; the last trial by hand found that case) |
| 6 | The property test did not notice two breaks (see "Known gaps" of the first pass) | Two fixed orders of steps in the same world, with the same promises. Each notices its break every time, in milliseconds | `a_late_answer_is_not_noted_over_a_note_that_is_half_given_up`, `a_transcript_does_not_go_back_with_a_ledger_that_lacks_its_entry` (`core/tests/sync/protocol.rs`) |
| 7 | `sync::shared_with::the_comment_and_sync_agree_on_who_is_shared_with` was red since the join | See "The comment and `sync`" below | the test itself |

`receive.rs` had 725 lines. The question whether a ledger can be merged (`accepted`, `read`, `of_ledger`, `check_size`) is in `valid.rs` now, moved without a change but for the visibility of `check_size`, which `restore.rs` needs. `receive.rs` has about 620 lines. `Steps::{begin, look, take, end_merge}` are as they were.

On fault 6: a generator that lets a program wait up to 40 steps after its push was tried and did not help, so it is not in: with the default number it noticed neither break, and in 27,000 cases only the one that the old generator finds too. With the generator as it is, the break "a lost ref goes back whatever the ledger there says" shows first at seed 2012 of kind 7, in 2 of 36,000 cases; the other break does not show in 36,000. The fixed order for the first is the shortened trace of that case.

### The comment and `sync` (DECISIONS D91 point 3)

In the five states that the test calls OPEN a session was shared, is private now, and its link was withdrawn after that. Since M4-7 `sync` sends the withdrawal there: exactly one void, no link, no entry, no tombstone, no transcript (§5.5, row "Link, Void"). So a dry run says "not sent" and no longer "nothing to send". The expectation is changed, and the test is stricter: it asks in each of the 30 states which records would go.

`would_send` and `is_open_here` stay right, and are right for the first time: the comment counted that withdrawal already, and `sync` did not send it before. A withdrawal goes wherever its commit is, but it does not go when the remote for `commits` is unfit or unreachable, because the whole run stops there; `is_open_here` asks for the first, and the second is the difference that `a_remote_for_commits_that_does_not_answer_is_not_noticed` names. One corner is left, in `core/src/forge/held.rs` and so not mine: for a session that is private **and** purged, `counts` counts a withdrawal that was not sent before the purge, and `sync` never sends it (`may_go` asks `is_purged`). The number is then one too high in that clone.

### Tried and found right

- **A kill after each write**: eight situations (news from the other clone; a session that went on; a loss with `--restore` and with `--accept`; a new start of somebody else with `--restore` and with `--accept`; a purge by the other clone; a purge here), 132 places to be killed, and from each of the 64 different states that this left, each of seven commands (`sync`, `fetch`, `--restore`, `--accept`, `--dry-run`, `purge`, `transcript --fetch`), 448 runs. Then both clones synced to rest. No record that a clone or its copy had was missing, no purged transcript was on the remote, `verify` passed, no error was left. The program for it was a trial and is not in the tree: it takes two minutes.
  One thing that it showed is no loss, but good to know: when `--accept` of a new start is killed after the copy moved, and a `purge` runs next, the commit that was accepted before is gone from the store, because only the file `trusted` names it. `--restore` then says that it cannot be read and names `--accept`, which works. All records are in the clone's own ledger.
- **By hand with the built binary**, SHA-1 and SHA-256, a remote with `receive.denyNonFastForwards` and `receive.denyDeletes`: three clones, three losses, each answered by somebody else, a join of a join. All three clones and the remote end with the same records; `verify` and `doctor` pass in each; a purge after that reaches everybody. A purge, a loss, and a clone that did not know of the purge restores the old ledger with the purged transcript: the next `--restore` of the clone that purged joins, sends the tombstone and deletes the transcript there.
- **Sending**: a private session bars the ledger that would go back; it stays away also when somebody else put the ledger back.
- **Forks**: 5,000 tracking branches cost as many Git programs as one (14 for the whole dry run, 0.1 s). A prefix of another remote's name, one place for two remotes, negative refspecs and a remote without a refspec are in the unit test; `HEAD` of a remote is left out as a symbolic ref (read, not tried for a fork). A commit that is on a published branch is published before any fork is asked.
- **Readers of a commit with two parents**: `check_history` compares it with each parent, `check_parent` takes the expected one in any place, `earlier` and the queries read trees only.
- **The world of the property test** decides with the product's own functions; what it writes itself is the order of the steps. A wrong order in the shell cannot show there. The tests with real Git and kills are for that.

### Seen and left

Found by reading, not tried:

- A refspec that names one branch and writes its destination short (`refs/heads/x:remotes/origin/x`, by hand only) has no place of its own, so with another full refspec beside it the branch counts as one of an unconfigured remote. It holds back, never sends.
- On a file system that ignores case, a remote whose name got other letters loses a merge that was cut short (`letters::follow` removes the copy under the old name first). The next fetch brings the records again, unless the remote lost them too.
- After `--restore` ended a merge and put the ledger back, the first line can say "unchanged" although records arrived; the line "arrived" is right.

## What changed

Every row of the packet's table is built. `dev` is the state of the copy before this packet.

| Row | Where | What `dev` did |
|---|---|---|
| `EndMerge` | `crates/cli/src/sync/unfinished.rs`: `end_and_look` (each time that a run or a try starts), `left_by_a_merge` (compares the trees with `is_cut_short` of `core/src/sync/receive.rs`), `end_locked` (step 4 from the store alone, `trusted` stays). `Steps::end_merge(machine, lock)` in `receive.rs` is the routine for a caller that already holds the lock (`transcript --fetch`, `repair`). A dry run ends nothing and reads both ledgers (`with_left`) | Nothing: the records stayed in the copy until a merge of the same remote happened to bring them again. After a loss with `--accept` they were gone |
| `Merge`, `Trust` | `Last::find(file, kept, continues)` in `core/src/sync/receive.rs`; `known`/`knowing` in `unfinished.rs` ask Git how the two stand, only when they differ | Took the commit in `trusted` whenever there was one |
| `SelectAndGate`, `PushLedger` | `select` in `core/src/sync/select.rs`: a Void of a pair that the remote has always goes, a Link of such a pair unless the session is private. `commits_to_ask` is as before: it still asks about such commits, which costs no process and changes nothing | Both waited for the commit to be on a branch, and for the sharing state |
| `TakePushed`, `TrustPushed` | `take_pushed` in `receive.rs` with `is_as_left(left, file, kept)` of the core | Asked about the copy alone |
| `GateBack`, `RestoreLedger` | `restore`, `restore_once`, `look_into`, `push_back` in `cli/src/sync/restore.rs`; `put_back` in `core/src/sync/restore.rs`; `Draft::join` in `core/src/plan/draft.rs`; `Rests::Restore` in `gate.rs` asks once more what was accepted last, with the lock, right before the push | "nothing to restore: it has a ledger". What was accepted last was read once |
| `GoesBack`, `RestoreRef`, `RestoreEnds` | `lost`, `put_sessions_back`, `put_back` in `restore.rs`, called after the ledger and again at the end of the run (`publish.rs`); `whole` in `core/src/sync/restore.rs` asks the ledger that the remote has then; the tombstone question is that of `keep_sessions`, as for every push of a transcript | Once, only when the ledger was missing, judged by the ledger that went back |
| step 7 | `look_at_sessions` in `there.rs` with `sessions_to_read` of `core/src/sync/push.rs`; the others are `Tree::Unread`, of which `select` and `sessions_to_visit` say nothing | Fetched the ref of every session that the ledger knows |
| pending work | `published.rs` and `tracking.rs` (new): which remote-tracking branches belong to the remote that decides comes from the fetch refspecs; `Standing::Elsewhere` in the core; `Why::PendingElsewhere` is `pending work` with the optional member `branch` | Only local branches counted |
| `fetch` and the remembered error (from M4-5b, point 3) | `finish` in `stop.rs` with `Reason::is_of_fetch` | A `fetch` removed any error, a refused push too |

- `Draft::join`: the commit that the remote has now is the first parent, what was accepted last is the second, the tree is the union (records of an unknown format too), the message is `publish`. The doc comment says so. It is made also without a new record; the other callers keep "nothing to add, no commit".
- `replaced` names both ways now, `--restore` and `--accept`; when the note about what was accepted cannot be read, only `--accept`.
- D78 item 10 needs no code: `session_push` (`core/src/sync/push.rs`) adds only what was selected.
- `receive.rs` had 744 lines before; the part about a cut merge is in `unfinished.rs` and, since the second pass, the part about what can be merged in `valid.rs`.

Outside the packet's file list, each agreed with the coordinator: `core/src/plan/**` and `core/tests/plan.rs` (`Draft::join`), one call in `cli/src/transcript/bring.rs` (made by the coordinator), and the purge tests below. One more that I did not ask about: `cli/tests/cli/table.rs`, the length of the array `STATUS_NOWHERE`, 29 to 30. The join of the two branches had left 30 rows in an array of 29, and nothing compiled.

### Changed expectations

| Test | What is asked now | Sentence |
|---|---|---|
| core `a_void_goes_when_its_commit_is_published`, `every_selected_link_and_void_is_about_a_published_commit`, `of_a_private_session_nothing_goes_but_a_tombstone_to_a_remote_that_knows_it`, `whatever_the_remote_lacks_is_sent_or_held_back_with_a_reason` | A void of a pair that the remote has goes, a link of it unless the session is private | §5.5, rows Link and Void of the table "Eligible for R" |
| core `the_accepted_commit_is_the_one_of_the_note_or_of_the_ref` | With both: the ref's commit when it continues the note's | FORMATS §6 `trusted`; §5.5 step 4 |
| core, not on the packet's list: `one_pass_gives_what_a_walk_from_each_session_gives` (`walk.rs`, its reference); `a_link_that_answers_a_void_shares_the_session_where_the_void_is` (was `a_withdrawn_link_on_the_remote_does_not_count_for_the_link_that_answers_the_void`); `a_link_of_a_person_that_is_made_again_shares_the_session_where_the_withdrawn_one_was` (was `a_withdrawn_link_of_a_person_on_the_remote_shares_no_session`); `a_link_of_another_kind_that_is_made_again_shares_the_session_too` (was `a_link_of_another_kind_on_the_remote_shares_no_session`); `a_link_that_counts_on_the_remote_and_is_withdrawn_here_shares_no_session` | The link or void of a pair that the remote has goes, and with the link its session. New beside them: `a_link_of_a_private_session_counts_only_when_the_same_one_counts_on_the_remote` | The same rows Link and Void |
| cli `what_others_recorded_comes_back_too`, `a_ledger_with_a_session_of_mixed_scope_waits_for_allow`, `a_decision_about_one_session_does_not_keep_the_others`, `a_ledger_that_is_back_is_named_when_the_rest_is_refused`, `what_others_decide_during_a_restore_holds` | No assertion changed. The helper `knows_the_transcripts` puts the refs into B's store, as `transcript --fetch` leaves them | §5.5 step 7, "only when this clone captured that session" (D83 point 4) |
| cli `a_sync_that_ends_anywhere_is_completed_by_the_next_one`, `a_sync_in_which_one_call_fails_is_completed_by_the_next_one` | A's kept refs are those of the remote without the session that only B captured | The same |
| cli `a_dry_run_remembers_no_connection_that_was_cut` | B captured the session too, so the cut connection is still that of a transcript | The same |
| purge `Two::with_session` | B has captured a session of its own that stays (`codex:6`). See the note below | The same |
| purge `a_look_counts_while_the_copy_of_the_ledger_stays`, `abc_6_a_merge_that_was_killed_halfway_leaves_the_remote_known` | The purge says exactly the one note about the merge that it ended first (`purge_after_a_cut_merge`) | §5.5 step 4, a merge that was cut short is ended first |
| purge `abc_5_nothing_comes_back_with_a_fetch_that_crosses_the_purge` | The clone captured the session too and has sent it, so that the crossed `sync` still fetches the other clone's state. The assertions after each lock are the same | §5.5 step 7 |
| cli `sync::shared_with::the_comment_and_sync_agree_on_who_is_shared_with` (second pass) | In the open states a dry run says "not sent", and what would go is the withdrawal alone | §5.5, row "Link, Void": where R has a link of the pair, "a Void goes wherever its commit is now and whatever the sharing state is, `never` included" |

Note on `with_session`: the coordinator agreed to an extra capture of `codex:7` in B. That turned `a_pack_that_a_person_is_making_is_not_taken` red, because the session then has two states and `transcript` says so on standard error. A session `codex:6` in B does the same for the control question and leaves that test alone. No test of the directory relied on a purged session, or `codex:7`, that a clone has under the remote's kept ref only, but for `abc_5` in its crossing. That case has a test of its own now: `a_transcript_that_was_only_asked_for_goes_with_a_purge` (`sync/meanwhile/links.rs`).

A fault that a purge test found in my first version: with "a `fetch` removes only errors of a fetch" a purge by hand no longer removed a remembered `refused`. Now a push of a purge that the remote took does (`refusal_is_over`, called in `pushed.rs`). A purge that has nothing to push leaves the note for the next `sync`.

## Evidence

### Gate and tests

On the last state of the second pass (joined base `5aa58b8` and the changes of this pass, not committed):

| Run | Result |
|---|---|
| `scripts/gate fast` | `RESULT: PASS`, all eleven steps. `install::rewritten::a_squash_has_the_links_of_all`, known to fail about every second time, passed too |
| `gitregister`, test `cli`, `sync::` alone | 119 passed |
| `e2e`, whole package with the built binary | 485 passed, 0 failed |

The first pass was made on an older base. Its red results (`repair::beside_a_pack_that_git_refused_nothing_is_called_missing`, `lock::a_git_that_writes_has_the_lock_until_its_last_program_ends`, seven complaints of clippy) are gone with the join.

### Rule, break, red test

The second pass made four breaks itself: the note is not asked before a push is noted, the entry is not asked before a transcript goes back, the size is not asked, the note "nothing to restore" stays. The others are of the first pass, on its older base, and were not made again. Each break was made in the product source by a script, which ran the tests, put the file back and compared its checksum. "protocol" is `crates/core/tests/sync/protocol.rs` (the property tests over the product's own functions), with the promise of the model that it named. "cli" are the tests with real Git in `crates/cli/tests/cli/sync/`.

| Rule | Break | Promise | Red test |
|---|---|---|---|
| A merge that was cut is ended first | it is never ended | WhatCameInStays, AFinishedSyncLeavesNothing | cli `a_merge_that_was_cut_is_ended_before_anything_else`, `a_push_is_not_noted_over_what_was_accepted_meanwhile` |
| A merge is cut when the copy has a record that the ledger lacks | nothing counts as cut | WhatCameInStays | protocol `what_came_in_stays_whatever_is_cut` |
| The copy is what was accepted last when it continues the note | the note always counts | ARestoreBringsTheNewest, TrustedNeverGoesBack | protocol `a_restore_brings_the_newest_and_leaves_nothing_behind`, `what_was_accepted_last_never_goes_back`; cli `a_restore_asks_again_what_was_accepted_last` (its second case, where the other program was killed inside its merge) |
| A pushed commit is taken in only when copy and note are as the run left them | taken in always | TrustedNeverGoesBack | cli `a_push_is_not_noted_over_what_was_accepted_meanwhile`, `a_push_is_not_noted_when_what_was_accepted_is_half_given_up`, `what_a_done_sync_pushed_is_the_accepted_ledger` |
| The same | only the note is asked | TrustedNeverGoesBack | protocol `what_was_accepted_last_never_goes_back` |
| The same | only the copy is asked, as on `dev` | TrustedNeverGoesBack | cli `a_push_is_not_noted_when_what_was_accepted_is_half_given_up`; protocol `a_late_answer_is_not_noted_over_a_note_that_is_half_given_up` |
| The same | it is never noted | ADoneSyncIsNoted, AFinishedSyncLeavesNothing, ClonesSettle | protocol `what_was_accepted_last_never_goes_back`, `a_sync_that_ends_leaves_nothing_whatever_was_cut_before`, `after_two_syncs_each_every_clone_is_at_rest` |
| Only what continues the accepted ledger is merged | a missing ledger is an empty one; a replaced one is taken | TrustedNeverGoesBack | protocol `what_was_accepted_last_never_goes_back` (both) |
| An old look starts again | it counts | NoFalseAlarm | cli `an_old_look_is_not_a_replaced_history` |
| A void of a pair that the remote has goes | it waits for its commit | AWithdrawalReachesTheOthers, NothingStaysWithoutAReason | protocol `a_correction_arrives_where_the_link_did`; cli `a_withdrawal_goes_where_its_link_is` |
| A link that is made again goes there too | it waits for its commit | NothingStaysWithoutAReason | protocol `where_nothing_is_left_to_do_what_is_away_has_a_reason` |
| Private stays here | the mark is not asked | NothingPrivateIsSent | protocol `no_step_sends_what_may_not_go` |
| A private session bars the ledger that `--restore` puts back | no session bars it | NothingPrivateIsSent | protocol `no_step_sends_what_may_not_go` |
| Only published commits | any commit is published | OnlyPublishedCommitsAreSent | protocol `no_step_sends_what_may_not_go` |
| Transcripts at `all` only | at any level | NothingAboveTheLevelIsSent | protocol `no_step_sends_what_may_not_go` |
| Pending work waits | no work is pending | PendingWorkIsHeldBack | protocol `no_step_sends_what_may_not_go` |
| Work that only another remote has waits too | only local branches count, as on `dev` | WorkElsewhereIsHeldBack | protocol `no_step_sends_what_may_not_go`; cli `work_that_only_a_fork_has_is_held_back` (break in `tracking.rs`) |
| Only the refs of own sessions are read | every ref is read, as on `dev` | ATranscriptIsAskedFor | protocol `a_transcript_follows_its_entry_and_nobody_takes_it_away`; cli `a_sync_fetches_no_transcript_that_only_others_captured` |
| At `ledger` a ref with something replaced is read | none is read | ASettledRemoteIsClean | protocol `after_two_syncs_each_every_clone_is_at_rest` |
| A replaced transcript leaves the remote | it stays | ASettledRemoteIsClean | protocol `after_two_syncs_each_every_clone_is_at_rest` |
| A second look before a transcript is taken away | no second look | NoTranscriptIsLost | protocol `a_transcript_follows_its_entry_and_nobody_takes_it_away` |
| `--restore` asks once more, with the lock, before its push | it does not ask | ARestoreBringsTheNewest | cli `a_restore_asks_again_what_was_accepted_last` |
| `--restore` joins a new start | a new start is left alone, as on `dev` | ClonesSettle | protocol `after_a_loss_the_clones_come_together_whoever_restores_first`; cli `a_restore_joins_what_somebody_else_put_back`, `what_the_new_start_replaced_does_not_come_back` |
| Session refs go back at the end of every `--restore` | only with the ledger, as on `dev` | ARestoreLeavesNothingBehind | cli `a_second_restore_finishes_the_first`, `a_transcript_goes_back_after_its_entry` |
| A transcript goes back only behind its entry, judged by the ledger that is there then | the entry is not asked; judged by the local ledger | ARestoredTranscriptHasItsEntry | cli `a_transcript_goes_back_after_its_entry`, `what_the_new_start_replaced_does_not_come_back`; protocol `a_transcript_does_not_go_back_with_a_ledger_that_lacks_its_entry` (the entry is not asked) |
| Two histories over a limit are not joined | the size is not asked | (§7.2) | cli `two_histories_are_not_joined_over_the_limits` |
| "nothing to restore" only when nothing goes back | the note stays | (REQ-LEDGER-005) | cli `a_second_restore_finishes_the_first`, `a_missing_history_is_restored` |
| A `fetch` removes only what a fetch can say | any error | (M4-5b, point 3) | cli `a_fetch_removes_only_what_a_fetch_can_say` |
| A push of a purge that was taken removes `refused` | it stays | (REQ-SYNC-006) | cli `purge::remotes::a_remote_that_refuses_is_finished_later` |
| Under the lock a transcript is not fetched when a purge came between | the question is taken out of `bring_locked` | Purge.PurgedStaysAway | cli `purge::traces::abc_5_nothing_comes_back_with_a_fetch_that_crosses_the_purge` (the coordinator's condition 3) |

### The new tests on the old code

This is of the first pass. Of the tests of the second pass, those for the faults 2 to 5 and 7 were red on the code as the first pass left it. `two_histories_are_not_joined_over_the_limits` was red there too, but in its first version, which looked for the sentence in the wrong field; in its present form it was shown red by taking the question for the size out. The two fixed orders of fault 6 pass on the first pass's code, because the product was right there; they are red with the break that each is for.

The tests with real Git ran against an export of the copy's `HEAD` of that time (with today's `transcript/bring.rs` and `table.rs`, because the join does not compile without them). 12 of the 15 failed there, and I read each message for the reason:

- Finding 17, `a_push_is_not_noted_over_what_was_accepted_meanwhile`: A holds records of B's ledger neither in its own ledger nor in the copy. The variant `a_push_is_not_noted_when_what_was_accepted_is_half_given_up` has a noted commit where there must be none.
- Finding 18, `a_second_restore_finishes_the_first`: no session ref goes back in the second run, two are expected.
- `a_merge_that_was_cut_is_ended_before_anything_else` (the merge is not ended), `a_restore_asks_again_what_was_accepted_last` (the older commit is put back), `a_transcript_goes_back_after_its_entry` (it goes back without its entry), `what_the_new_start_replaced_does_not_come_back`, `a_withdrawal_goes_where_its_link_is` (no void is sent), `a_sync_fetches_no_transcript_that_only_others_captured` (a call of `git fetch` for it), `work_that_only_a_fork_has_is_held_back` (the transcript is sent), `a_fetch_removes_only_what_a_fetch_can_say` (the note is gone).
- `a_restore_joins_what_somebody_else_put_back` stops at its first new expectation, the sentence that names `--restore`; the later ones about the join were not reached on the old code.

Three pass on the old code too, because they hold a promise that was kept already: `what_a_done_sync_pushed_is_the_accepted_ledger`, `an_old_look_is_not_a_replaced_history`, `a_transcript_that_was_only_asked_for_goes_with_a_purge`. The table above shows the break that turns the first two red.

### Property tests

The default is 400 seeds for each of the 9 kinds, 3,600 cases. It takes about 9 s of the whole `sync` test binary (19 s) in the fast gate, on 4 cores.

By hand, with `GITREGISTER_PROTOCOL_RUNS=11112` in a release build: 100,008 cases, seeds 0 to 11111 for each kind (a case is made from `seed * 9 + kind`), in 230 s. All hold.

The first such run found one promise broken in 18 cases (first: kind 1, seed 6044, `TrustedNeverGoesBack`). The fault was in the test, not in the product: a `sync --accept` that is killed inside its merge has moved the copy to the ledger that the user accepted. The model allows this (`run[p].how = "accept"` of any program of the clone), and the test asked only the program whose step it was, of which a kill has none. `moves_forward` in `protocol/promises.rs` now says what the model says. The three breaks that this promise carries were made again afterwards and are red.

### Hand trial

This is of the first pass; the trials of the second are under "Tried and found right". Two clones and a bare remote under `mktemp -d`, the built binary, a stand-in `git` on the `PATH` that kills the program (signal 9) between the two transactions of step 4. Afterwards the copy had 4 records and the ledger 2. From that state, made anew for each command:

- `sync --dry-run` changes nothing and says what the merge would bring.
- `sync`, `fetch`, and after a loss of the register plain `sync` (which says `missing`), `sync --restore` and `sync --accept` each end the merge and say "an earlier run was cut short while it merged its ledger, and that merge was finished first."
- After a loss both clones restore: the second one makes a commit with two parents, the next `sync` of the first merges it, remote and both clones have the same 6 records, and `verify` passes in B. The test `a_restore_joins_what_somebody_else_put_back` runs it in both.

### Old Git

`gits()` in the tests of `sync/meanwhile/` runs each case with the pinned Git and with `$GITREGISTER_TEST_OLD_GIT`, which the dev shell sets.


## Not done / known gaps

- By chance the property test finds two breaks seldom or never: "asks only the copy before noting a push" and "a lost ref goes back whatever the ledger there says". Since the second pass each has a fixed order of steps in the same world.
- `NoHonestTranscriptIsRefused`, `EveryPushIsFollowedEverywhere`, `AWaitingPushIsShownEverywhere` and `ASyncEnds` are not in the property test: the first belongs to M4-5a, the next two to M4-5b, the last is a promise about time.
- D78 item 8 (the sentences of `private` and `share none` about the window of a push) is not in the product. It is outside the file list.
- The hand trials and all tests ran on Linux only, as root in a container. Mutation testing and `gate full` were not run. The run of 100,008 cases of the property test is of the first pass; the second pass ran 36,000 of the unchanged generator on the product with a break that it does not notice, and no promise broke.
- The question that fails in fault 2 was made to fail in a test; an output of 256 MiB was not made.

## Needs a decision

None that stops this packet.

## For the architect

- ARCHITECTURE §5.8, row "signatures", says that history on the remote is a line and that a commit with two parents was not made by `sync`. A join of `--restore` has two parents. Suggested: "`sync` pushes one commit on top of the remote's, so that history is a line, but for a `--restore` beside a new start: it makes one commit with two parents, the remote's first. Every commit is judged alike (DECISIONS D54)." DECISIONS D54 point 1 needs the same.
- M4-3 (signing) is not built. It must keep both parents of a join, and sign in `push_back` too.
- The routine for a caller that holds the lock is `Steps::end_merge(machine, lock)` in `crates/cli/src/sync/receive.rs`. M4-5a and M2-9 can call it as it is.
- The row `Store.TheLedgerCatchesUp` in `verification/models/README.md` still says "To write (M2-9)" for `repair`.

## Out-of-scope observations

- `core/src/forge/held.rs`: `counts` counts an unsent withdrawal of a session that is private and purged, which `sync` never sends (see "The comment and `sync`").
- What the first pass listed here as red on the older base is green on the joined one. That holds for the e2e test `a_lineage_is_shown_and_repaired_at_every_step` too.
