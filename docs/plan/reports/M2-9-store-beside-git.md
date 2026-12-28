PACKET: M2-9-store-beside-git
STATUS: partial
REQS: REQ-STORE-007, REQ-LEDGER-001, REQ-INST-006, REQ-CAPTURE-008, REQ-NFR-004, REQ-VER-007

Everything in the packet that can be built on `main` e5e3eff4 is built and tested. One point is missing, "After round 2" point 4: `repair` ends a merge that was cut short, and `doctor` names the remote. It needs the routine of `M4-7`, which is not on this base. First pass; a fresh one follows.

## What changed

**Host** (the store code has moved from `crates/host/src/store/` to `store_io/`)
- `store_io/keys.rs` (new): reads the store's `config` as Git does, and gives it the six keys that it lacks in one replacement of the file. No `git config` runs, other lines stay, and when none is missing nothing is written.
- `store.rs`: a new store has the keys from the start.
- `store_io/pack.rs`: our `gc` passes `gc.packRefs=true`, and `--prune=never` without locks (two weeks with them). `Store::index_packs` gives packs their indexes for a drain that is about to pack.
- `store_io/leftovers.rs`: `config.lock` is a leftover of its own kind. Only the person's word (`--nothing-running`) removes it.

**Commands**
- `drain.rs`: before its `gc --auto`, a drain writes the missing keys and gives packs their indexes. When either fails it packs nothing and logs one line, `drain-pack`.
- `repair.rs`, `repair/*.rs`: events and the drain come first. Then one hold of the lock covers leftovers, keys, captures, packing, the last look and the answer. If the lock cannot be had again after the drain, the steps say "not looked at", and the status is 2.
- `init.rs`: an older store gets the keys. `--dry-run` says so and writes nothing.
- `doctor/checks.rs`: counts and names `config.lock`.
- `verification/models/README.md`: the rows of `store` name the tests that exist now.

**Files outside the packet's list:** `crates/cli/src/init.rs`, `crates/cli/src/doctor/checks.rs`, `crates/host/src/store.rs`, `crates/host/src/store_io/**`, `verification/models/README.md`. The packet asks for each of these effects; its list is older than the move.

**Purge:** no change was needed. `M4-4a` already has Design 5 and "After round 3" point 4, with tests (`crates/cli/tests/cli/purge/gc.rs`).

