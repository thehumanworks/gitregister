# M3-21: the order of a round, news of a family, and the last capture
Milestone: M3    Agent: implementer    Depends on: M3-20 (landed)

## Goal
After M3-20 every drain ends; this packet makes what a drain decides right in the cases that the model `drain` found in its rounds 4, 5 and 5b. A busy agent no longer holds up the commits of others, a commit hears of a sub-session that was captured for another commit, and a commit whose session's file is gone or cannot be read is decided from what the store has. No link is lost on `dev` by these faults today except in the cases of D88; several are late by up to a day.

## Requirements
- REQ-CAPTURE-008: capture never blocks or fails a commit.
- REQ-CAPTURE-009: what the hooks queue is decided, also after a failure.
- REQ-NFR-004: the hooks stay fast; a round is not made slower where there is room for all.

## Design
Fixed: ARCHITECTURE §5.1 "A drain ends" (rule 3 as it reads now: `fresh-first`, `until-read`, the first commit read whatever the room is) and step 3 of the writes; §5.2 "Decided again" (the last capture; news of a family); DECISIONS D82, D88 and D92. The room of a round, what is linked, and the three rules of M3-20 do not change.

1. *`fresh-first`* (D92 point 1; M7-5 item 78): the order of the families comes from `Folded::sessions` (`crates/core/src/drain/round/sessions.rs`) and inside a family from `Looker::family` (`crates/cli/src/drain/family.rs`), whose early return (no look at the sub-sessions when the main transcript has no room) goes. The drain notes already which sessions had room (`Settled::look`); the shell is told and goes over the families twice.
2. *`until-read`* (D92 points 3 and 4): in `Captured::answer` (`round/commits.rs`) the flag counts only a transcript that has no room in this round and that no earlier round of this drain had room for (`carried.settled` gets a question for it); `Matched::to_look_at` (`round/candidates.rs`) asks again for the first commit's family when it had no room, so that the shell reads it.
3. *`family-news`* (D92 point 2; item 79): `tell_commits` (`round/news.rs`), `has_news` and `is_awaited` in `Captured::answer`, and `crates/cli/src/drain/news.rs` for changed files: a session's news is news for the commits that have a session above it as a candidate, at every level (`SessionFacts` and the ledger's entries have the parent; a session's state file does not).
4. *The last capture* (D82 point 2, D88; items 86 and 87): `carried.failed` counts only while the session cannot be read in this round, in both places (`is_unread` in `decision.rs`, `missing` in `candidates.rs`), and it is not simply dropped; the third place is a session without a state file that only a marker names, whose file is found and cannot be read. `core` hears of the failure and of what the store has, so that the rule is one function there; the test world of `core` answers as the shell does. A sub-session whose file is gone is found by the parent in the ledger's entries.
5. *Item 90*: a test for the condition of rewrites (`round/rewrites.rs`, `is_handled` with `state/tried`); the auditor's generator and seed 12066 are in `.work/_scratch/audit-m320d/rewrites-diff.py`; the mutant that puts the old condition back must die.

Your choice: names, where the notes live, how the shell is told.

## Model
`verification/models/drain/Drain.tla`, six configurations (`verification/models.txt`). The table "The whole table for packet M3-21" in `docs/plan/reports/MODEL-drain.md` is part of this packet: each promise, its scenarios and what its property test carries, with the two rows that round 5b changed on top. Property tests, marked `// model: Drain.<promise> (<scenario>)`: `no_link_is_overlooked` and `no_event_is_held_up` (new); `two_drains_that_take_turns_decide_every_event` without its limit; `every_event_is_decided_by_some_drain` without its exception (commits in two worktrees, a marker that names a sub-session, a rebase in one of the two). In `crates/core/tests/drain/properties.rs`: the exception in `is_awaited` goes, `is_looked_at` asks the markers of every commit in the queue, `note()` notes the whole family. Scenario tests in `crates/cli/tests/cli/drain/scenarios.rs`: `news_elsewhere`, `news_meanwhile`, `held_up`, `held_behind`, `vanishes`, `sub_vanishes`, `taken`, `appears`, `newer`. `late_starts` changes: the sub-agent writes on and a commit comes in each round; say the old and the new numbers. If the code needs a step that the model does not have, stop and report (D66).

## Files
May create or change: `crates/cli/src/status.rs`, `crates/cli/src/status/**` and its tests (round 2, point 9), `crates/core/src/drain/**`, `crates/core/tests/drain/**`, `crates/cli/src/drain.rs`, `crates/cli/src/drain/**`, `crates/cli/tests/cli/drain.rs`, `crates/cli/tests/cli/drain/**`, `tests/e2e/tests/drain_ends.rs` (a case more, no changed expectation), `docs/plan/reports/M3-21-drain-order-and-news.md`.
Must not change: the specification, the models, `crates/cli/src/place.rs`, the room of a round (`MAX_HELD`), any existing expectation without naming it and its reason in the report.

## Acceptance
1. Each scenario test fails before its rule and passes after; the report has the table of rule, test and what failed.
2. Each property is seen to fail with its rule taken back, at the suite's number of cases; `no_event_is_held_up` and `no_link_is_overlooked` hold for 200,000 cases run once by hand (say the seeds).
3. The exceptions of the two older properties are gone from the test code, not widened.
4. The mutant of item 90 dies; the mutation line of the report covers `crates/core/src/drain/round/`.
5. A round with room for all asks the shell for nothing more than on `dev` (a test that counts the questions).
6. `scripts/gate fast` and the end-to-end package pass; the hooks' timing tests are named with their times.

