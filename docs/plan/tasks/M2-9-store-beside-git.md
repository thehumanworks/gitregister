# M2-9-store-beside-git: the store beside a Git that gitregister did not start
Milestone: M2 (hardening of the store)    Agent: implementer    Depends on: M4-4a-purge (it changes the same files and builds rule 1 for `repair` and `purge`)

## Goal
A `git gc` that a person types in `.git/register/store.git` can no longer cost the store or a reported record, and `repair` says "in order" only of what it looked at last. Rules 2, 3, 4 and 6 of DECISIONS D72, and the drain's part of rule 1.

## Requirements
REQ-STORE-007 (a crash or a second writer never loses what was reported), REQ-INST-006 (`repair` completes interrupted work), REQ-NFR-004 (no hook waits), REQ-VER-007.

## Model
`verification/models/store/Store.tla` (report `docs/plan/reports/MODEL-store.md`). The rules are its changes 2, 3, 4 and 6; each is needed (with one taken back a promise fails). Property tests carry, with `// model: Store.<name>`: `RefsNameWhatIsThere`, `ReportedIsThere`, `TheLedgerOnlyMovesForwards`, `OnlyLeftoversAreRemoved`, `RepairSaysInOrderOnlyWhenItIs`, `RepairOfAnOrderedStoreWritesNothing`, `NoLeftoverStays`; the rows of `verification/models/README.md` for `store` name the tests that exist and those to write. The four traces of the report beside a person's gc are tests by name, with a stand-in for that gc that stops where the trace needs it (the scripts of the modeler's trials are in `.work/_architect/model-store-scratch/`: `person.py`, `pack.py`, `back.py`, `order.py`, `waits.py`). If the code needs a step the model does not have, stop and report.

## Design
ARCHITECTURE §5.1 "Leftovers", "Packing", "The order of `repair`"; §5.6 for what a purge says. Fixed:
1. No writer removes `gc.pid`. `repair` runs its `gc` also when a `gc.pid` is all that is there; when Git refuses, `repair` says so with the words it has for a store without locks; nobody removes the file, `repair --nothing-running` neither (D89 point 3; the section "After round 7" below). `gc.pid.lock` goes when older than one hour (with locks), and only with `--nothing-running` without them.
2. The store's own `config` gets the six keys of §5.1, "Packing": when the store is made, and by `init` and `repair` in a store that lacks them. gitregister's own `gc` passes `gc.packRefs=true` and its pruning on the command line: two weeks with locks, none without (but for `--nothing-running`). D27 stays: no command of ours reads these keys.
3. The drain packs nothing while a pack without its index is there, of any age (M7-5 item 63).
4. `repair`: events back and the drain first; then one hold of the lock for leftovers, completion, packing, the look and the answer.
5. A purge whose `gc` Git refuses because of a `gc.pid` stays open and names it.
The implementer's choice: where the keys are written, and how the stand-in for a person's gc is stopped.

## After round 2 of the model (2026-12-27, DECISIONS D76)
1. `gc.pid.lock` is left to Git like `gc.pid`: only `repair --nothing-running` removes it; `repair` and `doctor` name it. (Design 1 said one hour.)
2. A drain that is about to pack first writes the six keys into a store that lacks one of them and gives a pack without its index its index; nobody packs, `repair` neither, while a pack is there that could get no index. (Design 3 said that the drain packs nothing beside any such pack.)
3. The keys are written by reading `config`, changing it and replacing it whole by a rename, not by `git config`; a `config.lock` that stays is named by `doctor` and removed by `repair --nothing-running`.
4. `doctor` names a remote whose merge was cut short (the store's copy of its ledger has a record that the ledger lacks: a comparison of the two trees, because `repair`'s own drain can have moved the ledger; corrected after round 3 of the model), and `repair` ends that merge from the store alone, through step 4 of §5.5 as if the copy had just been fetched: the file of §5.6 first for a tombstone and for records that come back, then the ledger, then the removal; `trusted` does not move, and the remote stays in the file (changed on 2026-12-27, DECISIONS D78 point 7, which decides M7-5 item 68; the routine is the one that `M4-7` gives `fetch` and `sync`, so this point is built after it or with it). `repair`'s last look is a listing of the leftovers and of such remotes, not a second check of the store.
5. With `--nothing-running`, `repair`'s drain already removes Git's stale lock files (`*.lock` under `refs/register/`, `packed-refs.lock`, `packed-refs.new`), so that one run is enough without locks. Never `register/lock`: it stays in place (D26), or two programs can each have "the lock" (corrected after round 3 of the model; an earlier wording said "a stale `lock` file").
6. More promises for the property tests: `Store.APackWithoutItsIndexStays`, `Store.TheStateSaysNoMoreThanTheStore`, `Store.QueuedIsNeverLost`.
The four traces beside a person's `git gc` (report, with the place where the stand-in for that gc stops) are the tests of acceptance; the fourth needs Git 2.34.8 or a stand-in.

