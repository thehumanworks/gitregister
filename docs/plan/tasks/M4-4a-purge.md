# M4-4a-purge: `purge` removes a session here and on every remote that has it

Milestone: M4    Agent: implementer    Depends on: M4-2c-sync

## Goal

`git register purge <session>` makes a session's content go away for good: a tombstone in the ledger, the transcript out of this clone's store (objects included), and on each remote the tombstone published and the session ref deleted. What could not be finished is kept in `purging/` and finished by the next `purge` or `sync`. Another clone that syncs afterwards loses its copy and never uploads it.

## Requirements

- REQ-PRIV-002: `purge <session>` records a tombstone, deletes the session's transcript locally, and deletes its ref on each remote it was shared to, in that order. It reports each destination as done, refused or unreachable, and can be run again to finish. After the tombstone, gitregister on any clone hides the session's content, deletes its local copy at the next sync, never uploads it, and never captures that session again.
- REQ-LEDGER-001 (the ledger only grows: a purge is a new record), REQ-STORE-004, REQ-STORE-007 (a killed command leaves a state that the next one completes), REQ-NFR-006, REQ-NFR-008 must hold.

## Design

Fixed: ARCHITECTURE §5.6 (Purge, "The commands", why a later sync cannot undo it), §5.5 steps 1 to 7 and "What a push did"; FORMATS §3.4, §6 `purging`, §8 `purge`; DECISIONS D48.

