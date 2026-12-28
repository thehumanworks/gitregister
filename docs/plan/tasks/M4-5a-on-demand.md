# M4-5a-on-demand: a transcript that is not here is fetched when asked

Milestone: M4    Agent: implementer    Depends on: M4-2c-sync, M4-4a-purge (its removal routine; see "Base")

## Goal

A colleague's session that this clone knows only from the ledger can be read: `git register transcript <session> --fetch` gets that one session from a remote, checks it, keeps it under the remote's name and prints it. Nothing else ever fetches a transcript, and a fetched one is never sent on.

## Requirements

- REQ-SYNC-007: transcripts are fetched on demand, one session at a time, when a command needs one.
- REQ-NFR-009: when a transcript is missing, each command either works on what is present and says what was missing, or stops with exit 2; no result is reported as complete when it is not.
- REQ-SYNC-006 (fetched data is validated and kept apart), REQ-PRIV-001, REQ-PRIV-002 (a purged session is never fetched or shown), REQ-NFR-008 must hold.

## Design

Fixed: ARCHITECTURE §5.5 "A transcript that is not here", §7.2, §7.3 (the row "Transcript not local"); FORMATS §4, §8 `transcript`; DECISIONS D49.

- **Pure** (`crates/core/src/sync/demand.rs`, new): the order of remotes to ask (inputs: the remotes with `fetch` true, which ledger copies have an entry of the session); the judgment of a fetched tree against the local ledger (which snapshots are current and whole, which are refused and why) from values that the session-tree reader of M1-7 already gives; where content is read from (own ref first, then the remotes' in name order).
- **The fetch** is `Transport::look` for one ref and `Transport::fetch` for one commit, with the store's lock; then the check; then the ref through a store plan. A failed check leaves no ref. Limits before content (a session tree's file count, the transcript size of `register.maxTranscriptBytes`).
- **Reading.** `transcript`, and every reader of content behind `Store` (M2-5c moved them into `host`), finds a snapshot in this clone's session ref or in a store's ref of a remote; the availability `here` covers both. `show` and `sessions` take the first prompt from whichever manifest is here.
- **Messages.** Without `--fetch`: the session is not here, which remotes' ledgers know it, and the exact command with `--fetch`. With `--fetch` and no remote that has it: says for each remote asked what it answered (no such ref, unreachable, refused by the check), status 2.
- A purged session, a scrubbed snapshot and a session of a newer format are answered from the ledger before any network use.
- `sync` must not publish from a remote's ref: one test with two remotes at level `all`.

D57 (after this packet was written): a fetched tree that fails the check gets no ref and its objects are removed from the store before the command ends, with purge's routine (M4-4a). `transcript --fetch` uses no network when the transcript is here.

Added on 2026-12-24 (audit of M4-2b; FORMATS §3.3, ARCHITECTURE §5.5 step 4): a session of this clone's own whose current snapshot is not here, while the content of a replaced one is, counts as `older`: `show`, `sessions`, `status` and their JSON say `older` where they say whether the transcript is here (report the member names; the architect puts them into FORMATS §8); `transcript` prints the older state after one line on standard error that says so and names `--fetch`, and with `--json` the document has `current: false` and the snapshot's ID. When `--fetch` brings the newer state, the session's own tree is not touched (a fetched transcript is kept under the remote's name); the older content goes at the next write of the session's tree, as the specification says. Tests: the three commands and `transcript` in that state, with text and `--json`; after `--fetch` the newer state is printed with no such line. For this the packet may change `crates/render/**` and the view code of `crates/cli` for those commands.

Added on 2026-12-24 (report of M4-2b round 2): `SessionTree::merge` as it stands would delete an older state that this clone kept when `transcript --fetch` merges a remote tree that has nothing current either. Such a merge leaves the kept state as it is (only a tombstone removes content), and a test shows it.