## After round 3 of the model (2026-12-27, DECISIONS D80)
1. A pack gets its index only while the store has no `gc.pid.lock` and no `gc.pid` younger than 12 hours, looked at just before the index gets its name; `repair --nothing-running` does not ask. Until then the pack stays, nobody packs, and `repair` and `doctor` name it. If `M4-4a` has landed the look in `give_index` (`crates/host/src/store_io/index.rs`), this packet adds the drain's use of it and the tests; if not, the look is built here.
2. Tests by name for the two traces of the round 3 report: `repair` gives the index beside a person's `git gc` of Git 2.34.8 that has listed the packs (20 states), and a hook's drain does (34 states); and the same with a `sync` in place of the `import`. The stand-in for that gc stops after it has written its packs and before it deletes the old ones (the modeler's scripts: `.work/_scratch/model-store/round3/revived.py`, `deletes.py`, `delay.py`). Red without the look in 20 of 20 rounds with the older Git.
3. `a_gc_that_was_killed_is_made_good` (`crates/cli/tests/cli/repair.rs`) kills a real `gc` at seven moments and expects that one `repair` is enough. Where a kill leaves a pack without its index beside a young `gc.pid`, `repair` now ends with status 2 and names the pack, and `repair --nothing-running` finishes: the expectation changes for those moments and for no other (D80 is the reason; say in the report which moments).
4. A purge whose `gc` Git refuses because of a `gc.pid.lock` stays open as for a `gc.pid`, and names `git register repair --nothing-running` (Design 5 named `gc.pid` only).
5. More promises for the property tests: `Store.ADrainCanPack`, `Store.TheLedgerCatchesUp`, `Store.AnEventKeyIsNotLeftAlone` (the last with M7-5 item 67).
6. A trial of the modeler, for a test: one run of `repair --nothing-running` during which nothing is killed leaves no leftover, no event that waits or is set aside, no half of a capture and no merge that was cut short, with locks and without.

## After the model of D41 (2026-12-27, DECISIONS D85; model `verification/models/drain/Announce.tla`)
1. With `--nothing-running`, and where the file system has no locks, the announcements of other drains (`state/drains/`) are taken away before `repair` puts events back and drains, not with the other leftovers after it: else the drain of `repair` gives way to a killed drain's announcement and one run leaves the events waiting (9 states). `dev` has this order today (`crates/cli/src/repair.rs`, the removal before the drain); Design 4 must keep it. Test `a_killed_drain_is_not_in_the_way_when_nothing_is_running` (`crates/cli/tests/cli/repair.rs`).
2. The test of point 6 of the round before has, in its case without locks, the announcement of a drain that was killed less than an hour ago.

## Files
May create or change: `crates/host/src/store/**`, `crates/host/tests/**`, `crates/cli/src/repair.rs`, `crates/cli/src/drain.rs`, `crates/cli/src/purge/**` (point 5 only), `crates/cli/tests/cli/**`, `tests/e2e/tests/repair.rs`, `docs/plan/reports/M2-9-store-beside-git.md`.
Must not change: the plan of refs in `crates/core/src/plan/` (rule 5 of D72 is `M2-10`), the transport.

## Acceptance
1. The four traces beside a person's gc as tests that are red before the change, with both Gits where the trace needs the older one.
2. The test `after_a_killed_gc_the_store_is_packed_again` (`crates/cli/tests/cli/repair.rs`) now expects that Git takes `gc.pid` over or refuses, and that nothing of ours removes it; the `gc.pid.lock` that it plants is left and named by plain `repair`, with locks as well.
3. A store made before this packet gets the six keys from `init`, from `repair` and from a drain that is about to pack (also when its `gc --auto` then has nothing to do); a test reads them with `git config --file`.
4. `repair` after a writer that was killed while `repair` drained names what that writer left, or removes it; it never says "in order" over it.
5. By hand, in a repository under `mktemp -d`, with both Gits: a real `git gc` in the store beside an `import`, a drain and a `repair`, 40 rounds each; the store verifies after each.
6. `scripts/gate fast` passes.

## After round 7 of the model `store` (2026-12-27, DECISIONS D94)
1. Design 1 said that `repair --nothing-running` removes `gc.pid`: D89 point 3 took that back, and nobody removes it. Without locks that command makes sure that no `git gc` is at work whenever there is a `gc.pid` (packet `M4-8` builds it).
2. "`repair --nothing-running` does not ask" before it gives a pack its index stays right with locks; without locks it holds only after that look (`M4-8`).
3. `a_killed_drain_is_not_in_the_way_when_nothing_is_running`: one run is still enough, and it now takes the 10 seconds of the wait, so the test needs the clock of `drain/announce.rs`.
4. gitregister's own `gc` has `gc.packRefs=false` for the two that `repair --nothing-running` runs without locks.

## After round 7c of the model (2026-12-28): six keys (DECISIONS D96 point 10, D102)
The store's own `config` gets four keys beside the two of D72: `repack.packKeptObjects=true`, `gc.bigPackThreshold=0`, `gc.auto=0` and `maintenance.strategy=gc`. They are written where the two are written, all in one replacement of the file. A store that lacks any of the six gets all of them, from `init`, from `repair` and from a drain that is about to pack. Where none is missing nothing is written. Other lines of the file stay as they are.
New tests, both Gits, in `crates/cli/tests/cli/repair.rs`:

| Test | What it holds |
|---|---|
| `a_persons_git_keeps_the_last_whole_copy` | `WhatIsNeededIsNeverDeleted` beside a damaged copy in a pack and a whole loose one: `git gc`, that beside a `.keep`, that with `gc.bigPackThreshold` in the person's own configuration, `git gc --auto`, `git maintenance run` with and without `--auto`, a typed `git fetch`. Without the key that it is for each case has to fail. |
| `a_store_that_lacks_one_key_gets_it` | each key taken out in turn; the other lines of the file stay |
| `a_persons_maintenance_packs_no_refs` | rule 4 of D72 with `git maintenance run` of the newer Git |

`git maintenance register`, typed in the store, leaves our six keys as they are and adds `maintenance.auto=false` (tried with both Gits, second pass), so a machine with scheduled maintenance keeps the whole copy too.

## Out of scope
Rule 5 (`M2-10`). `scrub` (its packet gives a pack its index as `purge` does). The documentation of what not to type in the store (M7-3).
