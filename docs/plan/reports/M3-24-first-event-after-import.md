PACKET: M3-24-first-event-after-import
STATUS: awaiting integrated tests
REQS: REQ-CAPTURE-009, REQ-LINK-008, REQ-NFR-004

## What changed

- `verification/models/drain/Drain.tla` applies the checked patch from `MODEL-drain.md`, including the thirteen scenarios and the `NoLinkIsLate` promise. All six configurations enable `first-is-news`. `Drain.news.cfg` checks the promise, including a reader beside a drain. `verification/models/README.md` names the corresponding tests.
- `crates/cli/src/drain/queue.rs` gets session events and markers from the same bounded batch. In `news.rs` an event beside a commit is news when the clone has captured that session but has no session state file. An ordinary start does not make a waiting commit read a transcript.
- `crates/core/src/drain/round/mod.rs` and `candidates.rs` remember which sessions a marker search found for the first time. `news.rs` tells the waiting commits of their snapshots once, reusing the existing record of snapshots already announced. An imported file can have a current snapshot without a facts cache, so the rule also handles a read of the same snapshot.
- `crates/core/tests/drain/world.rs` gives the round news of a first event as the shell does. `news.rs` checks a start, a stop, a marker with and without a facts cache, and a start without a capture. `crates/cli/tests/cli/drain/scenarios.rs` exercises import with real Git.

## Evidence

- The design check is recorded in the section “For packet M3-24” of `docs/plan/reports/MODEL-drain.md`. This implementation used that exact TLA+ patch.
- Mutation in an isolated copy, `TLA_WORKERS=1 scripts/qa/tla.sh one .work/_scratch/M3-24/Drain.tla Before.cfg`. With `first-is-news` removed in the FirstStart and FirstNamed scenarios, TLC failed `NoLinkIsLate` on FirstStart in 18 states, after 126 distinct states and 72 seconds.
- The first positive replay hit its 30-minute limit during exploration. Repeating all thirteen first-event scenarios with the final temporal check, `tlc -workers 1 -lncheck final -metadir "$work/meta" -config First.cfg Drain.tla`, finished in 24 min 34 s with no errors. TLC generated 44,675 states, found 18,255 distinct states, reached depth 52 and completed all three temporal branches.
- Added `the_first_event_of_an_imported_session_is_news_once` and `first_event_after_an_import`. Both check the cost of the next drain.
- Pinned rustfmt ran on the changed Rust modules. `git diff --check` passed.

## Needs a decision

None. The lead approved the two small changes outside the original file list to reuse the queue parse and to mark a successful search explicitly.

## Not done / known gaps

The expanded gate and the Rust regressions, including a failing run on the old Rust code, await the integrated tools. The kill window after a marker's state write and before updating `tried` is the known limit from the model report.

## Out-of-scope observations

None.