## Model
No model of its own: `verification/models/purge/Purge.tla` has this command as the fetch that crosses a purge (DECISIONS D70, rule 6; ARCHITECTURE §5.5 "A transcript that is not here"). It asks for: the purge tombstone looked for again under the lock, in the same hold in which the fetch writes and the ref is written (asking before the network is not enough); the objects of a refused tree, and of a session that was purged meanwhile, gone before the command ends (acceptance 5 says "at the next packing" for B's copy after A purges: by §5.6 they go in the `sync` that brings the tombstone, before it ends). A test with a purge held between the look and the fetch carries `// model: Purge.PurgedStaysAway`.

Added on 2026-12-27 (round 2 of the model, DECISIONS D75): the order is named. The command asks for the purge tombstone first, in the hold of the lock in which it writes, and before anything of the session is written into the store; asking after the write leaves the transcript in a clone whose purge has ended when a kill comes between the two (trace of 17 states).

## After the model of sharing (2026-12-27, DECISIONS D78 point 4, D77)
1. `transcript --fetch` asks with one `ls-remote` for the ledger and the session's ref. When the ledger moved, steps 2 to 4 of §5.5 come first (`receive` in `crates/cli/src/sync/receive.rs` does them). When a snapshot then has no entry in the local ledger, it looks at the ledger again, as step 7 does: it starts over if the ledger has moved, and refuses only if it has not. Acceptance 4 keeps "a snapshot without an entry in B's ledger" for the case in which the second look finds the ledger unmoved, and gets one more test: A works on and syncs, B asks, and B gets the newer transcript (before: an honest transcript was refused).
2. The Model section names `Sharing` too: the steps `Ask`, `TakeTranscript` and `SaysRefused`, the promises `NoHonestTranscriptIsRefused` and `OnlyOwnTranscriptsAreSent`, each with its property test.
3. The ref is written after the check and with the lock. A fetch by name can bring a newer commit than the look saw: start again, do not judge it by the old look.
4. A fetched transcript goes under the remote's name and never into a session ref of this clone, which is all that `sync` reads.
5. For a session with a scrubbed snapshot the session's file gets `here` first, in the hold of the lock in which the fetch writes, and the removal runs once more before the command ends (D77).

**What the store is asked after a refused fetch** (D101, model `store` round 7c, point 6). Not the question of a purge, but whether something of what *this* run brought is still there and no ref of the store leads to it. Else a ref of somebody else makes `transcript --fetch` say that something of the refused session remains, although nothing does. The worlds of `WhatIsRefusedIsGone` with such a ref come into the gate with this packet.

## Files

May create or change: `crates/core/src/sync/demand.rs` and tests, `crates/cli/src/transcript.rs`, `transcript/**`, `crates/cli/src/{parse,help}.rs`, `crates/host/src/store_io/**` (reading content from a remote's ref; the plan step for that ref), `crates/cli/src/content.rs` or what M2-5c left of it, `crates/cli/tests/cli/transcript/**`, `crates/host/src/fake.rs`.
Must not change: `crates/host/src/transport/**`, the selection of `sync`, formats, `docs/**` other than your report.

## Base and builds (2026-12-27)

- **Base.** The copy `.work/m45a` is `dev` with the purge of M4-4a (rounds 1 to 4) joined; the purge has not passed its last audit. Call its removal routine as it is. If this packet needs a change in the purge or scrub code, stop and say so; if the routine's signature is in your way, say which and why.
- **More files** that this packet may change: `crates/cli/src/table.rs` and `crates/cli/tests/cli/table.rs` (the option `--fetch` and its help line; the page of `transcript` stays under 40 lines of at most 79 characters), the view code of `show`, `sessions` and `status` in `crates/cli/src` and `crates/render/**` for `older` (the paragraph of 2026-12-24), `crates/core/tests/sync/**` (the property tests of `demand.rs`), `verification/models/README.md` (the rows of `Purge` and `Sharing` that name tests of this packet). `sync/receive.rs` is called, not changed (M4-7 corrects its inside); if `--fetch` cannot call it as it is, stop and say so.
- **End-to-end tests** of this command exist already (M4-6a, M4-6b, written from the specification); the architect lands them. Write none.
- **Where it is built.** This machine is loaded. Whole-crate test runs and `scripts/gate fast` go to the build machine: `scripts/remote -- <command>` from the copy (Linux; one command at a time). Here: filtered tests only, one cargo at a time. The hand trial is done here with the built binary and both Gits, under `mktemp -d`.

## Acceptance

Two clones and a bare remote; A shares a session at level `all`; B has run `fetch` only.

1. B: `transcript <session>` → status 2, the message names `--fetch` and `origin`; no Git process with a URL ran. B: `transcript <session> --fetch` → prints the transcript; a second run without `--fetch` prints it too and starts no network process. `show` on B then has the first prompt.
2. The code repository of B is unchanged byte for byte; the store has the ref `refs/register/remotes/origin/sessions/…` and no `refs/register/sessions/…` for that session.
3. B shares a second remote at level `all` and syncs: the fetched session is not pushed there.
4. A tampered tree on the remote, each its own test: a transcript whose bytes differ from its manifest; a manifest that does not hash to its ID; a snapshot without an entry in B's ledger; a tree over the file limit; a newer format. No ref is written, status 2, the reason is one of a closed list of words.
5. A purged session: `--fetch` uses no network and says `purged`. After A purges and B syncs, B's fetched copy is gone (objects included at the next packing; the ref at once).
6. Two remotes, the first unreachable: the second serves it, and the output says that the first could not be reached.
7. A shallow clone and a partial clone of the code repository as B: the same results (both Gits).
8. `scripts/gate fast`; mutation check; hand trial in the report.

## After round 1 (2026-12-27; the report's two questions)
1. *The scrub note of D77* is not built here: a `Purging` of the kind scrub with `here` cannot be made outside `crates/core/src/sync/purge.rs`. `M4-4b` gives the constructor and adds the one line in `crates/cli/src/transcript/bring.rs`. Until then a run that is killed between the fetch and the removal of a session with a scrubbed snapshot can leave objects without a ref in the store; a later `--fetch` of that session removes them only when it comes to hold the lock (not when the remote answers that it has no such ref), and no other command does (audit, finding 5). M4-4b closes it with the note.
2. *A session of which the local ledger has no entry* is asked for at the remotes: yes. §5.5 has the remote's ledger fetched first when it moved (steps 2 to 4), so the entry can come with the question.

## Round 2 (2026-12-27): after the audit of round 1 (`docs/plan/reviews/M4-5a-audit.md`) and DECISIONS D93
In the same copy; the rebase onto the purge comes after it. The auditor's probes are in `.work/_scratch/audit-m45a/` (`probe.diff` and the outputs).
1. *Finding 1* (D93 point 1): when Git brought another commit than the look saw, the answer is "moved", what was brought is removed, and the remote is looked at again. A test with the auditor's interleaving, once with the old state as a kept ref and once as the clone's own ref: afterwards the new state is kept and printed, or after the tries the command says so, and in both cases `git fsck --unreachable` of the store names nothing. Say whether `fetch` and `sync` have the same case with a ledger's commit, with a test either way; if they have, it is fixed in the same function.
2. *Finding 2* (D93 point 2): Git's words go out of the sentence and out of `error`; they are shortened (`cut_words`) and printed as `Git:` lines on standard error. A test with an address that has a path and one with a credential.
3. *Finding 3* (D93 point 3): `HostError::OutputTooLarge` while the tree is read is `refused (over a limit)` and the next remote is asked. The auditor's tree as a test, with an honest second remote whose transcript is printed.
4. *Finding 4* (D93 point 4): without locks the command fetches nothing, says why and ends with status 2; nothing is asked of a remote. A test at both lock requests; the help page says it in a line.
5. *Finding 6*: `an_honest_transcript_is_neither_refused_nor_sent_on` is made to fail when the command refuses at the first look, or the rows of `verification/models/README.md` name the tests that carry the promise; `a_purge_after_a_fetch_that_was_killed_leaves_nothing` is named there for what it tests (the purge's removal).
6. The report gets a section for round 2 and loses the sentence that the next `--fetch` removes what a killed run left (finding 5).

Files, more than before: `crates/host/src/transport/fetch.rs` and its tests in `crates/host/tests/`; `crates/cli/src/help.rs` and the table test for one line.

## Round 3, after the second audit (2026-12-27)
The audit is `docs/plan/reviews/M4-5a-audit-round2.md` (FIX, one narrow finding; the four faults of round 1 are closed, 14 of 14 breaks caught, no changed expectation bent). DECISIONS D93 has points 5 to 7.
1. **D93 point 5** (finding 1, both ways): after a fetch of a session's ref the transport compares the commit that Git wrote for the fetched ref with the commit of the look. Another commit is `Moved`: what came is removed, and the remote is looked at again. So a child of the looked commit (the audit's case a) and a fetch beside an old state that only the code repository has (case b) leave nothing. If Git cannot be asked what it wrote for the fetched ref in the form the transport uses, stop and say which form would be needed. Tests first: the auditor's schedule as a test (the four commits, the three connections, the four starting states; `git fsck --unreachable --no-reflogs` names nothing after each of the 256, or a sampled set in the fast gate and all with `GITREGISTER_TESTS=whole`).
2. **D93 point 6** (finding 3): the ledger's file name leaves the sentence and `error`. If `fetch` and `sync` print it through the same function, change it for all three and adapt their tests, saying which.
3. **Known gaps in the report**, as D93 point 7 and M7-5 items 114 and 115 have them: extra objects in a pack; a ledger's commit that is away and back; a `sync` beside a removal.
4. **After the purge has landed** (the architect says when): the rebase onto it; `remove_unreferenced` then has D89's look for a gc at work, and the auditor's table of a `--fetch` at every call of another command is run again.
Evidence: filtered tests on macOS, the gate on Linux after the last edit, the report on top of the report file.

## After round 3 (2026-12-27)
Reported `partial`; patch `.work/_architect/m45a-r3.patch`; the proposed form with `-v -v` is `.work/_architect/m45a-r3-verbose-form.patch` and is not in the tree. Point 2 (D93 point 6) is done. Point 1 (D93 point 5) is stopped rightly: the transport's fetch does not say what it brought. The form (Git's `want` line, or a fetch that names the commit of the look) is decided after a round of the model `sharing` (DECISIONS D93, "Point 5 has no form yet"); until then nothing of point 1 is built and `crates/core/src/sync/transport/command.rs` stays off the list.

## Round 4 (2026-12-28): the form of D93 point 5, from round 3 of the model `sharing`
The model is `verification/models/sharing/OnDemand.tla`, on `dev` (read it and sections 1 to 9 of `docs/plan/reports/MODEL-sharing.md` in the main tree, `/Users/tomas/experiments/gitregister`, before any code, and the `protocol-models` skill). The text is ARCHITECTURE §5.5 "A transcript that is not here" and its transport's "fetch", §7.1, and DECISIONS D93 point 5 with "The form of point 5", as they stand on `dev` today. The `-v -v` form of `.work/_architect/m45a-r3-verbose-form.patch` is not taken; its four tests `nothing_stays_beside_…` are.
1. **The fetch names the commit.** The transport's fetch takes a source that is the name of a ref or a full commit ID (plain and "alone"; no negotiation tip for an ID). `transcript --fetch` passes the ID of its look. Nothing is decided by what Git prints. What `crates/host/src/transport/fetch.rs` does to find out what came (`was_here`, `look_whole`, the look before "alone") goes where an ID makes it needless; the look after a failed fetch stays.
2. **The two looks.** Each is one `ls-remote` for two names, the remote's ledger and the session's ref (the first look asks for every session today: `with_sessions` in `bring.rs`). The second follows the fetch in the same hold of the lock. Another commit or none at the session's ref: what came is removed, one more try. The ledger moved: steps 2 to 4 take it in, in this hold, and the commit is judged by it; with a tombstone of the session nothing is kept. After a ledger was taken in, the store is asked again whether it has all of the commit (the removal for a tombstone of another session takes it along), and if not, that is one more try. A commit that the store has whole by itself is not fetched and needs no second look.
3. **`receive` for a caller that has the lock.** `crates/cli/src/sync/receive.rs` may change for this and for nothing else: its steps 2 to 4 become callable in a hold that the caller has. What they do stays. Say in the report which lines moved: `M4-7` changes the inside of the same file, and the architect joins the two.
4. **A fetch that fails, a look without an answer.** The session's ref is asked for: another commit or none is one more try; the same commit ends this remote with "could not be fetched", nothing is kept, and the next remote is asked.
5. **Five tries** for one remote, whatever it does, then the sentence that the copy has ("it was changed by others at each of 5 tries. Run the command again."), with the status of today.
6. **The removal** runs at the end of every try in which a fetch failed, or something was fetched or judged that is not kept, or the ref of this remote left another state; always for a session with a scrubbed snapshot (D77). A fetch that is kept needs none.
7. **Not in this round: the merge that was cut.** §5.5 now says that the hold begins by ending a merge with this remote that was cut short. The routine is `M4-7`'s and is not on `dev`. Build nothing for it and do not write its test yet (`a_merge_that_was_cut_since_the_look_is_ended_in_the_hold`): round 5 does both after `M4-7` has landed. Name it under "Not done".
8. **Tests first**, with the names of the report's section 9 and of the ten `OnDemand` rows of `verification/models/README.md` in the main tree (take those rows into the copy's README, and change "To be written" as the tests come): `every_order_of_a_remote_keeps_the_promises` (new file `crates/cli/tests/cli/transcript/schedules.rs`), the four `nothing_stays_…` with both protocols (for protocol 0 the remote does not keep the four commits under `refs/keep/*`, or the server never refuses an ID), `a_ref_that_goes_away_after_the_look_brings_nothing`, `a_purge_between_any_two_connections_is_seen`, `a_tombstone_of_another_session_costs_a_try_and_not_the_transcript`, `a_ledger_that_moves_at_every_connection_costs_no_second_download` (it counts connections and packs), `a_fetch_that_fails_leaves_nothing`, and `a_fetch_by_id_brings_that_commit_or_fails` in `crates/host/tests/transport/fetch.rs` (the table of the report's section 2; it fails when a Git changes its mind). The tests that exist keep their promises and get the new numbers of connections: name each changed expectation with its reason. Generated runs: a sampled set in the fast gate, all with `GITREGISTER_TESTS=whole`. Both Gits, protocols 0 and 2.
9. **The report** ("# Round 4" on top) has the known gaps as they are: D93 point 7; the merge that was cut (round 5); `scrub` is not covered by this text; a second `transcript --fetch` of the same session at the same time (M7-5 item 121); only a local path and `file://` were tried, no forge (item 122). If the code needs a step that the model does not have, stop and say so.
Files, more than before: `crates/core/src/sync/transport/command.rs` and its tests where they live; `crates/cli/src/sync/receive.rs` as point 3 says. If another file is needed, stop and say which and why.
Evidence: filtered tests on macOS, one cargo at a time; `scripts/gate fast` on Linux through `scripts/remote` after the last edit. The rebase onto the purge and onto `M4-7` comes when the architect says so.

## Round 4, to its end (2026-12-28, in a cloud thread; docs/plan/CLOUD.md piece F)
The report's "State at the pause" says what is there. The files outside the list (`judged.rs`, `served.rs`, `disturbed.rs`, the host tests' `main.rs`) are allowed. Work happens in the main checkout, on Linux; `scripts/gate fast` runs there.
1. **A tombstone of a session that the look did not ask for** (decided by the architect, ARCHITECTURE §5.6): "the look that brought the tombstone saw no ref of the session" holds only for a look that asked for that session's ref. After a look for two names every other session counts as one whose ref may still be on the remote, so its tombstone writes the file in `purging/` as if the ref had been seen, and the clone goes on from it as from any other such file. Test first, with real Git, seen failing: B knows nothing of session Y; Y's ref is on the remote and the remote's ledger has Y's tombstone; `transcript X --fetch` brings the ledger; B then has the file of Y, and its next `sync` or `fetch` deals with the ref as §5.6 says and takes the file away. A second test: `fetch`, whose look asked for all sessions and saw no ref of Y, still writes none. Where the look records what it asked for is the implementer's choice; a caller must not be able to forget it.
2. **The breaks 5 to 18** of `docs/plan/kit/m45a/mutate.py` (positions 4 to 17), with the paths set in a scratch copy of the script, and one for point 1. Each turns a test red, or the report says why it cannot and what was added. Files are compared by checksum afterwards.
3. Clippy with tests; the filters `transcript::`, `fetch::`, `sync::`, `purge::`, `table::`, `counting::` of the command's tests; the host transport tests and the core `sync` tests; the four `nothing_stays_…` and `every_order…` once with `GITREGISTER_TESTS=whole`.
4. The hand trial of the Acceptance with the built binary and both Gits; `scripts/gate fast`; then the report, "Round 4" rewritten to the state at its end, with the exact sentence for ARCHITECTURE §5.6 under "For the architect".

