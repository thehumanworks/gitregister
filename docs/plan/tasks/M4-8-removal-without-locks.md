# M4-8-removal-without-locks: a purge on a file system without locks is finished by `repair --nothing-running`

Milestone: M4    Agent: implementer    Depends on: M4-4a-purge, M3-22-drains-without-locks (the drains' half), a round of the model `store` (below)

## Goal

Where nobody can hold a lock, a removal deletes no object and never says that it is finished here; `repair --nothing-running` alone ends it, in six steps, under the ledger's lock file; `import` writes no `state/captured/`; nobody removes `gc.pid`; `sync`, `fetch` and `transcript --fetch` look for a lock file of Git before they fetch (DECISIONS D94). After this packet a purge on such a file system cannot damage the register, and one command finishes it.

## Requirements

- REQ-PRIV-002: a purged session is removed here and everywhere it was published, and the command never says "removed" of what may still be there.
- REQ-STORE-007, REQ-CAPTURE-009: the store is whole after any kill, and nothing that was captured is lost, also without locks.

## Design

Fixed: DECISIONS D94 (it changes D89 points 1, 2 and 6), D89, D87, D85, D35; ARCHITECTURE §5.1 ("Leftovers" from "On a file system without locks", "The order of `repair`"), §5.6 ("In order", "What the store is asked"); FORMATS §6 `purging`, `captured`.

1. The removal here (`purge`, `scrub`, `sync`, `fetch`) without locks deletes refs, state files and events, runs no `git gc`, leaves `here` in the file, ends with status 2 and names `repair --nothing-running` and no cause. It announces nothing. The test of M4-4a `without_locks_a_purge_of_what_is_not_here_is_finished` (`crates/cli/tests/cli/purge/lockless.rs`) expects status 0 and no file: it changes.
2. `repair --nothing-running` without locks: the six steps of §5.1 ("The order of `repair`"). The wait is that of `repair` in `M3-22`; the look at its own directory and a second read of `purging/<session id>` right before `here` is taken out are here. Its two `git gc` have `gc.packRefs=false`.
2a. Without locks `sync` and `fetch` look for a lock file of Git under `refs/register/` before every `git fetch` into the store, and end with status 2 when there is one.
2b. With locks too: what a killed Git left under a temporary name, and a crash report, keep `here` in the file when they are there after the removal (§5.6, "What the store is asked").
3. `gc.pid` is never removed, with locks neither: when Git refuses its gc, `repair` ends with status 2 and says that a gc is at work or was on another machine in the last 12 hours.
4. `import` without locks writes no `state/captured/<id>`.
5. `doctor` and `status` name a `*.lock` under `refs/register/` that stays (§5.1, D35; today `doctor` calls the ledger readable with `ledger.lock` there), and `doctor` no longer says "two commands at once are safe" where there are no locks. `repair --help`: "It never deletes a record or a transcript, but for a purge that was begun".

The implementer's choice: where the removal's steps live, the names of the messages (report them).

## Model

The files: `verification/models/drain/Announce.tla` (`Announce.purge.cfg`, `Announce.ends.cfg`, `Announce.purge.full.cfg`). Steps: `Buries`, `RemovesState`, `RemovesEvents` for every command that does the removal here; `Announces`, `LooksAround`, `Waits`, `TakesTheRestAway`, `LooksAtItsOwn` and `SaysFinished` for `repair --nothing-running` alone. The objects: `verification/models/store/Store.tla` (`Store.purge.cfg`, `Store.ends.cfg`, `Store.purge.full.cfg`). Steps, in the order of the code: `Probes`, `Look`, `Remove`, `Read` and `Forgets` once for each file with `here`, `MakesItsLock`, `StartGc` to `GcEnds`, `AsksStore`, `TakesItsLockAway`; and the look for a lock file of Git in `StartImport` (that of `transcript --fetch` too, world `NoLocksFetch`) and `StartFetch`. Each promise below has a property test marked `// model: <Module>.<Promise>`, which `verification/models/README.md` names. If the code needs a step that is in neither model, stop and report.

What each test carries. Three stand-ins do for all of them: the file system without locks of M3-22; a `git` on the `PATH` that stops at a chosen call until the test lets it go; the clock of `drain/announce.rs`. "Everywhere" is each call of Git and each file that the command replaces or removes.

| Promise | The case that needs it | The test |
|---|---|---|
| `Store.RefsNameWhatIsThere` | a writer comes while `repair --nothing-running` is at work | `a_writer_beside_the_end_of_a_removal_loses_nothing`: an `import`, a `link`, a `sync` that has something to fetch and a hook's drain, each begun everywhere in that command, in a store that has the writer's content with no ref to it (an earlier run that was cut short). Each ends with its record there and `git fsck --connectivity-only` clean, or with status 2 and no new object, and then works when it is run again |
| the same, `Store.NoTwoGcAtOnce` | a `git gc` outlived its command: that of a drain, of a plain `repair`, of a killed `repair --nothing-running` | `nothing_is_removed_beside_a_gc_that_outlived_its_command`: the command is killed while its gc is held. `repair --nothing-running` ends with status 2, and every file of the store is as before, a pack without its index and `gc.pid` too. The gc goes on and ends. The next run ends with 0 |
| `Store.OnlyLeftoversAreRemoved` | others work once the lock file is there | `the_word_ends_with_the_lock_file`: an `import` that begins after `repair` has taken its lock file away and is held between its objects and its ref keeps its temporary ref and its unfinished files |
| the same | a hook's drain began before the command | `the_word_waits_for_a_drain_that_began_before`: the drain is held between its objects and its ref when `repair --nothing-running` begins, and goes on within the 10 seconds. Its record is there, and nothing of it was removed |
| `Store.FinishedHereIsGone` | what a killed writer or a killed gc left has the content | `what_ends_a_removal_left_nothing_of_the_session`: a temporary ref, an unfinished pack, a crash report, a pack without its index and single objects, each with a known word of the transcript. When `here` is gone, no file of the store has that word, packs read with Git. With locks too (M4-4a): an unfinished pack that is put there after the purge has looked for leftovers keeps `here` |
| the same, if `transcript --fetch` fetches there (D93, point 4) | it asked the ledger before the purge began | `a_fetch_that_a_purge_overtakes_is_not_forgotten`: `--fetch` held after its question, the whole purge, then the fetch, which goes on or is killed. `here` is still in the file, and after `repair --nothing-running` no file of the store has the word |
| `Store.APurgeIsFinished`, `Announce.ARemovalIsFinished` | everything that a kill leaves | the end of each run of the generated test below, and a kill everywhere in `repair --nothing-running`: one more run of it, with nobody else at work, ends with 0, and no file has `here`. One case by hand: a killed Git left the lock file of the session's ref |
| `Store.WhatIsNeededIsNeverDeleted` | D90 | `a_pack_that_a_ref_needs_stays` : the only pack without its index, and a limit on the size of a file in place of a full disk. The pack stays and is named, status 2; without the limit the next run gives it its index |
| `Announce.FinishedHereIsGoneHere` | a drain, a plain `repair` and a late event beside the removal | `a_removal_that_was_ended_left_no_file_of_the_session`: generated runs of `purge`, `sync`, `fetch`, a hook's drain and `repair`, one inside the other everywhere, with kills and with hours that pass, and `repair --nothing-running` at last. No state file and no event of the session is there but what came with an event after the tombstone |
| the same, by hand | the trace of decision 1 | `an_event_that_repair_moves_back_does_not_outlive_a_purge`: a plain `repair` held before its rename, a clock an hour on, the whole `purge`, then the rename. `here` is still in the file |
| the same, by hand | the look at its own directory | `the_end_of_a_removal_that_lost_its_directory_leaves_here` |
| `Announce.WhoGivesWayTouchesNothing` | the wait ends | `repair` beside a drain that is held for longer than the wait: status 2, nothing written, its directory gone. Beside one that ends in time: it goes on |
| (`import` without locks) | D89 point 5 | acceptance 4 as it is |

## Files

May create or change: `crates/cli/src/purge/**`, `crates/cli/src/sync/leaving.rs`, `crates/cli/src/sync/**` and `crates/cli/src/fetch*` (the look of 2a only), `crates/cli/src/transcript/bring.rs` (the refusal), `crates/cli/src/repair*`, `crates/cli/src/import*` (the one write), `crates/cli/src/doctor*`, `crates/cli/src/status*` (the lock file that stays), `crates/host/src/store_io/**` (the lock file, the gc), `crates/core/src/**` only for a pure decision that the above needs, the tests beside each, `crates/cli/src/table.rs` (the help line of `repair`), `verification/models/README.md` (names of tests).
Must not change: the drains (M3-22 has them), formats, `docs/**` other than your report, `verification/models/**` other than the README.

## Acceptance

1. A stand-in for a file system without locks (as the tests of M3-22 have it): `purge` deletes refs, state files and events, runs no `git gc`, ends with status 2, names `repair --nothing-running`; `status` counts the deletion; `repair --nothing-running` then ends it with status 0, and the store, asked, has no object that no ref of gitregister reaches.
2. An `import` beside a held `git gc --prune=now` of `repair --nothing-running` (a stand-in Git on the `PATH` that stops where the trace needs it): status 2, the message names `repair --nothing-running`, the store is whole, and the same `import` works afterwards. On `dev` before this packet the store is damaged (seen failing, said in the report).
3. A `repair --nothing-running` that is killed inside its gc: the next run finds a `gc.pid`, runs a `git gc` that drops nothing first, and finishes when no `gc.pid` is left; a second gc is never started beside a live one; `gc.pid` is never removed (a test that fails when it is).
4. `import` without locks leaves no `state/captured/<id>`; with locks it writes it as before.
5. The property tests of the Model section, each seen red with its rule taken back (table in the report; restored by checksum).
6. `doctor` and `status` with `refs/register/ledger.lock` there: both name it, `doctor` ends with status 2.
7. Both Gits. `scripts/gate fast`; mutation check; hand trial in the report.

## From the audit of M4-5a (2026-12-27, DECISIONS D93 point 4, D94 point 6)
The model has the answer: no note is needed. With D94 point 1 the purge's own file is the note, and this packet lifts the refusal: `transcript --fetch` fetches without locks, after the look of 2a. A tree that it brings and refuses stays in the store; the command says that it stays until `repair --nothing-running` and ends with status 2, and step 5 of that command then prunes at once also when no file has `here`. Not before the round of the model that has this as its gated text is applied (the section is completed then, with the test `a_fetch_that_a_purge_overtakes_is_not_forgotten` of the table above).

## After round 7b of the model `store` (2026-12-28)
The round is applied: step 3 and step 5 of §5.1 ("The order of `repair`") and §5.6 have the text, and `Store.tla` has `transcript --fetch` without locks as its gated text (worlds `NoLocksFetch`, `NoLocksRefused`, `NoLocksBoth`, `WordFetch`; the question before step 5 is `HasUnreached` in `Forgets`; promise `WhatIsRefusedIsGone`). Two clauses are new against D94 point 6: step 5 asks the store whether anything is unreached, also when no file has `here`, and every `.keep` file goes first. §5.5 does not have its sentence yet: `sharing/OnDemand.tla` rests on the lock, so that model gets a round without locks first (M7-5 item 123), and the sentence (`docs/plan/reports/MODEL-store.md`, "The sentences for way 1") goes in with this packet. The same report, "For M4-8", has four rows more for the table of the Model section, with their tests (`what_a_fetch_refused_goes_when_nothing_is_running`, `a_ref_of_somebody_else_keeps_a_removal_open`), and names the two tests of M4-5a that change (`without_locks_nothing_is_fetched`, `at_each_request_the_lock_has_to_be_held`). The tests go into `purge/lockless.rs`, which M4-4a made, and the rows of `verification/models/README.md` that name `purge/unlocked.rs` change with them. From D96 point 7: without locks only this command removes loose files that are no object, under its lock file (test `a_file_that_is_no_object_waits_for_the_word`).

## Out of scope

A purge that finishes by itself without locks (D89, alternatives). Two writers of `purging/<session id>` beyond the second read. A scrub's file without its tombstones.
