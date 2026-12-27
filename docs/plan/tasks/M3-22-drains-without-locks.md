# M3-22: drains without locks, as the model has them
Milestone: M3    Agent: implementer    Depends on: M3-20 (it changes `crates/cli/src/drain.rs`), M4-4a-purge (for point 4's `purge` half; the rest does not wait for it)

## Goal
On a file system without locks, two writers of one file at the same moment lose no write, and a drain that stood still for more than an hour (a machine that slept) can no longer undo what a later drain wrote of a session. `repair` and `purge` announce themselves there as a drain does. DECISIONS D85 (it refines D41), ARCHITECTURE 5.1 "Leftovers".

Read first: `docs/plan/reports/MODEL-announce.md` (the fault as steps of the product, the trial with the built program, the two traps), DECISIONS D41 and D85, M7-5 item 29 (line "Added on 2026-12-25").

## Requirements
- REQ-CAPTURE-009: a hook only records a small event; what it recorded is not lost.
- REQ-STORE-007: a crash or a second writer never loses what was reported.
- REQ-NFR-004: no hook waits; where locks work nothing changes and `state/drains/` is never made.

## Model
`verification/models/drain/Announce.tla` (`Announce.cfg` in the fast gate). The model assumes that two hooks at once lose no event, so point 1 comes first.

| Step of the model | Code |
|---|---|
| `Announce`, `Look`, `GiveWay` | `crates/cli/src/drain/announce.rs`, `crates/cli/src/drain.rs` (the call after `Unsupported`) |
| `TakeAway` (an old directory: what is in it, then the directory; a failure means giving way) | `announce.rs`; `crates/cli/src/repair/drains.rs` for `repair` |
| `WritesState` (written in the drain's own directory, renamed from there; a rename that finds nothing ends the drain) | the three places where a drain writes to `state/` (`crates/cli/src/drain/round.rs`, `crates/cli/src/drain.rs`) |
| `Ends` (the directory goes) | `crates/cli/src/drain.rs` |

Property tests, each with `// model: Announce.<name>`: `NoTwoFoldAtOnce`, `WhoWritesHasSeenWhatIsThere`, `NoEventIsLost`, `NoFileWithoutItsDrain`, `WhoGivesWayTouchesNothing`, `AKilledDrainIsInTheWayForAnHour`, `EveryEventIsTaken`, `ADrainEnds`. If the code needs a step that the model does not have, stop and report.

## Design
Fixed:
1. **A temporary name of the writer's own** (M7-5 item 29). Every file that the host replaces by a rename is written under a name that no other process takes (the process ID and a count are at hand; no clock, no random source in a pure crate). `repair` removes those that a killed writer left outside the store, by age, where it removes other leftovers (item 69). The test with two hooks at once and no locks that the audit of M3-11 ran (`.work/_scratch/audit-m311-2/t26.py`: one event lost in 22 of 60 pairs) becomes a test of the suite; so does the one with two `pause` at once.
2. **The announcement is a directory** `state/drains/<name of its own>/`, made once. What the drain replaces in `state/` it writes there and renames from there. The host gets one call that writes and renames without making a missing directory (today `before_write` and `create_parent` make one, and a drain would bring its own directory back). A rename that finds nothing to rename ends the drain; its events stay; one line in the log.
3. **Taking away.** A directory older than one hour is taken away by any drain before it reads anything: what is in it first, then the directory; when either fails, the drain gives way (today `announce` goes on past an old file that it cannot remove). The age: the time that the file system gives the directory against this drain's clock; more than an hour ahead counts as old.
4. **`repair`, before it puts events back, and `purge`** announce themselves in the same way where the lock answers "not supported", and end with status 1 and the words that another gitregister command is running when they have to give way. `repair --nothing-running` takes all announcements away first (the order of `dev` today; keep it).
5. A file that an older version left in `state/drains/` (the announcement of D41) counts as an announcement by its age and is removed like one.

Your choice: the names, where the directory's name is kept during a drain, the shape of the host's new call.

Not wanted: a clock in the decision whether a drain may write; a lock file with a fixed name; a change where locks work (measure: `state/drains/` does not exist after the whole suite with locks).

## Files
May create or change: `crates/host/src/files.rs`, `crates/host/src/host.rs`, `crates/host/src/real.rs`, the host's fake and its contract tests, `crates/cli/src/drain.rs`, `crates/cli/src/drain/announce.rs`, `crates/cli/src/drain/round.rs`, `crates/cli/src/repair.rs` (the order of point 4 only), `crates/cli/src/repair/drains.rs`, `crates/cli/src/repair/events.rs`, `crates/cli/src/repair/leftovers.rs`, `crates/cli/src/purge.rs` (point 4 only, once M4-4a has landed), `crates/cli/tests/cli/**`, `tests/e2e/tests/**` (new files), `docs/plan/reports/M3-22-drains-without-locks.md`.
Must not change: the specification, the models, the decision of a round in `crates/core`, what a drain does where locks work, any existing test's expectation without naming it and its reason in the report.

## Acceptance
1. Two hooks at once without locks: no event lost in 200 pairs (a test that failed before, with the count of the failures before in the report); two `pause` at once: neither fails.
2. `drains_without_locks_in_any_order_lose_no_event` (`crates/cli/tests/cli/drain/unlocked.rs`): generated runs of two or three drains, one inside the other at any call, with kills and with an hour that passes for a drain at work; the state of each session equals the fold of all events that came and no longer wait. 100,000 cases once by hand, the seeds in the report.
3. `a_drain_that_was_taken_over_replaces_nothing` (the same file): the trace of the model's fault, red on `dev` (the phase ends as `stop` where it must be `end`), green now.
4. The trial of the modeler with the built program (a drain held at its `git update-ref`, the second one's clock 61 minutes ahead), 20 rounds: the phase is `end` at the end in all of them.
5. `repair` beside a drain without locks: `repair` gives way and says so; `a_killed_drain_is_not_in_the_way_when_nothing_is_running` passes (it belongs to M2-9; if that packet has not landed, write it here).
6. With locks: no test changes its expectation, `state/drains/` is never made, and the hooks' time is as before (the existing measure).
7. Linux: the unlocked tests pass on the build machine (`scripts/remote`), where the stand-in for a file system without locks is the suite's own.
8. `scripts/gate fast` passes.

## Out of scope
A file system with locks for one machine and none for another; a drain without locks that asks again; network file systems (M7-5 item 94). The rest of M7-5 item 69 (temporary files in places that no drain writes).