## Round 5 (2026-12-28, piece F): the merge that was cut, on `M4-7` and today's purge
The base has `M4-7` (its first pass) and the purge with `D96` point 7. `Steps::end_merge(machine, lock)` in `crates/cli/src/sync/receive.rs` is the routine for a caller that has the lock.
1. **The hold begins by ending a merge with this remote that was cut short** (ARCHITECTURE §5.5, "in the hold of the lock"; step `EndMerge` in `OnDemand.tla`), at every try, before the ledger of the look is taken in and before the question whether the session is purged here. What such a merge brings is told as `fetch` and `sync` tell it: the note that an earlier run was finished, tombstones that came, records that arrived. A failure in it ends this remote as a failure of the ledger's fetch does.
2. **Tests first**, both Gits: `a_merge_that_was_cut_since_the_look_is_ended_in_the_hold` (`transcript/purged.rs`): at the request for the lock between the look and the fetch the copy of the remote's ledger moves to one with the tombstone of the session, and the clone's ledger does not; nothing of the session is kept. The same with a merge that was cut before the command started. `what_is_refused_goes_beside_a_file_that_is_no_object` (`transcript/refused.rs`): a tree that is refused is gone from the store also when a loose file that is no object lies beside it (D96 point 7). `every_order_of_a_remote_keeps_the_promises` gets the cut merge among the things that happen, if its generator can carry it without a rebuild.
3. **Without locks**, a `--dry-run`-like reader, and a command that asks no remote stay as they are.
4. The two rows of `verification/models/README.md` that name these tests as "to be written" say that they exist.
Files: those of round 4, `crates/cli/tests/cli/transcript/refused.rs`.

## Out of scope

Fetching all transcripts, `show --fetch`, `sync --after-push` (M4-5b), ssh and http(s).
