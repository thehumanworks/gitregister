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
| `Announces`, `LooksAround` (which also takes away), `GivesWay` | `crates/cli/src/drain/announce.rs`, `crates/cli/src/drain.rs` (the call after `Unsupported`) |
| `TakeAway` (an old directory: what is in it, then the directory; a failure means giving way) | `announce.rs`; `crates/cli/src/repair/drains.rs` for `repair` |
| `WritesState` (written in the drain's own directory, renamed from there; a rename that finds nothing ends the drain) | the three places where a drain writes to `state/` (`crates/cli/src/drain/round.rs`, `crates/cli/src/drain.rs`) |
| `DeletesEvent` (a drain that lost its directory after its last replacement still deletes its events, and has to: the state knows them) | `crates/cli/src/drain.rs` |
| `Ends` (the directory goes) | `crates/cli/src/drain.rs` |

Property tests, each with `// model: Announce.<name>`: `NoTwoFoldAtOnce`, `WhoWritesHasSeenWhatIsThere`, `NoEventIsLost`, `NoFileWithoutItsDrain`, `WhoGivesWayTouchesNothing`, `AKilledDrainIsInTheWayForAnHour`, `EveryEventIsTaken`, `ADrainEnds`. If the code needs a step that the model does not have, stop and report.

## Design
Fixed:
1. **A temporary name of the writer's own** (M7-5 item 29). Every file that the host replaces by a rename is written under a name that no other process takes (the process ID and a count are at hand, and both come again, on one machine and on two that share the file system: so the name is made by a call that fails when it is there, and the writer then takes the next count; a killed program's leftover must not cost a hook its event, as `Temporary::open_apart` would today; no clock, no random source in a pure crate). `repair` removes those that a killed writer left outside the store, by age, where it removes other leftovers (item 69). The test with two hooks at once and no locks that the audit of M3-11 ran (`.work/_scratch/audit-m311-2/t26.py`: one event lost in 22 of 60 pairs) becomes a test of the suite; so does the one with two `pause` at once.
2. **The announcement is a directory** `state/drains/<name of its own>/`, made once. What the drain replaces in `state/` it writes there and renames from there. The host gets one call that writes and renames without making the drain's own directory again (today `before_write` and `create_parent` make one, and a drain would bring its own directory back); the directory of the target is made as today (`files::rename` does that), or in a new clone, where `state/sessions/` is missing, every rename would say "not found" as after a take-over and no drain would ever finish. A rename that finds nothing to rename ends the drain; its events stay; one line in the log.
3. **Taking away.** A directory older than one hour is taken away by any drain before it reads anything: what is in it first, then the directory; when either fails, the drain gives way (today `announce` goes on past an old file that it cannot remove). The age: the time that the file system gives the directory against this drain's clock; more than an hour ahead counts as old.
4. **`repair`, before it puts events back, and `purge`** announce themselves in the same way where the lock answers "not supported", and end with status 2, as with a busy lock (§5.1), and the words that another gitregister command is running when they have to give way; the message names `repair --nothing-running`. `repair --nothing-running` takes all announcements away first (the order of `dev` today; keep it).
5. A file that an older version left in `state/drains/` (the announcement of D41) counts as an announcement by its age and is removed like one.

Your choice: the names, as long as none ever comes again (the rule rests on that: with a name that comes again `NoEventIsLost` fails after 17 states; the name of today does not come again, a process ID and a count do) and each is made by a call that fails when it is there; where the directory's name is kept during a drain; the shape of the host's new call.

Not wanted: a clock in the decision whether a drain may write; a lock file with a fixed name; a change where locks work (measure: `state/drains/` does not exist after the whole suite with locks).

## After the model's words round (2026-12-27, DECISIONS D87; `docs/plan/reports/MODEL-announce.md`, round 5)
6. **The removal here of §5.6 without locks** is not built by this packet as point 4 had it. Who announces is whichever command does that removal (`purge`, `sync`, `fetch`), and it says "finished" only when its directory is still there at its end. This half waits for one more round of the model (a purge as a world of its own in `Announce.tla`, and what a purge may do to the objects where nobody holds a lock) and for M4-4a; `repair`'s half does not wait.
7. `status` and `doctor` name a directory in `state/drains/` that cannot be taken away. `status` and `pause` call whoever is in `state/drains/` a drain today (`drain::running`): with point 4 it can be a `repair`, so the words are "a drain or another gitregister command".
8. `repair --nothing-running` takes the announcements of others away before it puts events back; `repair`'s own announcement goes before its drain makes one.
9. What the model has otherwise and the code need not follow: emptying, removing and looking are one step there and always succeed; a drain that gives way also takes old directories away (allowed); the time of a directory is that of the last change in it, so in the product a drain is young again with each file that it replaces, and "a round longer than an hour is done again" holds only for one that replaces nothing for an hour.

