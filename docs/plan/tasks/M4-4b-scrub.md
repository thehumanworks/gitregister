# M4-4b-scrub: `scrub` redacts a stored session again and replaces it everywhere

Milestone: M4    Agent: implementer (the one of M4-4a, same copy)    Depends on: M4-4a-purge

## Goal

A secret that was found after capture can be taken out: `git register scrub <session>` redacts every current snapshot again with the rules of now, replaces the ones that change here and on the remotes, tombstones the old ones, and says what happened to each.

## Requirements

- REQ-PRIV-003: `scrub <session>` redacts every current snapshot of a stored session again with the current rules and replaces the old ones locally and on the remotes they were shared to. It says which snapshots changed, which were already clean, and which it could not obtain and removed.
- REQ-REDACT-001 to 005 (the same redaction path as capture; only the kernel constructs `Redacted`), REQ-SYNC-002, REQ-LEDGER-001, REQ-STORE-007 must hold.

## Design

Fixed: ARCHITECTURE §5.6 (Scrub, "The commands"), §6; FORMATS §3.3 (`replaces`), §3.4 (a tombstone with `snapshot`), §4, §6 `purging` (kind `scrub`), §8 `scrub`; DECISIONS D48 points 6 to 8. Everything about remotes, the `purging/` file, object removal and crash gaps is M4-4a's machinery with another selection.

- **What is redacted again.** For each current snapshot: the agent's source file when `state/sessions/<id>` names one that exists and whose content still continues the snapshot (the check that capture uses for "the file grew"), otherwise the stored transcript. A stored transcript is already redacted text: redacting it again only adds replacements, and the markers that are there stay as they are (a test: scrubbing twice changes nothing the second time).
- **A snapshot that is not here** is fetched: its session ref from a remote whose ref in the store names it, into the store, checked against its manifest as every arriving transcript; removed again afterwards if this clone did not hold the session before. If no remote gives it: tombstone without replacement, result `removed`.
- **One plan locally** (ledger commit `scrub`: new entries with `replaces`, tombstones for the old snapshots; then the session ref), then objects, then remotes. Crash gaps as in M4-4a, each tested.
- **Remotes.** The tombstones and the new entries are published; the ref is rewritten without the old snapshots. The new snapshots go only where `standing` is `Good(all)` and `effective` sharing allows the session; elsewhere `sent` is false and a later `sync` sends them when it may. Deleting needs no consent.
- **Rules of now** means the detectors of this build and the user's configuration that capture reads (`register.redact*`); the result line says how many values more were replaced, never which.
- Output as FORMATS §8; never a part of the transcript.

D57 (after this packet was written): content "cannot be obtained" only when every remote that may hold something of the session answered and none has it; when the content of a current snapshot was not obtained and one did not answer, `scrub` writes nothing and ends with 2; when every current snapshot's content was obtained (from this clone or from a remote that answered), a remote that is away holds nothing back and is finished later (ARCHITECTURE 5.6 as of 2026-12-24). The new snapshot is kept here whenever this run sent it to no remote. `not signed` as for purge. The new entries follow the SessionEntry row of §5.5; the tombstones always go. A second `scrub` finishes unfinished remotes also when no snapshot changes.

Added on 2026-12-24 (tester, M4-6b round 3; ARCHITECTURE §5.6): a clone that fetched the content only to scrub it keeps the new snapshot while a remote of the session is in `purging/`, sends it when that remote is finished, and drops it then; which snapshots those are is the key `held` of the `purging` file (FORMATS §6), and a `sync` that finishes the remote must not fetch the session again or leave its objects in the store. Test: two remotes, one away during the scrub; after it is finished there, it holds the new snapshot's transcript and this clone no longer does.

Added on 2026-12-24 (report of M4-2b round 2; ARCHITECTURE §5.6): a scrub that changes or removes a snapshot also writes a tombstone for every snapshot of the session that the ledger names as replaced and that has none, in the same ledger commit, and they are published with the others. Tests: a second clone that kept an older state of the session (its local snapshot was replaced by a fetched entry) no longer has that content in its store after its next `fetch`; a scrub that leaves every snapshot unchanged writes no tombstone.

## Model
`verification/models/purge/Scrub.tla` (DECISIONS D71; ARCHITECTURE §5.6 `scrub`): the order of the writes is the model's (the file; the session ref with the new snapshots beside the old; the ledger commit; the session ref without the old; the objects; the remotes), and the rules 3 to 7 of D70 hold as for a purge. Property tests in `crates/cli/tests/cli/scrub/steps.rs`, a kill at every write, with `// model: Scrub.<name>`: `NeverNowhere` (the redacted transcript is in this clone or on a remote at every moment after the first write), `FinishedHereIsGoneHere`, `WhatStaysThereIsSaid`. One file a session (a purge takes a scrub's over; a scrub refuses a purge's); a `sync` that finds a scrub's file without its tombstones says to run `scrub` again.