- **Pure first** (`crates/core/src/sync/purge.rs`, new): which remotes may hold something of a session (inputs: each remote's ledger as the store has it, the store's refs of the session per remote); the `purging` file (parse, write, remove a remote, record an ending; `Parsed` for a newer version as the other state files do); the selection for a remote (the session's tombstones that the remote's ledger lacks, and nothing else); the ending for a remote from what the steps returned. What `select` and `session_push` of M4-1 already decide for a purged session is used, not written again.
- **Order and crash gaps.** Tombstone → `purging/` file → local refs and state → objects → remotes. A kill after any of them is completed by `purge <session>` run again (it finds the tombstone and goes on) and, for the remotes, by `sync`. A test for each gap. The tombstone alone already hides the session (queries read the ledger), so no gap shows content.
- **Objects.** After the refs are gone the session's blobs must not be in the store in any form when the command returns: loose, packed, or in a pack with a `.keep`. Use the store's lock and one exact sequence of store commands (the report of M2-2c and `crates/host/src/store_io/pack.rs` say what packing does today); objects that another session's tree also names stay. A test reads every object in the store afterwards (`cat-file --batch-all-objects`) and searches the unpacked bytes for a marker string that only that transcript held.
- **Remotes.** `receive` (M4-2b), then one publishing commit for the tombstones (M4-2c's step 6 with a given selection: ask for that function to take the selection as a parameter if it does not), then the deletion of the ref with the value that the look of this run saw, through M4-2c's step-7 push (second try, `LookAgain`, several URLs as there). No consent is asked; `check_push` is. Signing as M4-3 if it is there (the commit is a published one).
- **`sync`** of a remote that is named in a `purging/` file does that remote's part first, also when the remote is not shared, and says so in one line; a file it cannot read is said, not skipped silently.
- **The drain and capture** already refuse a purged session (M3); one test here that an event for it that waited is dropped (not counted: decided 2026-12-26, ARCHITECTURE §5.6).
- **Output** as FORMATS §8; the text form is one line for this clone and one for each remote, then the sentence about the agent's own file when it exists. Never a title or a prompt.

D57 (after this packet was written): when signing is required and fails, the session ref is deleted all the same, the tombstones wait, and the remote ends as `not signed` and stays in `purging/`; a refusal or a failed signature is remembered in `remotes/<remote>/error`; `here.bytes` counts transcripts; the routine that removes objects is also what a refused fetched tree needs (M4-5a calls it), so give it an interface that takes the objects or refs to drop.

Added on 2026-12-24 (audit of M4-2b): after a tombstone arrived through `fetch` as well as through `sync`, the content it names is gone from the store's objects (`git cat-file` no longer prints it), not only from the session's ref (FORMATS §3.4: "its content is deleted"). One path does both; a test for `fetch` alone.

## Model
`verification/models/purge/Purge.tla` (report `docs/plan/reports/MODEL-purge.md`; DECISIONS D70; ARCHITECTURE §5.6 and §5.5 as of 2026-12-26). Round 4 builds the seven rules of D70 as §5.6 words them, and nothing of D65's list of commits stays. The property tests go to `crates/cli/tests/cli/purge/steps.rs`: generated steps of two clones and two remotes with a kill at every write, on the harness of `gaps.rs` and `meanwhile.rs`, each naming its promise with `// model: Purge.<name>`: `FinishedHereIsGoneHere`, `FinishedEverywhereIsNowhere`, `DoneThereIsGoneThere`, `OwedIsRemembered`, `WhatStaysThereIsSaid`, `WhatIsHeldIsSaid`, `OtherSessionStays`, `PurgedStaysAway`. The report's ten traces (four of D65, six of two clones) are each a named test. Tests that say the opposite of rule 1 change by this decision and are listed in the report as changed expectations: those of `purge/cut.rs`, and `a_note_about_a_session_that_is_not_purged_deletes_nothing` in `purge/left.rs`. If the code needs a step the model does not have, stop and report.

## Round 4 (2026-12-26)
On top of round 3 (`.work/m44a`), the seven rules of D70 as ARCHITECTURE §5.6 and §5.5 word them and FORMATS §7 gives the file; the places are those of the round 3 report. `cut_short.rs` stays as the net. The file has no list of commits any more; a file of round 3's form that a trial store still has is read as `here`. The interim rule of the hour for a pack without its index stays. Not in this round: the atomic push (D70, alternatives), `scrub` (M4-4b), `transcript --fetch` (M4-5a; only the host function it will call under the lock may be prepared), the drain's `gc --auto` (M7-5 item 63). Tests first: each of the model report's ten traces as a named test that fails on round 3, then the property tests of the Model section, then the code. The tests listed in the round 3 report as saying the opposite change by this decision; each goes into the table of changed expectations with its rule.

## After round 2 of the model (2026-12-27, DECISIONS D75)
In round 4, on top of what it has:
1. The stamp `noted` in every entry of the file (FORMATS §6), new whenever a remote is put in and whenever a `sync` notes a push; a purge reads it before its last look and takes the remote out only when it is the same. It replaces the flip of `last` in `Purging::sent`. Property test of `Purging` alone: after any sequence of `add`, `sent` and `end`, no entry is one that it was before. Test of the command: `two_senders_and_a_purge_do_not_lose_the_remote` (two `sync`s that push the same commit while the clone purges, each killed after its note).
2. The sender asks also after a push that ended without an answer; at a file of a newer version it still deletes the ref that this run sent.
3. A merge that brings records of a session which is purged here, from a remote without its tombstone, writes the file for that remote (§5.6, "A clone that a tombstone reaches").
4. `remove` in `sync/leaving.rs` must not go on over an error of the question to the store (rules 2 and 3 of D70): the modeler saw `Err(_) => {}` there on 2026-12-27.
5. The hour for a pack without its index is gone (D72 rule 1; said by message on 2026-12-26). The file is in FORMATS §6, not §7.
6. One more promise for the property tests: `Purge.NothingUnasked`.

## Files

May create or change: `crates/core/src/sync/purge.rs` and tests, `crates/cli/src/purge.rs`, `purge/**` (new), `crates/cli/src/sync/**` (the selection as a parameter; the `purging/` part of `sync`), `crates/cli/src/{lib,parse,help}.rs`, `crates/cli/src/status*` (the count of `purging/` files, one line), `crates/host/src/store_io/**` (removing unreferenced objects now), `crates/core/src/plan/**` only if a plan step is missing (say which), `crates/cli/tests/cli/purge/**`, `crates/host/tests/**`, `crates/host/src/fake.rs`.
Must not change: `crates/host/src/transport/**`, record formats, `docs/**` other than your report, `scrub` (M4-4b).

## Acceptance

Two clones (A, B) and a bare remote, real Git, both Gits.

1. A shares a session at level `all`, B syncs and has it. A: `purge <session>` → A's store holds no object with the transcript's marker; `show` on A says `purged`, never the first prompt; the remote has the tombstone and no session ref; `purging/` is empty. B: `sync` → B's copy is gone (objects too) and B's `show` says `purged`. B never pushes the ref again (a `sync` of B right before A's deletion, driven in the test, is undone by B's or A's next `sync`).
2. The remote refuses the push → that remote `refused`, status 2, the file keeps it with `last`; after the hook is removed, `purge` again finishes and removes the file. The same through `sync`. Unreachable likewise.
3. `share origin none` after sharing, then `purge` → still deletes on the remote (no consent needed). A mirror or `ext::` remote → `unfit`, kept.
4. The remote's name now points to another repository that knows nothing of the session → `nothing there`, the sentence about an earlier URL, status 0, the file loses the remote.
5. A full key that was never seen → tombstone written, `wasKnown` false; an import of that session afterwards is refused as purged. Eight digits that name no session → status 2, nothing written. Digits that name two → status 2.
6. Each crash gap (five) → run again → the same end state as an uninterrupted run.
7. `--dry-run` → byte for byte nothing changed locally, no Git process with a remote's URL.
8. A second session whose transcript shares blobs with the purged one keeps them.
9. Purging twice says that it is purged already, status 0.
10. The published commit adds the tombstones and no other record, also when other records wait (compare the trees).
11. `scripts/gate fast` passes; mutation check on the changed lines; a hand trial with the built binary whose output is in the report.

## Round 5 (2026-12-27): after the audit of round 4 and DECISIONS D89, D90

The copy is `.work/accept-m44a` from now on (today's `dev` with rounds 1 to 4 joined; the join's two faults are corrected). Review: `docs/plan/reviews/M4-4a-purge-audit-round4.md`.

1. **D90** (finding 2): `repair --nothing-running` removes a pack whose index cannot be made only when every ref of gitregister can be walked without it; otherwise the pack stays and is named, status 2. A test with a stand-in for `index-pack` that fails on a good pack: the ledger and the sessions are still there afterwards.
2. **No writer removes `gc.pid` or `gc.pid.lock`** (D72, D76, D89 point 3; finding 3), the removal neither, and `repair --nothing-running` removes `gc.pid.lock` only. When Git refuses the removal's `gc` the purge stays open and names what is there (M2-9 Design 5; its "After round 3", point 4). `after_a_killed_gc_the_store_is_packed_again` changes as M2-9 acceptance 2 says; say in the report which other expectations change and why.
3. **The look of D80** in `give_index` (finding 3; M2-9 "After round 3", points 1 and 3): an index is given only while the store has no `gc.pid.lock` and no `gc.pid` younger than 12 hours, looked at just before the index gets its name; `repair --nothing-running` does not ask. For every place that gives an index. `a_gc_that_was_killed_is_made_good` changes for the moments that M2-9 names, and for no other.
4. **D89 point 1**: where locks are not supported, a removal (`purge`, `sync`, `fetch`, a tombstone that arrives) runs no `git gc` and deletes no object; `here` stays while the store has an object that no ref of gitregister reaches; status 2; the message names `repair --nothing-running` and no cause. `repair --nothing-running` goes on removing the objects as it does today; its order under the ledger's lock file is packet `M4-8`, and so is the announcement. **D89 point 7**: the events of the session go from `events/` first and from `events/failed/` after it.
5. **Finding 4**: the JSON of a `sync` that finished a deletion that waited says what the run did (the tombstone that was published, the ref that was deleted), as the text does. If FORMATS §8 `sync` has no member for it, stop that point and say which member is missing.
6. **Finding 5**: a test for each of the seven breaks that no test held, where an input can show it; the first two are required (the stamp is read before the look, D75; a killed writer's draft does not count as "nothing here"). For one that no input can show, say why.
7. **DECISIONS D87 point 1**: a test that after a purge a later event of the session brings back `state/sessions/<id>` and nothing else, and that the file has no content, prompt or edited path.
8. **The long tests**: `steps.rs` keeps its nine seeded tests whole; the sweep of kills and of lock requests is sampled unless the environment has `GITREGISTER_TESTS=whole` (`scripts/qa/test.sh full` sets it). Say in the report how long the file takes in the fast gate afterwards, and run the whole sweep once by hand.

Files, beyond the lists above: `crates/host/src/store_io/**` and `crates/host/tests/**` for points 1 to 3, `crates/cli/src/repair.rs`, `crates/cli/tests/cli/repair.rs`, `crates/cli/src/sync/command.rs` and the JSON view of `sync` for point 5.

## Round 6, after the audit of round 5 (2026-12-27)
The audit is `docs/plan/reviews/M4-4a-purge-audit-round5.md` (FIX); the decision is DECISIONS D96; ARCHITECTURE §5.1 has the changed sentences.
1. **D96 point 1**: when Git refuses to make an index in the store, the host tries once more with an empty object directory in place of the store's (the index written to its place in the store). Tests first, both Gits: the audit's case E (a good pack, a loose blob empty; another with garbage) ends with the index made and `verify` passing, by plain `repair` and by any writer that gives a pack its index; a pack that is damaged itself is refused both ways.
2. **D96 point 2**: the walk before a removal reads every object to its end with the pack set aside (your choice of plumbing, inside the host's closed list of commands and its limits; say which). Test: a damaged pack beside a ref whose blob is loose and damaged stays and is named, status 2.
3. **D96 point 3**: the walk is over every ref of the store and its `HEAD`. The test that holds case B (`refs/heads/mine`) changes: the pack stays. A test for a ref of a remote's copy (finding 2: leaving out `refs/register/remotes/` must turn a test red).
4. **Git's reason** (question 1, M7-5 item 112): the host keeps what `index-pack` says, and `repair` prints it through `cut_words`. `crates/host/src/real.rs` is on the list for this alone; the lock's file is lent as you proposed. The test that holds "what it said is not known" changes.
5. **Advice beside a pack that waits** (finding 4): while a pack waits for its index, `repair` does not say that the ledger or a session is missing and names no `update-ref -d`; it says that the pack waits and for how long at most. **`doctor`** (finding 5) names the pack and the gc file, as D80 says.
6. **Tests for two breaks** (finding 6): a pack with `WhyNot::Failed` stays on a person's word too. For the first look for a gc: a test if an input can show it, else say why not.
7. **The sampled lock requests** (finding 3) start at 1 with a step of 5, and the comment says what is tried.
8. **The three hook tests** that failed once on Linux (`install::news::every_commit_of_a_session_that_a_search_found_is_linked`, `install::rewritten::an_amended_commit_has_the_session_of_the_old_one`, `install::rewritten::commits_that_wait_for_a_transcript_pass_the_session_on`) use the helper `drains()` of `install/squashed.rs`, as the auditor proposes; what they expect of the ledger does not change.
9. **D96 as corrected the same day** (point 6 there; this replaces "by any writer" in point 1): the second try is `repair`'s alone, with and without `--nothing-running`; another writer leaves a refused pack, names it and says `repair`. **No `git prune-packed`** (D96 point 5 was taken back the same evening: it can delete the last whole copy of an object). With Git 2.56 a damaged loose copy can keep `repair` at status 2 after the second try; what cures that comes as point 10 when round 7b of the model `store` is in, and is not built before. Until then the tests of point 1 expect what is decided: the index is made and the pack stays; for Git 2.56 they say in a comment that status 0 waits for point 10.
Files, beyond the lists above: `crates/host/src/real.rs` (point 4), `crates/cli/src/doctor/**` (point 5), `crates/cli/tests/cli/install/**` (point 8). Evidence: the gate on Linux after the last edit; a hand trial of case E with both Gits; the report on top of the report file. The purge lands before `M4-8`.
11. **Advice beside a pack that Git refused** (D96 point 8, your question of round 6): while a refused pack is in the store, `repair` names no `update-ref -d` and calls nothing missing for good, with and without `--nothing-running`; it names the pack, says what Git said, says that what it does not find may be in that pack, and that a person who knows the pack to be bad can move it out of the store and run `repair` again. `doctor` names the pack as it does one that waits. Tests with both Gits: a refused pack (the index cannot be made twice) beside a ref whose objects are only in it: no `update-ref` in any output, text and `--json`; the pack moved away: the next `repair` says what is missing as before. Point 10 is still to come.
12. **Test hooks that never end** (M7-5 item 116): the `update` hooks of `purge::senders::two_senders_and_a_purge_do_not_lose_the_remote` and of `sync_crossed_by` in `purge/traces.rs` wait in a loop without an end for a file that the test writes; when the test ends early, a `git-receive-pack` and its hook stay for good (four were alive a day later). Every hook of a test in this packet's files stops after a number of rounds and then fails, as the hooks of the host's tests do.

## Out of scope

`scrub` (M4-4b), removing anything from a forge's own storage, the agent's session file, `status` and `doctor` beyond the one count.