## Files
May create or change: `crates/host/src/files.rs`, `crates/host/src/host.rs`, `crates/host/src/real.rs`, the host's fake and its contract tests, `crates/cli/src/drain.rs`, `crates/cli/src/drain/announce.rs`, `crates/cli/src/drain/round.rs`, `crates/cli/src/repair.rs` (the order of point 4 only), `crates/cli/src/repair/drains.rs`, `crates/cli/src/repair/events.rs`, `crates/cli/src/repair/leftovers.rs`, `crates/cli/src/purge.rs` (point 4 only, once M4-4a has landed), `crates/cli/tests/cli/**`, `tests/e2e/tests/**` (new files), `docs/plan/reports/M3-22-drains-without-locks.md`.
Must not change: the specification, the models, the decision of a round in `crates/core`, what a drain does where locks work, any existing test's expectation without naming it and its reason in the report.

## Acceptance
1. Two hooks at once without locks: no event lost in 200 pairs (a test that failed before, with the count of the failures before in the report); two `pause` at once: neither fails.
2. `drains_without_locks_in_any_order_lose_no_event` (`crates/cli/tests/cli/drain/unlocked.rs`): generated runs of two or three drains, one inside the other at any call, with kills and with an hour that passes for a drain at work; the state of each session knows every event that came and no longer waits, and after one reader that comes alone, an hour later, it equals the fold of all that came (a drain killed before it deletes an event leaves a state that knows an event which still waits: that is right). 100,000 cases once by hand, the seeds in the report.
3. `a_drain_that_was_taken_over_replaces_nothing` (the same file): the trace of the model's fault, red on `dev` (the phase ends as `stop` where it must be `end`), green now.
4. The trial of the modeler with the built program (a drain held at its `git update-ref`, the second one's clock 61 minutes ahead), 20 rounds: the phase is `end` at the end in all of them.
5. `repair` beside a drain without locks: `repair` gives way and says so; `a_killed_drain_is_not_in_the_way_when_nothing_is_running` passes (it belongs to M2-9; if that packet has not landed, write it here).
6. With locks: no test changes its expectation, `state/drains/` is never made, and the hooks' time is as before (the existing measure).
7. Linux: the unlocked tests pass on the build machine (`scripts/remote`), where the stand-in for a file system without locks is the suite's own.
8. `scripts/gate fast` passes.

## After round 7 of the models (2026-12-27, DECISIONS D94)
1. No removal announces itself: `purge`, `sync` and `fetch` announce nothing and wait for nobody (points 4 and 6 above no longer have them, and `M4-8` has no announcement either).
2. `repair` does not give way at once: it keeps its directory and waits, 10 seconds at most, until those are gone that it saw at its first look (`Announce.WhoGivesWayTouchesNothing`: beside a drain that is held for longer than the wait, status 2, nothing written, its directory gone; beside one that ends in time it goes on).
3. `repair --nothing-running` waits in the same way first and takes the announcements of others away only afterwards (a hook's drain that began a moment before is at work, and no person sees it).
4. New promise `Announce.WhatWasSetAsideComesBack` (an event in `events/failed/` gets back into the queue when a plain `repair` is typed): `verification/models/README.md` names its test.

## Out of scope
A file system with locks for one machine and none for another; a drain without locks that asks again; network file systems (M7-5 item 94). The rest of M7-5 item 69 (temporary files in places that no drain writes).

## After round 6 of the announce model (2026-12-27, DECISIONS D89)

The removal's half leaves this packet: the announcement of `purge` and of a `sync` or `fetch` that removes, the look at the end, the wait before giving way and the objects are packet `M4-8-removal-without-locks`. This packet keeps the drains and `repair` (point 4 above no longer has `purge`). One thing is added here: `repair --nothing-running` takes the announcements away and makes its own before anything else, as step 1 of §5.1 "The order of `repair`" has it.
