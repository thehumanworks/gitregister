PACKET: M3-15-unreached-commit-waits
STATUS: done
REQS: REQ-LINEAGE-001, REQ-CAPTURE-008, REQ-NFR-003, REQ-NFR-004, REQ-NFR-008, REQ-QUERY-009

A commit that somebody replaces before a drain has decided it keeps its session. A drain that finds that nothing reaches the commit writes down when, keeps the event for 60 seconds, and decides the commit as soon as Git names the pair. One case with two pairs is still lost, and needs your decision (below).

## What changed

- `crates/core/src/drain/tried.rs`: `Tried` reads and writes `unreached`. A file without notes has the bytes it had before. The time is compared here (`awaits_pair`), with the rule itself in `chains.rs` (`is_over_for_pair`), so the round and the look before the lock use one function.
- `crates/core/src/drain/round/{mod,commits,finish,news}.rs`, `queue.rs`: the round takes the notes from `tried` when it begins and gives them back when it ends. A noted commit has a fate of its own, `Unreached`:
  - Every later round of the same drain looks at it again. So a pair that comes while a drain runs is handled by that drain, and does not wait for another one that may never start.
  - It takes no place from other events, and it is not named in `decided`.
- `crates/cli/src/drain/queue.rs`: a noted commit is no work until its time is over, and its note is not lost when the event has no place in a round.
- **The narrower rule of M3-12 is gone**, with the field `recalled` that carried it.
- **The check for a withdrawn session in `needed` is removed** (`crates/core/src/drain/rewrites.rs`), because nothing can reach it. The walk starts only from sessions that a commit has with the temporary commits and lacks without them. If one of them was withdrawn from a commit on the way, that commit would have to have it by a record or an earlier batch, and then the commits after it would have it without the temporary ones too.

`status` needed no change: it counts the event under events and commits, and not as waiting for a transcript. There is a test for it now.

Choices that the specification leaves open:

- **A commit that Git does not have** is still dropped at once, noted or not. It can never be decided, whoever names it later.
- **A full `tried`.** 10,000 counts, 10,000 names and 10,000 notes would be more than the 1 MiB that the file may have. The notes then get the room that the others leave, 3,900 at the least, the oldest events first. A commit without a note stays too, and the next drain looks at it.
- **A `tried` of a newer version** cannot be written, so the commit stays until that version drains. Dropping it could lose the session. Until then every start of a drain finds work.
- **A noted time that is still to come** counts as now. Alone in the queue such an event is no work, as the text says, so the note is put right only by a drain that runs for another reason.