Added on 2026-12-27 (round 3 of the model, DECISIONS D77): whoever fetches the session ref of a remote for a session with a scrubbed snapshot writes `here` into the session's file first, in the same hold of the lock, and removes here once more after the push (ARCHITECTURE §5.6 "Scrub", §5.5 step 7). This packet builds it for `scrub` and for the `sync` that is there (`bring_locked` in `crates/cli/src/sync/there.rs` fetches the whole commit when no ref of the store names it, and nothing removes it after `may_keep` refused the ref); `transcript --fetch` gets it in `M4-5a`. A property test with a kill at every write holds `Scrub.FinishedHereIsGoneHere` for both: the scrubbing clone that shared the session itself, and a later `sync` after a clone that had not learned of the scrub sent the old snapshot again. A merge that brings the entry of a snapshot which is scrubbed here writes the file for that remote as for a purge (D75 rule 4), with its own test.

Added on 2026-12-27 (round 2 of the model): the promises `Scrub.APurgeStaysAPurge` and `Scrub.PurgedStaysAway` (a purge of the same session at any moment of a scrub) get their property tests too; a snapshot of `held` that was sent to no remote is kept when the file goes (FORMATS §6 corrected).

## Files

May create or change: `crates/core/src/sync/scrub.rs` and tests (what to do with each snapshot as a function of values; the selection for a remote), `crates/cli/src/scrub.rs`, `scrub/**` (new), `crates/cli/src/{lib,parse,help}.rs`, `crates/cli/src/purge/**` and `sync/**` only to share M4-4a's functions, `crates/cli/tests/cli/scrub/**`, `crates/host/src/fake.rs`.
Must not change: the redaction code (`crates/kernel/src/redact*`, the detectors) and capture: scrub calls them; `docs/**` other than your report.

## Acceptance

1. A transcript with a value that no rule knew at capture; then a `register.redact` rule for it; `scrub` → `changed`, the new snapshot's transcript lacks the value (search the store's objects for the marker), the old snapshot's objects are gone, `show` and `transcript` give the new one; the ledger has the entry with `replaces` and the tombstone.
2. Nothing new to find → `unchanged`, nothing written (no commit, no ref change).
3. Two current snapshots (a rewritten file), one changes, one does not → each its own line.
4. From the source file when it still continues the snapshot; from the stored transcript when the file is gone or was rewritten (`from` says which).
5. Shared at level `all`: after `scrub` on A the remote's ref has the new snapshot and not the old; B's `sync` takes the old snapshot out of a copy that B holds (one that B asked for with `transcript --fetch`); a `sync` of B that fetched the ref because of the scrub keeps what it fetched, the new snapshot with it (DECISIONS D86 point 5). Shared at `ledger`: only records go. After `share origin none`: the old snapshot leaves the remote, `sent` is false.
6. A snapshot that is on the remote and not here → fetched, scrubbed, and not kept if the session was not here; with the remote unreachable → `removed` only when no remote has it, otherwise the command says that it could not obtain it now and changes nothing for that snapshot (status 2).
7. A purged session → refused with a sentence, status 2. A session with pending work or `private` → scrubbed locally; nothing new is sent.
8. Scrub twice → the second says `unchanged`.
9. Crash gaps and `--dry-run` as in M4-4a.
10. `scripts/gate fast`; mutation check; hand trial in the report.

## From M4-5a (2026-12-27)
`transcript --fetch` of a session with a scrubbed snapshot needs the note `here` in the session's `purging/` file before the fetch (DECISIONS D77), so that a run that is killed is finished later. This packet gives the constructor in `crates/core/src/sync/purge.rs` and adds the one line in `crates/cli/src/transcript/bring.rs`, with a test that kills the run between the fetch and the removal. Until then nothing cleans up reliably: a later `--fetch` removes what a killed run left only when it comes to hold the lock (audit of M4-5a, finding 5). The test therefore asks that `sync` and `repair` finish it too.

## Out of scope

New detectors, scrubbing all sessions at once, the agent's own file.

Added on 2026-12-25 (report of M6-5 round 4): the scope of a session is carried on by its current snapshots (ARCHITECTURE §5.3: a capture of a session that has a current `mixed` snapshot is `mixed`). The entry that `scrub` writes in place of an old one keeps the scope of the one it replaces, and a test shows that a session that was `mixed` before a scrub is `mixed` after it and after the next capture. After a tombstone alone (`purge`) nothing is left to carry it; say in the report what the next capture of such a session gets.
