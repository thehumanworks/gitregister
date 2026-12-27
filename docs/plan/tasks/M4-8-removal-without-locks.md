# M4-8-removal-without-locks: a purge on a file system without locks is finished by `repair --nothing-running`

Milestone: M4    Agent: implementer    Depends on: M4-4a-purge, M3-22-drains-without-locks (the drains' half), a round of the model `store` (below)

## Goal

Where nobody can hold a lock, a removal announces itself, deletes no object and waits before it gives way; `repair --nothing-running` removes the objects under the ledger's lock file; `import` writes no `state/captured/`; nobody removes `gc.pid`. After this packet a purge on such a file system cannot damage the register, and one command finishes it.

## Requirements

- REQ-PRIV-002: a purged session is removed here and everywhere it was published, and the command never says "removed" of what may still be there.
- REQ-STORE-007, REQ-CAPTURE-009: the store is whole after any kill, and nothing that was captured is lost, also without locks.

## Design

Fixed: DECISIONS D89 (all eight points), D87, D85, D35; ARCHITECTURE §5.1 ("Leftovers" from "On a file system without locks", "The order of `repair`"), §5.6 ("In order", "What the store is asked"); FORMATS §6 `purging`, `captured`.

1. The removal here (`purge`, `scrub`, `sync`, `fetch`): the announcement before the first deletion; `purge`'s own after its drain; the wait of 10 seconds for those seen at the first look; the look at its own directory before `here` goes; no `git gc` and no object removed; status 2 and the message that names `repair --nothing-running` and no cause. `purging/<session id>` is read again right before `here` is taken out, so that a note which a `sync` wrote meanwhile is kept.
2. `repair --nothing-running` without locks: the five steps of §5.1, with `refs/register/ledger.lock` found (a `git gc` first, the file away afterwards) and made (around `git gc --prune=now`).
3. `gc.pid` is never removed, with locks neither: when Git refuses its gc, `repair` ends with status 2 and says that a gc is at work or was on another machine in the last 12 hours.
4. `import` without locks writes no `state/captured/<id>`.
5. `doctor` and `status` name a `*.lock` under `refs/register/` that stays (§5.1, D35; today `doctor` calls the ledger readable with `ledger.lock` there), and `doctor` no longer says "two commands at once are safe" where there are no locks. `repair --help`: "It never deletes a record or a transcript, but for a purge that was begun".

The implementer's choice: where the removal's steps live, the names of the messages (report them).

## Model

`verification/models/drain/Announce.tla` (`Announce.purge.cfg`, `Announce.purge.full.cfg`): the steps `Buries`, `RemovesState`, `RemovesEvents`, `LooksAtItsOwn`, `SaysFinished`; the promises `FinishedHereIsGoneHere` and `ARemovalIsFinished`, each with a property test marked `// model: Announce.<Promise>`. `verification/models/README.md` names the tests. The objects (points 2 to 4 of D89) are in the model `store` after its next round; this packet does not start before that round is applied (D66), and its Model section is completed then.

## Files

May create or change: `crates/cli/src/purge/**`, `crates/cli/src/sync/leaving.rs`, `crates/cli/src/repair*`, `crates/cli/src/import*` (the one write), `crates/cli/src/doctor*`, `crates/cli/src/status*` (the lock file that stays), `crates/host/src/store_io/**` (the lock file, the gc), `crates/core/src/**` only for a pure decision that the above needs, the tests beside each, `crates/cli/src/table.rs` (the help line of `repair`), `verification/models/README.md` (names of tests).
Must not change: the drains (M3-22 has them), formats, `docs/**` other than your report, `verification/models/**` other than the README.

## Acceptance

1. A stand-in for a file system without locks (as the tests of M3-22 have it): `purge` deletes refs, state files and events, runs no `git gc`, ends with status 2, names `repair --nothing-running`; `status` counts the deletion; `repair --nothing-running` then ends it with status 0, and the store, asked, has no object that no ref of gitregister reaches.
2. An `import` beside a held `git gc --prune=now` of `repair --nothing-running` (a stand-in Git on the `PATH` that stops where the trace needs it): status 2, the message names `repair --nothing-running`, the store is whole, and the same `import` works afterwards. On `dev` before this packet the store is damaged (seen failing, said in the report).
3. A `repair --nothing-running` that is killed inside its gc: the next run finds `ledger.lock`, runs `git gc` first, and finishes; a second gc is never started beside a live one; `gc.pid` is never removed (a test that fails when it is).
4. `import` without locks leaves no `state/captured/<id>`; with locks it writes it as before.
5. The property tests of the Model section, each seen red with its rule taken back (table in the report; restored by checksum).
6. `doctor` and `status` with `refs/register/ledger.lock` there: both name it, `doctor` ends with status 2.
7. Both Gits. `scripts/gate fast`; mutation check; hand trial in the report.

## From the audit of M4-5a (2026-12-27, DECISIONS D93 point 4)
`transcript --fetch` fetches nothing on a file system without locks, because a purge can run whole between its question for the tombstone and its fetch, and a run that is killed then leaves the transcript where nothing looks again (`.work/_scratch/audit-m45a/probe_without_locks.txt`). A question for the model `store`: is there a rule that holds `PurgedStaysAway` there, for example a note written before the fetch that every later command finishes? If one holds, this packet builds it and lifts the refusal; if none does, the refusal stays and the guide says so.

## Out of scope

A purge that finishes by itself without locks (D89, alternatives). Two writers of `purging/<session id>` beyond the second read. A scrub's file without its tombstones.
