PACKET: M3-22
STATUS: partial
REQS: REQ-CAPTURE-009, REQ-STORE-007, REQ-NFR-004, REQ-PRIV-004

## What changed

- `host/src/files.rs` and Host implementations give each writer a separate temporary when locks are unavailable. Only old private temporaries are candidates for cleanup.
- `cli/src/drain/announce.rs` uses one directory per drain. A competing drain gives way. A resumed drain can publish state only by renaming a file out of its own directory. If another drain retired that directory while the first was asleep, the late write cannot replace the new state.
- The drain writes its state through that directory before removing the corresponding events. With locks it uses the ordinary path. Repair waits for the announcements it saw and takes over only on the terms of D94. No removal announces itself.

## Evidence

The historical trial in [MODEL-announce](MODEL-announce.md) lost an event in 22 of 60 pairs and ended at `stop` instead of `end` in all 20 sleep trials. These are the modeler's measurements.

The added regressions include `two_writers_that_find_no_locks_can_both_finish`, `two_hooks_and_two_pauses_at_once_lose_no_write` (200 pairs of each), `a_drain_that_was_taken_over_replaces_nothing`, `a_repair_waits_for_the_first_drain_before_putting_events_back` and `repair_removes_old_temporaries_of_drains_and_hooks`. The generated `drains_without_locks_in_any_order_lose_no_event` nests two or three drains at Host calls and cuts or ages a drain. Set `GITREGISTER_ANNOUNCE_CASES=100000` for the extended run.

## Not done / known gaps

This checkpoint records test definitions. Integrated execution, a repeat of the built-program sleep trial, the product mutation and gate results are separate. The model assumes one answer about lock support for this register. It does not cover a register shared by file systems that disagree on that answer.

## Needs a decision

None.

## Out-of-scope observations

M2-9 joins repair to this protocol. M4-8 handles the separate rule for a removal without locks.
