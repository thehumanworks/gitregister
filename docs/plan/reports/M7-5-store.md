PACKET: M7-5-store
STATUS: partial
REQS: REQ-STORE-007, REQ-INST-003, REQ-INST-006, REQ-CAPTURE-008, REQ-NFR-004, REQ-NFR-006

## What changed
- crates/host/src/store_io/leftovers.rs and crates/cli/src/doctor/checks.rs count short .keep files in the form written by fetch-pack separately from what the next writer removes. Doctor says how many without printing the file or inferring that a process died.
- crates/cli/src/repair/events.rs distinguishes a queue that could not be processed from events that failed previously and were returned from events/failed.
- crates/host/src/store_io/apply.rs clarifies why a moved ref calls for reading the store again even after one transaction succeeded.
- crates/host/tests/store/leftovers.rs, crates/cli/tests/cli/doctor.rs and crates/cli/tests/cli/repair/beside.rs exercise the cases below.

## Evidence
- gate: pending the integrated run.
- tests added: a_keep_that_mentions_fetch_is_neither_a_fault_nor_ours_to_remove, an_older_git_can_leave_a_young_object_loose_after_every_repair, an_unread_queued_event_is_named_and_the_next_repair_settles_it, a_blocked_capture_delays_the_round_without_losing_the_other_capture.
- mutation check: the diagnostic parser passed a standalone pinned Rust test covering numbers, missing terminators, extra lines, invalid bytes and other owners. The real Git trials below exercised the refusal, the old packing behavior and the live fetch control. Integrated mutation runs pending.
- verification (V packets): no model changes.

### Disposition of the store items

| Item | Decision and check |
|---|---|
| 5 | D31 and ARCHITECTURE §5.1 keep a file of uncertain ownership until the removal protocol of §5.6. A synthetic fetch paused at a prepared ref transaction with Git 2.34.8 had exactly the same fetch-pack line, including its final line feed, when alive and after SIGKILL. Git 2.56.1 had no .keep at that point. Neither the process number nor age proves who owns a file. The new doctor fact keeps the existing 64-byte read ceiling. A longer or unrecognised note stays unreported and untouched. The host test what_no_killed_writer_left_stays also checks files 1,000 hours old, under all three kinds of exclusion. |
| 68 | M2-9 implemented D78 point 7. sync::merges checks the two trees and runs the local receive step with the purge file first. a_repair_ends_a_merge_after_its_own_drain and when_the_tombstone_has_just_arrived_the_ref_is_still_there cover the interruption points. |
| 70 | The repeat-packing exception in ARCHITECTURE §5.1 is necessary on old Git. In a bare store, two runs of the configured gc each left one young unreachable loose blob and one pack on 2.34.8. Each left no loose objects and two packs on 2.56.1. After another reachable loose blob arrived, both packed it and both retained the young blob. Assuming every loose object left after the previous repair was harmless would miss the new one. The new repair test checks both cases. |
| 124 | D96 point 10 accepts deferring nonempty cut files to repair. Testing each object before every write would add a full check to the common path. M3-23 removes empty files before a locked write. a_cut_copy_is_put_right_by_one_repair and a_file_at_which_git_stops_stays_and_is_named distinguish a good second copy from a needed damaged file. |
| 126 | D102 bounds retries with the weight before and after the failed gc. a_gc_that_fails_is_not_tried_after_the_next_answer checks the next three drain weights and the log. a_gc_that_failed_leaves_no_unfinished_pack checks cleanup under the lock. Doctor identifies the missing object. |
| 127 | M2-9 keeps the drain first. If the ledger is unreadable then, repair can still fix the store. It returns 2 and asks for another run. The new test checks that an event already in the queue waits without being set aside, and that the next repair records it. |
| 130 | Keep a damaged indexed pack when it has the only copy. Restoring a whole copy from backup is the safe recovery in D96. repair/in_pack.rs checks the advice and the recovery in a_damaged_pack_is_named_and_nothing_is_given_up. Taking the pack away without knowing that every other needed object survived could destroy more sessions. |
| 134 | The round remains one plan under §5.1. Git on both versions refused both updates when another ref blocked just one, then accepted both after the obstacle was removed. The new test checks three attempts, both events set aside and reported, the other owner's ref left alone under D101, and both captures completed by repair after that owner removes the obstacle. |

## Not done / known gaps
The Rust integration tests and gate await the shared build. The old Git, duplicate object and blocked-round limitations above are intentional. The fetch result identifies a note, never its owner or whether a fetch is alive.

## Needs a decision
None.

## Out-of-scope observations
None.

GATE-BLOCKED: waiting for the shared build and the integrated run.