New files (you staged them after the restart): `crates/core/tests/drain/unreached.rs`, `crates/cli/tests/cli/install/amended.rs`, and this report.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast` on the final tree, run again after the restart)
- e2e: `cargo test -p e2e` after `cargo build --workspace`: 232 passed, 0 failed, on the final tree after the restart. I added no test there; the new tests with real hooks are in `crates/cli/tests/cli/install/amended.rs`.
- **Real hooks, both Gits, only the hooks' own drains.** Runs in which the session is on the final commit with the replaced commit as its origin, on `3f12272` and now, at a load of about 105 to 175, most of it from other work:

| The agent's commit, then a person's amend at once | 2.56.1 before | 2.56.1 now | 2.34.8 before | 2.34.8 now |
|---|---|---|---|---|
| one commit, one amend | 20 of 20 | 20 of 20 | 13 of 20 | 20 of 20 |
| one commit, two amends | 10 of 20 | 20 of 20 | 9 of 20 | 20 of 20 |
| `cherry-pick` of two commits | 5 of 20 | 20 of 20 | 5 of 20 | 20 of 20 |
| `rebase` | 6 of 20 | 20 of 20 | 5 of 20 | 20 of 20 |
| `rebase --quit` at an `edit` stop | 0 of 20 | 20 of 20 | 1 of 20 | 20 of 20 |

  Chance decides these runs, as the first row shows: the drains start late on a busy machine. So a second test makes sure that a drain has seen the commit gone before Git names the pair. Before: 0 of 2 in all ten cases. Now: 2 of 2 in all ten. That second test and one natural run of each way are in the suite. The 20 runs were made by hand with a loop that is not in the product's tests.
- **The new tests**: 11 of the 12 tests in core `drain::unreached` failed before the rule was built. The other one is that a commit which Git does not have goes at once.
- **Property** (acceptance 4), `unreached::when_the_pair_comes_does_not_matter`: 5,000 cases in the suite, and 200,000 once by hand, some with drains that are killed. The older property of the temporary commits held for 100,000 cases with the new rule.
- **No work** (acceptance 3), cli `drain::counted::commits_that_wait_for_their_pairs_cost_nothing`: 0 Git commands and 0 locks, for 1 and for 1,000 noted commits.
- **An aborted rebase** (acceptance 2), cli `install::amended::an_aborted_rebase_leaves_nothing_after_a_minute`: both Gits, and a drain whose clock is 60 seconds ahead.
- mutation check: the 55 mutants of the changed lines in `core`: 44 caught, 9 did not compile, 2 missed. Both missed ones were in `Tried::names` (`tried.rs:70`), which only a cli test covered. I added core `drain::tried::what_is_said_of_an_event_is_known`, and with each of the two put in by hand it fails. The whole set was not run again after that test. Two examples of what was caught: `>=` made `<` in `is_over_for_pair`, and `wait_for_pair` made to return `None`.

Older tests that changed, each because of the minute:

| Test | Now |
|---|---|
| core `news::a_commit_that_was_just_amended_stays_for_the_next_drain`, `news::a_commit_that_was_just_amended_stays_when_an_event_is_the_news` | The same, and the commit is still there after 59 seconds and gone after 60 |
| core `news::news_keeps_no_lost_commit_for_more_than_a_day` | Replaced by `a_lost_commit_stays_for_a_minute_also_after_its_day`: the minute begins when a drain finds the commit lost, also after its day |
| core `rewrites::a_commit_that_nothing_replaced_is_dropped`, cli `drain::waiting::a_commit_that_is_gone_is_dropped` | Dropped after the minute; what Git does not have goes at once as before |
| core `chains::what_rests_would_have_changed_nothing` | One drain more at the end, a minute later |
| cli `install::rewritten::an_aborted_rebase_leaves_nothing` | Replaced by the test of acceptance 2 |
| cli `install::squashed::a_commit_that_was_amended_before_a_squash_is_decided`, one test each in `install::detached` and `install::temporary` | They have a commit of which Git never says what became of it. It stays for the minute, and then the queue is empty |

In the test in `install::temporary` the queue is now held before the first commit and not after it. Whether a drain saw that commit first was chance before.

## Not done / known gaps

- The case under "Needs a decision".
- The property does not make failures of Git, a pair that comes later than 59 seconds after the amend, or a marker without the name of a session. When the event of the old commit comes after its amend, which no hook does, it only checks that no session is lost, not that none is added.

## Needs a decision

**Two pairs, more than a minute apart, still lose the session of the first commit.** An agent's commit A was amended to B while a rebase was under way, the rebase was given up with `--quit` more than 60 seconds later, and then B is amended to C. The drain of the new commit finds the pair A to B older than 60 seconds and B gone, so it is done with that pair at once (DECISIONS D55). The event of B now waits for its own pair, but A's session has nowhere to go any more. Measured in core: with the pair 60 seconds old C has the session, with 61 it has none.

My recommendation: a pair whose new commit has a note stays as long as the note does. It concerns the two places that ask `is_recent`: `left` in `round/rewrites.rs` and `resting` in `chains.rs`. I have not tried it. ARCHITECTURE 5.1 says "it stays for 60 seconds after its time", and the packet excludes other time limits, so I left it.

## Out-of-scope observations

- cli `install::drained::what_the_hooks_queue_is_done_in_the_background` failed once, in a run at a load of about 200, with one `session` event left. It passed in every run after that, the gates included. From reading it: it waits until the session is captured, but the drain of the commit before can have captured it while the event of the stop is still in the queue.
- The copies for the runs above and all logs are in `.work/m35c-mut/m315`. I deleted the two build directories there (`before/target`, `new/target`) after the last gate run.
- ARCHITECTURE 5.1 still has the sentence "Until packet M3-15 is built the rule is narrower".

## Round 2

The open case is closed: a pair whose new commit is gone stays while that commit has a note. In your example C now has A's session, whether the first pair is 61 seconds or an hour old.

**Only the note was missing.** That a pair stays while a rewrite in the queue names its new commit was already so. The new core test for it, `unreached::an_old_pair_stays_while_a_rewrite_leads_on_from_it`, passes on the code of round 1 too.

### What changed

- `crates/core/src/drain/round/rewrites.rs` (`left`, `left_rewrites`) and `finish.rs`: at the end of a drain a pair also stays when its new commit keeps a note, however old the pair is. What leads to such a pair stays with it, as before.
- `crates/core/src/drain/chains.rs` (`resting`, new field `Around::noted`) and `crates/cli/src/drain/queue.rs` (`has_work`): such a pair is no work until the minute of the note is over. Without this every hook would start a drain for it.
- When a ref reaches the new commit again, the next drain that has work gives it the session, at the latest when the minute is over.

One detail beyond the wording: when Git fails or is busy for the new commit, its note can be older than a minute and still stay with the event. The pair then stays with it too, because the commit is itself kept.

### How long such a pair can stay

Until the first drain that runs 60 seconds or more after a drain first found the new commit gone. That drain drops the commit, its note and the pair together. The age of the pair does not matter. No timer runs, so without a drain nothing goes, as with every event.

It stays longer only while the commit's event does:

- while Git is at work in that worktree;
- while Git fails, which ends at the third failure;
- while `tried` is of a newer version.

A pair that a rewrite of the queue leads on from stays as long as that rewrite, as before.

### Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, on the final code)
- e2e: `cargo test -p e2e` after `cargo build --workspace`: 232 passed, 0 failed
- **Tests, red before the rule**: core `unreached::an_old_pair_stays_while_its_new_commit_is_noted` (61 seconds and an hour, and 0 and 60), `an_old_pair_goes_with_the_note`, `an_old_pair_is_decided_when_its_new_commit_is_reached_again`, and the property `when_the_pair_comes_does_not_matter`, which now makes an older pair before the amended commit in part of its cases.
- **Real hooks, both Gits**: cli `install::amended` has a sixth way, "quit, amended before". The hooks write both pairs, and the test sets the time of the first one back by an hour while the rebase is stopped. With the rule taken out, the test in which a drain has certainly seen the commit gone fails.
- **Aborted rebase (acceptance 2 again)**: `an_aborted_rebase_leaves_nothing_after_a_minute` passes unchanged. New is `an_old_pair_of_an_aborted_rebase_is_gone_after_a_minute`: a commit amended during the rebase, with a pair an hour old. `status` counts the commit and the rewrite, and a drain 60 seconds later leaves nothing. Both Gits.
- **Cost**: cli `drain::counted::an_old_pair_of_a_commit_that_waits_costs_nothing`: 0 Git commands and 0 locks until the minute is over.
- **Property of `bound.rs`**: its rewrites are now up to 150 seconds older than the queue, so two can be more than a minute apart. It passed before the rule as well: all its rewrites are there before the first drain, so no pair comes too late. The property in `unreached.rs` is the one that shows the rule. Once by hand: 60,000 cases of `bound.rs` and 100,000 of `unreached.rs`.
- mutation check, two lines broken by hand:
  - `noted.contains(commit)` taken out of `left`: 4 core tests and 3 cli tests fail.
  - the line with `around.noted` taken out of `resting`: `chains::a_rewrite_rests_while_its_new_commit_is_noted`, the cost test and the unit test `an_old_rewrite_is_work_when_the_minute_of_its_new_commit_is_over` in `drain/queue.rs` fail.
- mutants of the changed lines: core 11, of which 7 caught and 4 did not compile; cli 3, all caught.

### Correction to round 1

The table of changed tests lacks an eighth row: the cli unit test `an_event_without_a_place_is_named_when_it_was_tried` in `drain/queue.rs`. An event without a place in a round is now also named when it has a note, and the test covers that.

"Needs a decision" of round 1 is settled by this round. Nothing new needs one.