**Decision to check: a hold before the drain.** When events wait or were set aside, `repair` first takes the lock once to clear leftovers, then gives it back and drains. D85 and D76 point 5 need this: a killed drain's announcement or a stale lock file would stop that drain. For the store it equals a `repair` that was killed after clearing, followed by another, so I took it for no new step of the model. Without locks the person's word counts only for that first hold, because others can begin during the drain.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`). I edited `verification/models/README.md` while it ran and after it; no code or test has changed since. `req-trace.sh` passes on the final tree.
- end-to-end: `cargo build --workspace && cargo test -p e2e --no-fail-fast`: 510 passed, 0 failed.
- last run of `repair::`, `drain::leftovers`, `init::`, `doctor::` and `purge::gc` after the breaks were taken back: 152 passed, 0 failed.

**Tests added** (both Gits unless noted)

| File | Tests |
|---|---|
| `crates/host/tests/store/beside_gc.rs` | `a_gc_of_a_person_beside_writers_loses_nothing` (our steps at every place of the `gc`), and the four older traces: `a_pack_whose_index_comes_later_stays`, `a_repair_packs_nothing_beside_a_gc`, `what_an_import_finds_again_stays_beside_a_gc`, `the_ledger_does_not_go_back_beside_a_gc` |
| `crates/host/tests/store/keys.rs` | 4 tests of the keys and of how `config` is read |
| `crates/host/tests/store/check.rs`, `index.rs` | `only_with_locks_what_is_old_is_dropped`, `whoever_is_about_to_pack_gives_the_packs_their_indexes` |
| `crates/cli/tests/cli/repair/beside_gc.rs` | `a_pack_on_the_list_of_a_gc_gets_no_index` (the D80 traces: `repair` and a hook's drain, then an `import` or a `sync`), `a_drain_beside_a_gc_loses_no_event` |
| `crates/cli/tests/cli/repair/beside_git.rs` | `a_persons_git_keeps_the_last_whole_copy`, `a_store_that_lacks_one_key_gets_it`, `a_persons_maintenance_packs_no_refs`. With the default Git only: `settings_that_cannot_be_written_are_named`, `the_file_of_a_git_config_goes_on_the_word_of_a_person`, `a_writer_that_dies_while_repair_waits_is_not_passed_over`, `what_nobody_looked_at_is_not_called_in_order`, `a_killed_drain_is_not_in_the_way_when_nothing_is_running`, `one_undisturbed_run_on_the_word_leaves_nothing`, `events_that_wait_and_cannot_be_handled_are_named` |
| `crates/cli/tests/cli/drain/leftovers.rs`, `init.rs` | `a_drain_packs_after_a_killed_gc`; with the default Git only: `a_drain_gives_the_store_the_settings_that_it_lacks`, `a_store_of_an_older_version_gets_the_settings` |
| `tests/e2e/tests/repair.rs` | `a_store_gets_its_settings_when_it_is_made_and_from_init_and_repair`, `a_gc_of_a_person_costs_nothing_beside_the_commands` |

**How the person's `gc` is stopped** (`crates/host/tests/support/person.rs`): the real `git gc` finds its child programs through `GIT_EXEC_PATH`, where a script counts places and waits. For places inside `git repack` and `git pack-refs` that script stands in for the program. It uses the real Git for the packs, but gives the names and deletes the old packs itself.

**Red before the change, as far as I tried it.** The tests were written after most of the code, so this comes from taking a rule away again, not from running them on the old commit:
- without `gc.pruneExpire` the store loses the import, and without `gc.packRefs` the ledger goes back (both are part of the tests);
- without the look for `gc.pid` the ledger's ref leads nowhere (break 3);
- the other two older traces (`a_pack_whose_index_comes_later_stays`, `a_repair_packs_nothing_beside_a_gc`) rest on rules that `M4-4a` built. The first went red in the run of breaks 1 and 2; the second I never saw red.

**Mutation check** (each taken back; the files compared equal to saved copies)

| Break | Caught by |
|---|---|
| 1. `keys.rs`: `gc.pruneExpire` is `2.weeks.ago` | the 4 tests in `keys.rs`, `what_an_import_finds_again_stays_beside_a_gc` and others |
| 2. `leftovers.rs`: any writer removes `config.lock` (same run as 1) | `each_kind_is_found_and_removed` |
| 3. `index.rs`: no look for `gc.pid` when the lock is held | `a_gc_of_a_person_beside_writers_loses_nothing` (the loss itself, both Gits), `a_pack_on_the_list_of_a_gc_gets_no_index` (alone in its run) |
| 4. `drain.rs`: the drain writes no keys | `a_drain_gives_the_store_the_settings_that_it_lacks` |
| 5. `repair.rs`: the last hold clears nothing (same run as 4) | `a_writer_that_dies_while_repair_waits_is_not_passed_over` |

**By hand (acceptance 5)**, built binary, repository under `mktemp -d`, both Gits. `verify --full` and `git fsck --strict` ran after every round and never failed.

| Trial | Rounds | Result |
|---|---|---|
| One `git gc` beside an `import`, a hook's drain, a `repair` | 40 each, per Git | No command failed. `repair` never met a live `gc.pid`, so this overlap is weak |
| The same with `git gc` typed again and again while our command runs | 40 each, per Git | `repair` named `gc.pid` in 36 rounds (2.56.1) and 34 (2.34.8). In 3 of the 80 it ended with status 2 for another reason |
| That one again, `repair` only, with its whole output | 40 per Git | 33 and 30 rounds named `gc.pid`; one of the 80 ended with status 2 for another reason (known gap 3) |

In the harder trial the person's own `gc` sometimes fails: 44 of 770 with 2.56.1 and 119 of 1187 with 2.34.8. Reasons are that two run at once, or that our writers take its `.tmp-*` files for leftovers (§5.1). It costs that `gc`, not the store.

**Existing tests changed, and why**
- `index.rs`, `a_damaged_pack_goes_only_when_every_ref_can_be_walked`: packs the refs in its setup, because a person's `gc` no longer does.
- `commands.rs`: the expected `gc` lines have `gc.packRefs=true` and both prunings.
- host `leftovers.rs`: `config.lock` moved from "not ours" to the leftovers (D76 point 3).
- `watched.rs`, `disturbed.rs`: the test hosts allow the replacement of `config`.
- `doctor.rs`: `config.lock` is in `LEFTOVERS`, and the counts follow. `repair.rs`: `in_disorder` also takes the keys out, and `leave_everything` leaves `config.lock` out.
- `after_a_killed_gc_the_store_is_packed_again` and `a_gc_that_was_killed_is_made_good` needed no change here: on this base they already expect D76 and D80. The moments with status 2 are a kill that leaves `gc.pid.lock`, and one that leaves a pack without its index beside a `gc.pid`.

## Not done / known gaps

1. **"After round 2" point 4, and `Store.TheLedgerCatchesUp` for `repair`.** They need `M4-7`. The place is ready: in the last hold of `repair`, before the captures. The trial of "After round 3" point 6 therefore has no merge that was cut short.
2. **For other packets:** the 10-second wait of `repair` (`M3-22`); the look for a live `gc` without locks and the two `gc` with `gc.packRefs=false` (`M4-8`); when a drain is due, and its removal of files that are no object (`M3-23`). `Store.AnEventKeyIsNotLeftAlone` waits for M7-5 item 67.
3. **A wrong reason in a race.** When our `gc` fails beside a person's and that one's `gc.pid` is gone when `repair` looks, `repair` says to see to memory and disk. "Run this again" is in the text and is right. Seen once in 80 rounds of the harder trial with the output kept; two of the three rounds before it were not kept whole.
4. **Without locks and with Git 2.34.8**, `--prune=never` leaves unreachable objects as single files, so each `repair` packs again. Not measured.
5. **`repair` does not name events that wait after a failed try;** `status` counts them. It names only a drain that stopped.
6. macOS was not tried. `nix build` and `scripts/gate full` were not run: the new files are untracked, so Nix does not see them until the architect stages them:
   `crates/host/src/store_io/keys.rs`, `crates/host/tests/store/keys.rs`, `crates/host/tests/store/beside_gc.rs`, `crates/host/tests/support/person.rs`, `crates/cli/tests/cli/repair/beside_gc.rs`, `crates/cli/tests/cli/repair/beside_git.rs`, `tests/e2e/tests/repair.rs`, and this report.

## Needs a decision

1. **Land this without the merge part?** I recommend yes, with that point moved to `M4-7` or to a small packet after it. The rest protects the store without it.
2. **Is the first hold of `repair` a step of the model?** I read it as a killed `repair` followed by another. If the modeler sees it otherwise, `Store.tla` needs it before this lands.

## Out-of-scope observations

- `repair` could keep what Git said when its `gc` failed ("gc is already running") in place of looking for the file afterwards. That would close known gap 3.
