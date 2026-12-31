PACKET: M4-8-removal-without-locks
STATUS: partial
REQS: REQ-PRIV-002, REQ-PRIV-003, REQ-STORE-007, REQ-CAPTURE-009, REQ-SYNC-006, REQ-SYNC-007

## What changed

- `sync/leaving.rs`, `sync/taken.rs`, `sync/scrubbing.rs`, `scrub/fetch.rs` and `purge/here.rs` remove refs, state and events on a file system without locks. They keep the local part of the deletion open. The result is 2 even when the clone knew nothing of that session.
- `sync/left.rs` tells the user that content may still be here and to run `repair --nothing-running` when no other gitregister or Git command is at work in this repository. The command does not try to diagnose why objects remain without exclusion.
- `repair.rs` and `repair/alone.rs` join the M3-22 announcement and M2-9 event work. The user’s word applies to steps 2–5 only. First probe for a surviving gc, then tidy and recover indexes. Remove pack keep files and redo removals before taking the ledger lock file. Under that file check damaged objects, prune if a removal, packing or unreachable objects require it, then ask the store. Check both our announcement directory and the contents of each original note again before closing it. Release the ledger lock file before ordinary event processing. Neither gc can pack refs. An error leaves the note open.
- `repair/damaged.rs` and host `store_io/{leftovers,pack,unreached,unreferenced}.rs` implement that order. Git alone owns `gc.pid`. The diagnostic includes the file and the 12-hour wait for another machine. A killed writer's temporary files or crash report keep a deletion open even with locks. Without locks a nonempty loose file that is no object waits for step 5. Empty files are handled in the M3-23 tidy under the stated exclusion.
- `doctor`, `status` and `table.rs` name the lock files, explain exclusion and document the purge exception to repair's preservation of data. Import already avoids the capture cache without locks. The M3-23 `Store::before_fetch` guard covers both attempts by Git.
- `transcript/{bring,fetch,missing}.rs` implement the checked M7-5 item 123 rule. A refused fetch leaves objects until explicit repair and reports this even when no deletion file exists. The same repair checks for unreached objects even when there is no deletion to finish. A merge cut during the last look is ended before judgement. The publication verifies the ledger, including the case where the ref already had the intended value.

## Evidence

The CLI regressions use the real Git programs and repositories. Only the missing lock operation, deterministic clock and interference points come from the fixture. The named tests below are in `crates/cli/tests/cli/purge/lockless{.rs,/}` or `transcript/`. Additional assertions cover diagnostics, import and an ordered store. See the mapping in `verification/models/README.md`.

| Rule and proposed mutation | Test |
|---|---|
| `Store.RefsNameWhatIsThere`. Let a writer pass the ledger lock file | `a_writer_beside_the_end_of_a_removal_loses_nothing`, `a_writer_can_begin_at_each_change_of_the_last_repair`, `a_git_held_at_the_prune_keeps_other_writers_out` |
| `Store.NoTwoGcAtOnce`, `Store.GcPidIsLeftToGit`. Skip the probe or remove the pid file | `nothing_is_removed_beside_a_gc_that_outlived_its_command` |
| `Store.OnlyLeftoversAreRemoved`. Tidy again after dropping the lock file | `the_word_ends_with_the_lock_file` |
| `Announce.WhoGivesWayTouchesNothing`. Continue past a surviving drain | `the_word_waits_for_a_drain_that_began_before` |
| `Store.FinishedHereIsGone`. Skip the check for temporary files, keep files or unrelated refs | `what_ends_a_removal_left_nothing_of_the_session`, `a_file_left_by_git_during_the_gc_keeps_the_removal_open`, `a_ref_of_somebody_else_keeps_a_removal_open` |
| `Store.WhatIsRefusedIsGone`. Skip the no-note test for unreachable objects | `what_a_fetch_refused_goes_when_nothing_is_running` |
| `Store.APurgeIsFinished`, `Announce.ARemovalIsFinished`. Leave the lock after a kill | `a_kill_anywhere_in_the_last_repair_needs_only_one_more_repair` |
| `Announce.FinishedHereIsGoneHere`. Remove the check for the announcement or close the note before settling | `the_end_of_a_removal_that_lost_its_directory_leaves_here`, `an_event_that_repair_moves_back_does_not_outlive_a_purge`, `a_removal_that_was_ended_left_no_file_of_the_session` |
| `OnDemand.WhatIsPurgedHereHasNoRef`. Skip verification of the ledger | `a_fetch_that_a_purge_overtakes_is_not_forgotten` |
| `OnDemand.NothingPurgedIsKept`. Leave the second merge cut | `a_merge_cut_during_the_second_look_is_ended_before_keeping_without_locks` |
| `OnDemand.WhatStaysIsNamed`. Lose the deferred warning | `a_fetch_without_locks_says_that_unreachable_objects_stay` |

The OnDemand model and its four fault injections ran separately. See `MODEL-OnDemand-unlocked.md`. Those results do not count as Rust mutation runs.

## Not done / known gaps

The integrated gate, two-Git runs, pre-change witness, hand trial and checksum-restored Rust mutations remain to be confirmed. The M2-9 pack-index recovery tests are shared with this packet. A power loss and two competing writers of the same deletion note beyond the second read remain outside these guarantees.

## Needs a decision

None.

## Out-of-scope observations

D94 still relies on the user's promise for operations that cannot be excluded by a lock file. A clone that learns of a session and its purge in one merge can miss a simultaneous first capture on a file system without locks (M7-5 item 111).
