PACKET: M2-9-store-beside-git
STATUS: partial
REQS: REQ-STORE-007, REQ-INST-006, REQ-NFR-004, REQ-VER-007

## What changed

- In `crates/host/src/store.rs` and `store_io/config.rs` the six settings of D102 go into the new store before its publication. `init`, `repair` and a drain about to pack upgrade an old config in a single replacement. They keep the bytes of other lines. An ordered config needs no write.
- `crates/host/src/store_io/{leftovers,pack}.rs` reserves `config.lock` for the person's word, gives unindexed packs their index before a drain packs, and sends the intended pruning and ref options to Git. The D80 look for `gc.pid` and `gc.pid.lock` just before the rename already lived in `store_io/index.rs`. The existing repair and purge paths already leave `gc.pid` to Git.
- In `crates/cli/src/{drain.rs,init.rs,doctor,repair.rs,repair}`, a repair puts events back and drains first. Its last hold includes leftover cleanup, finishing the register, packing and the last listings. The wait and announcement handoff use the M3-22 API. The preparatory work without locks on the person's word belongs to M4-8, in `repair::alone`.
- `crates/cli/src/sync/merges.rs` compares paths of the two trees after a drain. Repair runs the existing step 4 of the receiving half on the stored remote copy, including the purge file before the tombstone. Neither the network nor a change of trust is needed. Doctor names the remote.
- `crates/cli/tests/cli/repair/beside.rs` and `sync/meanwhile/cut.rs` exercise the changes. `repair.rs` now expects the D85/D94 ten-second wait and refusal beside a young announcement without locks, and treats a directory as an announcement too. `crates/host/tests/store/commands.rs` records the command-line override. `verification/models/README.md` maps the promises.

## Evidence

- gate: pending integrated run.
- tests added: `a_gc_of_a_person_beside_writers_loses_nothing` (four D72 stopping points), `repair_leaves_the_pack_that_an_older_git_is_about_to_delete` and `a_drain_leaves_the_pack_that_an_older_git_is_about_to_delete` (D80 with import and sync), `a_drain_packs_after_a_killed_gc`, `a_store_that_lacks_one_key_gets_it`, `a_persons_git_keeps_the_last_whole_copy`, `a_persons_maintenance_packs_no_refs`, `a_config_lock_waits_for_nothing_running`, `a_killed_drain_is_not_in_the_way_when_nothing_is_running`, `a_writer_that_dies_while_repair_waits_is_not_passed_over`, `one_undisturbed_repair_drains_the_queue_and_completes_a_capture`, `a_repair_ends_a_merge_after_its_own_drain`.
- existing coverage: `after_a_killed_gc_the_store_is_packed_again` and `a_gc_that_was_killed_is_made_good` already implement D80/D89. `no_step_of_init_leaves_an_event_alone_beside_an_uninstall` covers the event key in both lock modes.
- mutation check: a separate synthetic SHA-256 store with Git 2.56.1 kept a readable copy for all seven D102 commands. Taking away the corresponding key made the copy unreadable for a kept pack, the person's threshold, automatic gc, maintenance with and without auto and a typed fetch. For plain gc, the prune key protects an older object not yet reached by a ref. The test gives it that object too.
- verification (V packets): existing model, unchanged.

## Not done / known gaps

Filtered and integrated Rust tests, the full dual-Git race trial and gate results are pending. The preparatory removal without locks needs the M4-8 join.

## Needs a decision

None.

## Out-of-scope observations

None.

GATE-BLOCKED: waiting for the shared toolchain build and the integrated run.