## Round 2 (2026-12-28, after the audit `docs/plan/reviews/M3-21-audit-partial.md`; the lead of piece C)
**Part 1: needs no model.**
1. *What the store has is asked for only when a commit is to be decided* (findings 4 and 5). The question about every session of the store (`View::learn_all`, `Family::stored`, `Family::gone`) is asked when a commit is due for a decision in this round and not because a commit is in the queue: while commits only wait, a round costs what it cost on `dev` (ARCHITECTURE 5.2: a waiting commit costs nothing between two decisions). The candidates of a commit that is due can include families that the round looked at for a capture, so what the store has of those is asked for then too. `core` says when (one function), the shell asks.
2. *No size and no damaged entry ends the rule without a word* (finding 4). Above 10,000 sessions the question is asked in pieces, as `learn_ids` does. When a piece cannot be read because an entry in it is damaged, the others in it still count: the piece is halved until the damaged one is alone. A damaged entry that stands alone hides at most itself, and the log says once in the drain that an entry could not be read, by the means that the log has. A fault of Git itself (no answer at all) is not a damaged entry: it is not halved without end, and the commit that is due then fails with a counted try instead of being decided without its session.
3. *The extra drain of `no_event_is_held_up` grows too* (finding 3): in it the busy transcripts grow between its rounds, as in the drain before it (`extra_grows` in `docs/plan/kit/audit-m321/mut.py`). If it then fails, that is a finding: stop and report the seed.
4. *What the first report left out* (finding 6): `Looked::had_room` without `Failed` gets a test that fails when `Failed` is taken for one that had room, or the change goes; `is_kept` in `properties.rs`, "a rewrite may stay when a newer version wrote `tried`", goes into the table of changed expectations with its reason, or goes.

**Part 2: what the model's round 6 found** (`docs/plan/reports/MODEL-drain.md`, "Round 6" and "Round 6b"). The rules are in its "Text for the specification" and count as fixed, although `docs/spec` does not have them yet.
5. *The state file of a session that cannot be written* (`fold-again`, `unwritten-stays`; M7-5 item 128): steps 1 to 7 of the table "The steps for the implementer" of the report's round 6b, as they stand there. Step 3 of round 6 was wrong: every carried session goes into `round.changed`, so a later round of the turn writes its file again.
6. *A sub-session that is gone and has an event of its own* (`SubGone`): step 8.
7. *A session that only a marker names, with neither file*: needs no step of its own. Step 9 is not built (the lead, on the model's round 6b: it would search for every commit that waits for a session that is nowhere, against D42).
8. *What the search of a round finds counts for every commit of the round* (`found-for-all`): steps 10, 11, 12 and 14.
8a. *A search whose places cannot be looked at* fails, with the commit that names the session, the other commits of that worktree whose markers name nobody: step 13 (the lead took it: the other way loses a link for good, and this way `repair` brings a set-aside commit back).

9. *It is not silent* (the architect, 2026-12-28): a session whose state file cannot be written has one line in the log for each drain, and `status` says beside the waiting events how many wait for this reason, also in `--json`, also when what waits is only a commit (step 11).

Tests of part 2: every row of the table "Property tests" in that report, with the change of `world.rs` that it asks for. An exception that the table takes away goes; none gets wider.

Acceptance of part 2: each step taken back fails a test that the report names (steps 3, 5, 7 and 11 are the easy ones to miss); `no_link_is_overlooked`, `no_event_is_held_up`, `every_event_is_decided_by_some_drain` and `two_drains_that_take_turns_decide_every_event` hold for 200,000 cases run once (`--release`, side by side); the counted tests keep their numbers; `scripts/gate fast` passes; the report gets "Round 2, part 2".

Acceptance of part 1: a test for each that is red before; for 1 one that counts the questions while a commit waits and an agent's turn ends (equal to `dev`'s), for 2 one with the limit made small (the size of a piece is a parameter in the test, or a store in pieces of the real size if that is quick) and one with a damaged entry beside the needed one; the report `docs/plan/reports/M3-21-drain-order-and-news.md` gets a section "Round 2" at its beginning and its older statements that are no longer true are corrected.

## Round 3 (2026-12-28, decided by the architect; the race that pieces F and H found on `main`)
`install::rewritten::a_squash_has_the_links_of_all` is red in 12 of 80 runs (H) and in 6 of 12 (F): the squash commit gets a fourth link, copied from a temporary commit that was amended. ARCHITECTURE 5.4 forbids it when a real old commit is known, but the rule looks at one batch only.

*Cause, as the architect read it; no trace shows it yet*: `look` lists the queue while the rebase still runs, so the round has the amend pairs of the temporary commits and not the pairs of the rebase. `standings` asks later in the same round whether the worktree is busy. By then the rebase has ended, so the amends are handled alone.

*Rule*: Git runs `post-rewrite rebase` before it removes `rebase-merge` (`rebase-apply` for the other backend). So after `standings`, a round that holds a rewrite of a worktree that is not busy lists the names of the queue once more. If a rewrite of that worktree is there that the round does not have, the worktree counts as busy in this round, and the next round takes all of it together. It costs one listing of a directory, and only in rounds with a rewrite.

*Order of work*: (1) the cause is shown first, by a test with the fake machine or in `core` that has the order without timing and is red on today's code; (2) the model gets a rebase that ends between the listing and the question, with its amends in the queue, and the promise that a temporary commit is no origin when a real one is known; another order that breaks it stops the work and goes to the architect; (3) the code; (4) the squash test 200 times.

## Out of scope
A sub-session that a marker named never ends (M7-5 item 106). A session that edits in a worktree from which none of its events came (item 107). A drain that dies at the same transcript every time (D88 "Not closed"). `scan`. The room and the memory of a round (M7-1).
