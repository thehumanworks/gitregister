PACKET: M4-5a-on-demand
STATUS: done (rounds 1 to 5 and three passes; the gate has one failure that belongs to `M4-7`, see the third pass)
REQS: REQ-SYNC-007 (the part on demand), REQ-QUERY-005, REQ-QUERY-009, REQ-PRIV-002, REQ-SYNC-006, REQ-NFR-009

# Third pass: round 5, and a look at the joined base

**Round 5 is built, and the look at the joined base found no way in which a purged, scrubbed or refused transcript is printed, gets a ref or stays.** The look found three smaller faults, all in what the command says or does first. They are corrected.

## Round 5: a merge that was cut short

`transcript --fetch` now ends such a merge with the remote that it asks, in two places:

- **Before each first look**, in a hold of its own, with the same function as `fetch` and `sync`. ARCHITECTURE section 5.5, step 4, asks for this "also when the remote has nothing new or is gone". The packet's round 5 names only the hold; without this place a remote that did not answer left the merge as it was.
- **At the start of the hold behind the look**, before the ledger of the look is taken in. When that brings the tombstone of the session, the answer is "purged" at once and nobody is asked again. That is `EndsMerge` and then `Hold` in the model.

What the merge brought is told on standard error as `fetch` tells it, with the name of the remote: that an earlier run was cut short, and what arrived. A failure ends the remote as a failure of the ledger's fetch does.

**What was wrong before.** While the remote answered, the next look healed the merge, silently. When it did not answer, or had an older ledger again, the tombstone stayed out of the ledger of the clone, and the command said "unreachable" or "replaced" for a session that was purged. Nothing of the session came in then.

## What the look found

| | Fault | Now |
|---|---|---|
| 1 | No merge was ended before the look (above) | It is ended |
| 2 | The notes of a merge did not say which remote they are about | Each begins with the name of the remote, as in `sync` |
| 3 | With somebody's own ref in the store, each refusal said "This clone's store could not be cleaned". It had been cleaned; only what that ref keeps was left | "What was fetched and is not kept was deleted, but some of it may still be in the store", and then the ref and what to do. When the removal really fails, the sentence is the old one |

## What changed

| File | Change |
|---|---|
| `crates/cli/src/transcript/bring.rs` | The two places, the question for the purge behind the second, the sentence of fault 3 |
| `crates/cli/src/transcript/told.rs` (new) | `Told`, moved out of `bring.rs`, and how it takes over a merge |
| `crates/cli/src/transcript.rs`, `fetch.rs` | One line each for the new module |
| `crates/cli/src/sync/receive.rs` | `Steps::end_and_look` is new; `Steps::end_merge` remembers a problem as the other two do |
| `crates/cli/src/sync/view.rs` | `of_merge` is `pub` |
| `crates/cli/tests/cli/transcript/{purged,refused,said,schedules,served,world}.rs` | Six tests, and the cut merge among the things that happen in `every_order…` |
| `verification/models/README.md` | The row of `NothingPurgedIsKept` says that the test exists. The row of `WhatIsRefusedIsGone` named its test already as if it existed; now it does |

## Evidence

| Test | Before the code |
|---|---|
| `a_merge_that_was_cut_since_the_look_is_ended_in_the_hold`: before the command and at each request for the lock; the remote purged, as before, or gone; both Gits | red, the merge was not told |
| `a_merge_that_was_cut_is_told_beside_the_transcript` | red, standard error was empty |
| `a_merge_that_cannot_be_ended_ends_the_remote` | red, the remote was asked |
| `every_order_of_a_remote_keeps_the_promises` with cut merges | red, none was ended |
| `what_is_refused_beside_a_ref_of_somebody_else_is_deleted` | red, "could not be cleaned" |
| `what_is_refused_goes_beside_a_file_that_is_no_object`, both Gits | green at first: the purge's change had built it. Red in break 7 |
| `a_merge_that_cannot_be_ended_in_the_hold_ends_the_remote` | written after the code, because break 6 was green. Red in it now |

Nine breaks, each in one place, each file compared by SHA-256 afterwards. All are red now: (1) no ending in the hold, (2) none before the look, (3) no question for the purge right after it, (4) what arrived is not told, (5) no name of the remote, (6) a failure of the ending passed over, (7) loose files that are no object stay, (8) the old sentence of fault 3, (9) tombstones of a merge not noted.

**The gate is red with one failure, which is not of this packet.** `scripts/gate fast` on the last state of code and tests: `RESULT: FAIL`, 1,323 tests of the command passed and 1 failed, every other step ok. The failure is `sync::shared_with::the_comment_and_sync_agree_on_who_is_shared_with`. The lead says that it belongs to `M4-7`, is corrected in that copy, and that a gate with only this one and `install::rewritten::a_squash_has_the_links_of_all` counts as passed.

| Other runs, Linux | Result |
|---|---|
| `cargo test --workspace --no-fail-fast`, because the gate stops at the first package with a failure | 3,933 passed, 2 failed: the two tests above |
| `transcript:: sync:: purge:: fetch::`, before the last test was added | 385 passed, 1 failed: the first of the two |
| The four `nothing_stays_...` and `every_order...` with `GITREGISTER_TESTS=whole` | passed. Of 600 generated runs 211 kept, 124 purged, 99 killed, 72 no such ref, 46 refused, 45 failed, 3 changed; 111 ended a merge that was cut |

**By hand**, with the built binary, SHA-1 and SHA-256: a cut merge with news and with two tombstones, the remote there and gone. The transcript that had been kept of a purged session was out of the store after the command, though the remote was away. With SHA-1, the binaries from before and after the change side by side: a cut merge with the remote gone, and with an older ledger there again ("unreachable" and "replaced" before, "purged" now); a refusal alone, beside a ref of somebody else, beside loose files that are no object, and beside a `git gc` at work; a damaged pack; a remote removed from Git before and after a transcript was kept. In the second group only the sentence of fault 3 differs. A session that goes on, and a purge that comes with `sync`, were tried with the binary from before.

## Looked at and found right

- **A kept ref later.** It is no capture of this clone: `sync` at the level `all` had nothing to send. When the session goes on, `sync` leaves the kept state alone, `sessions` says "not here", and `--fetch` replaces it. The tombstone of a purge that comes with `sync` removes it. (A scrub was not tried by hand: this base has no `scrub` command. The tests with a tombstone of a scrub pass.)
- **A remote that was removed from Git.** What was kept is still printed; asking says that there is no such remote.
- **`Steps` against `receive`.** The same order now, the same notes and remembered errors. `trusted` does not move when a merge is ended.
- **The loose files of D96 point 7** go in every removal of this command.

## Not done / known gaps

- That `Steps::end_merge` remembers a problem has no test. The problems that are remembered at this place need a ledger over the limits, or two contents with one hash.
- When a cut merge brings the tombstone and the remote then does not answer, Git's words about the connection stand below "was purged", without a sentence that names the remote.
- "Then run the command again" does not always help; see the second pass, "What stays open".
- Not run: the full gate, the larger models, a forge, macOS.

## Needs a decision

None.

## Out-of-scope observations

- **Plain `fetch` does not name the remote in its notes** (`crates/cli/src/fetch.rs`): "an earlier run was cut short while it merged its ledger". `sync` does. To see it: two remotes with `fetch`, a merge cut with one of them, then `fetch`.
- Comments in the code cite DECISIONS D101 (`crates/cli/src/sync/left.rs`), and `docs/spec/DECISIONS.md` has no such entry.

# Second pass

A new look at the committed change, without this report, by an implementer with a fresh context. Six faults are corrected. **I found no way in which a purged, scrubbed or refused transcript is printed or gets a ref.** One fault let refused content stay in the store for longer than it had to, without a ref: when its removal had failed and the next remote served the transcript (number 3). The others are in what the command says and in who can read what it fetched.

## What was found and corrected

| | Fault | Now |
|---|---|---|
| 1 | **`why` did not read a fetched transcript.** After `transcript X --fetch` it still said "transcript not here" and advised the same command again. It read only what this clone captured itself | It takes the clone's own copy as before. Without a whole one it looks where `transcript` looks. The answers for a session that is damaged, newer or not here are the same as before |
| 2 | **An error at a later step hid what earlier steps had to say.** With `--snapshot` of a state that the fetched ledger had just replaced, or with the lock busy at the second remote, the sentence "may still be in the store", the notes and Git's words were lost | They are said with every error |
| 3 | **"May still be in the store" was said when it was no longer true.** A removal that failed at one remote was reported, with status 2, although a later one had cleaned the store. When the next remote served the transcript, no later removal was tried, so the refused content did stay | The last removal decides. A removal that failed is tried again before a transcript is accepted from the next remote |
| 4 | **`--json` with status 2 had no `error` beside a printed transcript**, against ARCHITECTURE section 7.5. Without a transcript, `error` lacked the sentence about what is left and the one about an unfinished purge | `error` is there, once, with all of it |
| 5 | **A closed pipe turned status 2 into 0** (`transcript X --fetch \| head`), and the sentence about what is left was not printed. Section 7.5 forbids that | `print` ends quietly only when the status is 0. This holds for every command, because the rule is in one place |
| 6 | **Digits were looked up again after the fetch.** When the ledger that came had another session with the same eight digits, the command failed although it had the transcript | The session found at the start is kept |

One sentence changed too. With a store that cannot be written the command said "nothing was fetched" and then "what was fetched ... may still be in the store". It now says that the store could not be cleaned, and so what was fetched and is not kept may still be there.

## What changed

| File | Change |
|---|---|
| `crates/cli/src/why/search.rs` | `transcript` only: fault 1. Allowed by the architect for this pass |
| `crates/cli/src/transcript/bring.rs` | `Told` collects over all remotes what is to be said; it replaces `Brought`, which was made anew for each. The steps are the same but for the removal of fault 3. 402 lines, from 417 |
| `crates/cli/src/transcript/fetch.rs` | The questions are in `ask`; `fetch` adds what is left, at one place, to whatever came of them |
| `crates/cli/src/output.rs` | The page of a transcript gets the `error`; faults 4 and 5 |
| `crates/cli/tests/cli/transcript/undone.rs` (new), `why.rs`, `transcript.rs` | Seven tests and one. `world` is `pub` for `why.rs` |

`receive.rs`, `taken.rs`, `core` and `host` were not touched.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, Linux, after the last edit of code and tests)
- `cli`, filters `why::` and `transcript::`: 96 passed. Before the last two tests and the new sentence, also `outcome:: drain::readers log:: verify:: doctor:: fetch:: serve::`; the gate ran all of them on the last state.

| Test | Fault | Red |
|---|---|---|
| `a_transcript_that_came_from_a_remote_is_read` (`why.rs`) | 1 | with the old `search.rs`: "transcript not here". Its first run failed for a mistake in the test and proves nothing |
| `an_error_after_a_remote_was_asked_hides_nothing` | 2 | before the change; again with the error passed straight on |
| `what_was_removed_later_is_not_said_to_be_left` | 3 | before the change; again without the second removal |
| `what_is_left_is_said_beside_a_transcript` | 4, 5 | before the change (no `error`); again without the member, and with the old rule for a closed pipe |
| `what_is_left_is_in_the_error_without_a_transcript` | 4 | before the change |
| `digits_name_the_same_session_after_the_fetch` | 6 | before the change; again with the digits |
| `what_is_left_of_a_ledger_that_is_refused_is_said`, `a_purge_that_came_and_is_not_finished_is_said` | none, two holes in the tests | Two breaks were green at first: the result of the removal after a refused ledger thrown away, and unfinished purges not told. Each is red now |

Each break was made in one line, and the files were compared by SHA-256 after they were put back.

## Looked at and found right

- **Other readers of content.** Only `why` had the gap. `transcript`, `show`, `sessions`, `status` and the viewer look at what was fetched too. These read this clone's own content on purpose: `purge/here.rs`, `repair/captures.rs`, `sync/trees.rs`, `sync/there.rs`, `import/tree.rs`, `drain/view.rs`, `drain/look/facts.rs`, and `older` in `transcript.rs`.
- **All callers of `Seen`.** Only `ledger` and session refs exist, and a `Seen` from no look says nothing of either. An ordinary `fetch` takes the `purging/` file away (there is a test).
- **The steps against the model.** The extra removal of fault 3 is the model's removal at the end of a try, done once more. The model has no removal that fails.
- **By hand**, with the built binary in `mktemp -d` repositories. SHA-1 and the variables with Git 2.56.1 were tried with the binary from before this pass; everything else with the new one:
  - SHA-1 and SHA-256 with Git 2.56.1, SHA-256 with 2.34.8; protocols 0 and 2.
  - `transfer.fsckObjects`, `fetch.prune`, `tagOpt --tags`, `writeCommitGraph`; shallow, partial and `--reference` clones.
  - A remote's name with a dot, and addresses with quotes, spaces, `$`, `%41` and `ü`.
  - 16 `GIT_*` variables with both Gits. 12 change nothing with 2.34.8, and 11 with 2.56.1, where `GIT_QUARANTINE_PATH` makes the command fail. `GIT_NAMESPACE`, `GIT_PROTOCOL_FROM_USER=0` and `GIT_ALLOW_PROTOCOL=https` end with status 2 and a reason. `GIT_OBJECT_DIRECTORY` with a path that does not exist gives "is not in a Git repository", which is wrong; it comes from how every command finds its repository, so I left it.
  - Control bytes, C1, bidi and invalid UTF-8 in a remote's words: escaped on standard error, absent from `--json`.
  - Eight commands at once for two sessions: all status 0, two refs, nothing without a ref, no lock file of Git left.
  - A lock held for long: status 2 after 10 seconds, "another gitregister command is running".
  - `objects` or the store without write permission, and a full disk of 2 MiB: status 2, nothing of the transcript left, and the next run works.

## What stays open

- **"Run the command again" does not always help.** When one remote's transcript was refused, the store could not be cleaned, and another remote then served the transcript, a second run finds it here and removes nothing. No command exists that only cleans the store; a later purge does it. The sentence is true, its advice is not enough.
- `FORMATS` section 8 does not say that the document of a printed transcript can have `error`. Section 7.5 does for every command. One clause there would settle it.
- A damaged copy of this clone's own is never healed by `--fetch`: `transcript` says that it is damaged and asks nobody.
- When the ref or the remote's ledger moved before anything was fetched, the store is cleaned all the same. That is slow and harmless.
- On a full disk `error` says only that the commit could not be fetched. Git's "No space left on device" is on standard error.
- The end-to-end tests, the full gate, a real forge and macOS were not run in this pass. Of the end-to-end tests only `a_closed_pipe_ends_a_command_quietly` ran, because fault 5 is about it: it passes.

# Round 4: the fetch names the commit, a second look, and a tombstone that nobody asked about

- `transcript --fetch` names the commit by its ID and looks at the remote again after the fetch (D93 point 5).
- **New at the end of the round:** a tombstone of a session that the look did not ask for writes the file in `purging/`, as you decided. Both new tests were red before the code.
- **The breaks found four holes in the tests, and no fault in the product.** All 17 breaks, and three for the new point, are red now. Three of them were green at first, and a fourth missed the test that should have caught it.
- The gate, the filters, the whole generated runs and the hand trial ran on Linux, all after the merge with `main`.

## What changed

| File | Change |
|---|---|
| `crates/core/src/sync/transport/command.rs` | `What::FetchCommit { commit, is_alone }`: the source of a fetch is a full commit ID, without a negotiation tip |
| `crates/host/src/transport/fetch.rs` | `fetch_commit` and `has`. By an ID there is no question whether the commit was here before, and no look after a fetch that worked. The look after a failed fetch stays |
| `crates/cli/src/sync/receive.rs` | For a caller that has the lock: `Steps` (`begin`, `look`, `take`), `Looked`. **Moved**, for the join with `M4-7`: the start of `receive` (other name, link, letters) into `begin`, the look into `look`, the call of `locked` with what it remembers into `take`. `Done` and its `merge` are `pub`, `Stop` is exported. `locked`, `fetch`, `check_and_merge` and `merge` did not change |
| `crates/cli/src/transcript/bring.rs`, `judged.rs` (new) | The two looks, five tries, the removal at the end of a try; the checks and the words |
| `crates/core/src/sync/transport/listing.rs` | **New at the end:** `Seen` keeps what the look asked for. `Seen::lacks(name)` is true only for a ref that was asked for and is not there |
| `crates/cli/src/sync/taken.rs` | **New at the end:** the file is left out only when the look `lacks` the session's ref |
| `verification/models/README.md` | The rows of `OnDemand`, and one of `Purge`, name the tests |
| `crates/cli/tests/cli/transcript/*.rs`, `disturbed.rs`, `table.rs`; `crates/host/tests/transport/{main,fetch,answers}.rs`; `crates/core/tests/sync/transport/{commands,listing}.rs` | Tests |

`listing.rs` and `taken.rs` are not in the packet's list. Point 1 left the place to me, and this is where nobody can forget it: `Seen::read` gets the same list as `ls-remote`, and a `Seen` from no look says of every ref that it was not asked for.

**A correction after the merge:** `crates/cli/tests/cli/table.rs` did not compile, because its table of 30 commands was declared with 29. `main` had added `forge` and this branch `purge`.

**The hold.** Each try is one hold of the lock: the first look without it, then its ledger, the question for the tombstone, the fetch, the second look, its ledger if that moved, the checks, the ref, the removal. The model takes the first ledger outside the hold. One hold has fewer orders and no step that the model lacks.

**Connections**: 3 for a transcript that is fetched, 2 when only the code repository has it, 1 when the store has all of it; one more for a ledger that moved.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, Linux, after the last edit of code and tests)
- tests added at the end of the round: `a_tombstone_of_a_session_that_nobody_asked_about_is_remembered`, `only_a_look_that_asked_for_a_session_says_that_it_is_gone` (`purged.rs`), `a_transcript_without_an_entry_is_not_refused_while_the_ledger_moves` (`crossed.rs`), `a_ref_that_nobody_asked_for_is_not_missing` (`core`, `listing.rs`; written together with the code, so not seen red before it)
- tests of the round from before the pause: `every_order_of_a_remote_keeps_the_promises`, the four `nothing_stays_…`, `a_transcript_costs_the_connections_that_it_needs`, `a_ref_that_goes_away_after_the_look_brings_nothing`, `a_purge_between_any_two_connections_is_seen`, `a_tombstone_of_another_session_costs_a_try_and_not_the_transcript`, `a_ledger_that_moves_at_every_connection_costs_no_second_download`, `a_fetch_that_fails_leaves_nothing`, `a_fetch_by_id_brings_that_commit_or_fails`, `a_fetch_by_id_looks_only_when_it_failed`
- verification: no proof harness belongs to this packet

### The runs, all on Linux

| Run | Result |
|---|---|
| clippy for the workspace with tests | clean. It found seven faults of style in the tests of this round, corrected |
| `cli`: `transcript::` | 76 passed |
| `cli`: `fetch:: sync:: purge:: table:: counting::` | 284 passed |
| `register-host --test transport` | 89 passed |
| `register-core --test sync` | 198 passed |
| The four `nothing_stays_…` and `every_order…` with `GITREGISTER_TESTS=whole` | passed: four times 128 orders, and 600 generated runs, of which 211 kept, 129 purged, 99 killed, 70 no such ref, 48 failed, 43 refused |

In my first runs two tests failed because this container runs as root, which passes over file modes: `a_store_that_cannot_be_written_is_named` (`host`) and `a_store_that_cannot_be_written_is_a_fault_of_this_clone` (`cli`). They pass without that right, and I did not change them.

### Breaks

`docs/plan/kit/m45a/mutate.py` in a scratch copy with this machine's paths. Each file was restored and compared by SHA-256. Breaks 2, 3 and 4 ran on macOS before the pause (6, 6 and 3 tests red) and not again here. Break 1 of the script has no command and never ran; 2 and 3 are its two halves.

| Break | Went red |
|---|---|
| 5, no question for the purge after the second look | **Green at first.** Now `a_purge_between_any_two_connections_is_seen` |
| 6, the ledger of before judges | 3, among them `an_entry_that_comes_between_two_looks_is_seen` |
| 7, the store is not asked again after a taken ledger | `a_tombstone_of_another_session_…`, `every_order…` |
| 8, nothing is removed | 20 |
| 9, nothing is removed when the ref left another state | 3, and `nothing_stays_beside_a_kept_state` only after a change |
| 10, nothing is removed when the ledger was not taken | **Green at first.** Now `a_fetch_that_fails_leaves_nothing` |
| 11, no question for the purge before the fetch | `a_purge_between_the_look_and_the_fetch_holds` |
| 12, a failed fetch ends the remote | 3 |
| 13 and 14, the fetch names the ref | 8 of the command, 2 of `host` |
| 15, a part among the code is not fetched alone | 2 of `host` |
| 16, what the store has whole is fetched | 3 |
| 17, tries without an end | `a_state_that_moves_after_every_look_is_given_up` |
| 18, refused at the first look | **Green at first.** Now `a_transcript_without_an_entry_is_not_refused_while_the_ledger_moves` |
| 19, a ref that nobody asked about counts as gone | both new tests |
| 20, the look says that it asked about everything | both new tests |
| 21, every tombstone writes a file | `only_a_look_that_asked_…`, `a_clone_with_nothing_of_the_session_writes_no_file` |

What the four holes were:
- **5**: without the question the removal for the tombstone takes the commit away all the same, and the next try says "purged". It costs one connection, and after a fifth try the wrong sentence. The test counts the connections now.
- **9**: the fast sample had no run in which the new state simply stays. It has one now.
- **10**: only the whole set of runs reached a ledger whose own fetch brings something else. There is a direct case for each look now.
- **18**: the generated runs took "refused" for right also when the ledger had moved between the two looks. They ask now that two looks in a row saw the same, and the case has a test of its own.

### Hand trial

The built binary with Git 2.56.1 and 2.34.8, made-up content, bare remotes under `mktemp -d`; once with SHA-1 and once with SHA-256 repositories. The outputs of both Gits agree apart from hashes, times and paths (compared for SHA-1; for SHA-256 I read the messages, the status 2 and the counts). Points 1 to 7 of the Acceptance; of point 4 only a ref that leads to no session tree, the other falsified trees have tests.

```
ben  $ transcript my-agent:run-7           -> status 2, names origin and --fetch
ben  $ transcript my-agent:run-7 --fetch   -> the session, status 0; the files of the code repository are unchanged
ben  $ sync second (level all)             -> held back, not here: 1 transcript; the remote has no session ref
carl $ … --fetch (first remote away)       -> the session, status 0, "backup: unreachable: …"
a shallow and a partial clone              -> the session, status 0
dora $ … --fetch (the ref leads to a branch's commit) -> origin: refused (not a session), status 2
dora $ … --fetch (the ref is gone)         -> origin: no such ref, status 2
```

The new point, where Dora never heard of `run-9`, Anna purged it, and a hook of the remote refused to delete its ref:

```
dora $ transcript my-agent:run-7 --fetch   -> status 0, nothing on standard error; state/purging has 1 file
dora $ fetch                               -> status 0; still 1 file
dora $ status                              -> deletions  1 session not deleted on every remote yet
dora $ sync (hook gone, level all)         -> deletion of my-agent:run-9: done; 0 files, the ref is gone on the remote
```

After Anna's purge of `run-7` and Ben's `sync`, `--fetch` says "was purged at" and the store has no ref of it. In every clone `git fsck --unreachable --no-reflogs` of the store named nothing.

## Existing expectations that changed

| Test | Change and reason |
|---|---|
| `fetched.rs`: `a_remote_that_knows_the_session_is_asked_and_no_other` | Two looks and not one: the second follows the fetch. Both have to be at `origin` |
| `crossed.rs`: `a_state_that_moves_on_is_not_judged_by_the_look_at_the_old_one` | When the ref moves after the look, the answer is now "has only an older state", and the next run gives the new one: the store has the old state whole, so there is no fetch and no second look (packet point 2) |
| `crossed.rs`: `a_state_that_moves_after_every_look_is_given_up` | The look now sees the new state and the others the old one. A look at the old one, which the store has, ends the command at once |
| `crossed.rs`: `a_state_that_was_there_for_a_moment_leaves_nothing` | It also expects one connection, for the same reason. The case itself is now in `nothing_stays_…` |
| `steps.rs`: `an_honest_transcript_is_neither_refused_nor_sent_on` | Still two looks, counted at `origin` alone, because the other remote can be asked before |
| `purged.rs`: `a_purge_between_the_look_and_the_fetch_holds`; `refused.rs`: `a_remote_whose_ledger_is_refused_is_passed_over`; `said.rs`: `at_each_request_the_lock_has_to_be_held` | They look for a fetch by the commit and not by the ref's name. With the name they would have passed whatever happened |
| `core`, `listing.rs`: `a_look_tells_the_ledger_the_sessions_and_the_heads`, `a_line_that_is_not_whole_is_nothing` | They compared an answer without anything in it with `Seen::default()`. A look that found nothing is no longer the same as no look, so they compare with the empty answer to the same question |

## Not done / known gaps

- (Done in the third pass: `a_merge_that_was_cut_since_the_look_is_ended_in_the_hold` and its code.)
- D93 point 7: what a remote sends beside the commit that was asked for can stay.
- `scrub` is not covered by this text.
- A second `transcript --fetch` of the same session at the same time (M7-5 item 121). (The second pass tried eight at once by hand; there is no test.)
- Only a local path and `file://` were tried, no forge (M7-5 item 122).
- With protocol 0, a ref that is away at the fetch and back at the look after it gives "could not fetch … although it is there", also when a tombstone came meanwhile. Nothing is kept. Packet point 4 asks for the ref alone there.
- The tests leave out, as not this command's, objects of a newer ledger that came with a fetch of the ledger by its name.
- A part of round 4's product code was written before its tests. On macOS the code of round 3 failed 14 of 73 tests of `transcript::`; the host and core tests of the new form cannot compile with it, so nobody saw them red. The breaks make up for that.
- Not run: the full gate, the end-to-end tests, the larger models, `nix build`, macOS after the last edit.

## Needs a decision

None.

## For the architect

**ARCHITECTURE §5.6**, "A clone that a tombstone reaches". The sentence "A clone needs no file when …" ends with "and the look that brought the tombstone saw no ref of the session on that remote." In its place:

> …, and the look that brought the tombstone asked for the session's ref on that remote and saw none. A look that did not ask for it proves nothing: the first and the second look of `transcript --fetch` (§5.5) ask for one session, so the tombstone of every other session that comes with one of them writes the file as if its ref had been seen, and the next `fetch` or `sync` looks there and takes the file away when nothing is left to do.

**What this costs.** `fetch` and `sync` look at the remote once for each file (`removal::look`, `removal::finish`). So N purges that arrive with a `transcript --fetch` mean N more looks in the next `fetch`, once. Usually these are the purges since the last `fetch`. A clone that sets `register.<remote>.fetch` by hand and starts with `transcript --fetch` has all that there ever were. I read this in the code and did not measure it.

## Out-of-scope observations

- `crates/host/tests/transport/fetch.rs` (503 lines), `answers.rs` (522) and `schedules.rs` (479) are longer than the usual 400 lines; `bring.rs` has 417.
- `docs/plan/kit/m45a/mutate.py`: break 1 has no command.

# Round 3: the second audit, D93 points 5 to 7

- **Point 5 is stopped, as the packet says for this case: it needs a decision.** In the form that the transport uses, neither Git says which commit it fetched. With `-v -v` both say it. I tried that form in the copy: all 256 of the auditor's schedules then leave nothing. The change is ready as a patch and is **not** in the tree.
- **Point 6 is done**, for `fetch`, `sync` and `transcript --fetch` in one function.
- The known gaps are listed below. The rebase has not begun.

`scripts/gate fast` on Linux: `RESULT: PASS`, on the final tree; the checksums of all 52 changed files are the same after it.

## What changed

| File | Change |
|---|---|
| `crates/cli/src/sync/receive.rs` | A sentence about a remote's ledger says `one of its files` where it had the file's name, for a file that breaks a rule and for one that a commit changed or removed. The commit ID and the fault stay. The file `format` keeps its name, which is gitregister's own. |
| `crates/cli/tests/cli/transcript/said.rs` | New test, below. |
| `crates/cli/tests/cli/fetch/refused.rs` | Two tests expected the name, and now expect that it is absent. |

**Existing expectations that changed** (D93 point 6): `a_ledger_that_breaks_a_rule_is_invalid` (six of its nine cases named a path) and `every_commit_since_the_accepted_one_is_looked_at`, both in `fetch/refused.rs`. No test of `sync` expected a name.

What a person loses: the message no longer says which file is wrong. `verify` still names the files of this clone's own ledger.

## Point 5: what Git says of the commit that it fetched

Tried by hand with Git 2.56.1 and 2.34.8 between temporary repositories, with the options and variables of the transport:

| Form | 2.56.1 | 2.34.8 |
|---|---|---|
| The transport's | nothing | nothing |
| With `-v -v` | `want <ID> (<ref>)` on standard error | the same |
| With `--porcelain` | nothing, because no ref is written | unknown option |
| `fetch … -- <remote> <ID>` in place of the ref | brings that commit or fails | the same |

`FETCH_HEAD` and a ref to write to are ruled out by the specification.

**The form that is needed:** the same command with `-v -v`. Rule: when Git asked for another commit than the one of the look, the answer is `Moved`. When it asked for nothing, all was here already and nothing came, so the look after it decides, as now.

**The patch** is `/Users/tomas/experiments/gitregister/.work/_scratch/m45a/r3/verbose-form.patch`. It applies to the copy as it is. It has:

- `-v -v` in `crates/core/src/sync/transport/command.rs`, which is outside the packet's files;
- the comparison in `crates/host/src/transport/fetch.rs`, for a session's ref only;
- `bring.rs` without `still_here`. A repeated `--fetch` of the older state then runs no `git gc` any more, which was a known gap of round 2;
- the auditor's schedules as four tests (`transcript/schedules.rs`): a sample in the fast gate, all 256 with `GITREGISTER_TESTS=whole`;
- three adapted tests: `commands.rs` (the exact form), `crossed.rs` (a try that finds another state makes two connections and not three), and `what_is_no_commit_is_never_whole` (a look that names a tree while the ref has a commit is `Moved`).

**What I ran with it, on macOS:**

- All 256 schedules on today's code: 15 leave objects, the same 15 as in the audit (4 own, 4 without a state, 7 among the code). With the form: none.
- `fetch::`, `transcript::`, `sync::`, `purge::`: 324 passed, and the two of `crossed.rs` that count connections failed; they pass adapted. All of `register-host --test transport`: 86 passed, and the one named above failed; it passes adapted. `register-core --test sync transport`: 46 passed.
- Not done with it: Linux, the gate, breaks.

**Two things to know before you decide**

- When Git fails after it asked, its `want` line can be among the words that are shown to the person. No test showed it, and I did not try that case. The patch does not filter it.
- A remote reached by a program (ssh) can write to the same standard error. A false `want` line can only make a try count as moved. Git's own line is found also when other text stands before it.

## Evidence

- gate: `RESULT: PASS` (`scripts/remote -- scripts/gate fast`, Linux)
- tests added: `a_name_that_the_remote_chose_is_in_no_message` (three ledgers, three commands, text and `--json`). Seen red before the code, as were the two changed ones.
- mutation check: three breaks in `receive.rs`, all red, restored and compared by SHA-256: the name of a changed file is told; the name of a file that breaks a rule is told; `format` loses its name. A fourth was green and showed that a branch of mine was needless: an object of another kind is named by its ID only. I took the branch out.
- verification: no proof harness belongs to this packet

**What ran where**

- **macOS**: the filters `transcript::said`, `fetch::refused`, `serve::endpoints`, `sync::history`, `verify::` on the final code (54 passed); clippy for the workspace; the breaks; and the runs with the patch above.
- **Linux**: `scripts/gate fast` twice on the same code. The first ended with `RESULT: FAIL`: the disk of the build machine was full (`No space left on device` twice in the log) and ten tests of `drain` and `counting` failed. Those ten pass on macOS, and the second run, with 30 GB free, passed whole.
- **Not at all**: the full gate, the end-to-end tests, the larger models, `nix build`, a real network remote, a new hand trial of the command.

**The guard hook refused one command**: my second script for trying `-v -v` had a `git push` between temporary repositories in it. I did not reword it, and used the tests of the project instead. The first script, whose results are in the table, also pushed between temporary repositories and was let through. For a moment the experiment was in the tree without a backup, because my copy command had failed. I restored the files from the index, and their checksums are those of round 2.

## Not done / known gaps

- **D93 point 5**, both ways of finding 1: see above. Until then 15 of the 256 schedules leave objects. Nothing false is printed or kept.
- Extra objects in a pack stay without a ref until the next removal (accepted, D93 point 7).
- A ledger's commit that is away and back leaves objects, and so do session refs that moved under a `sync` (M7-5 item 114).
- A removal beside a `sync` that is sending can end that `sync` with a false reason; the next one is right (M7-5 item 115).
- The rebase onto the purge, and the table of a `--fetch` at every call of another command after it.
- The sentence of `MergeError::Conflict` still has a path. It is one that this clone's own ledger has too, and `core` says that it cannot happen to two ledgers that were read. I left it.

## Needs a decision

**May the fetch of the transport get `-v -v`?** ARCHITECTURE section 7.1 fixes the form, and `command.rs` is not in my list. My recommendation is yes, with the patch. If you agree I need the sentence in 7.1 and that file, and I would add breaks and a test for a connection that ends after the request.

The other way is to fetch the commit by its ID. It needs no reading of Git's words. With protocol 2, though, a remote gives a commit that no ref has any more: a session that somebody purged there between the look and the fetch would come all the same. So I advise against it.

## Out-of-scope observations

**M7-5 item 116, the pushes that stay behind.** I saw their other halves still running, and touched none: `git-receive-pack` 40152, 54825, 57060 and 66976, all with parent 1, each with a hook `update` of a session's ref under it.

- 66976 is from `purge::senders::two_senders_and_a_purge_do_not_lose_the_remote`: its directory has `at-work-1`, `at-work-2`, `go-1` and no `go-2`, and its hook is the one of that test. It waits for `go-2` with a loop that has no end.
- The other three have lost their directories, so I cannot name their test. The hook waits at the same place, a session's ref that is new on the remote. `sync_crossed_by` in `purge/traces.rs` has the same kind of loop.
- When a test ends early, nobody writes the file that the hook waits for. `sync/answers.rs` (`a_store_that_is_taken_after_a_push_is_said_as_it_is`) has such a loop too. Tests of `host` stop theirs after a number of rounds.

# Round 2: the audit's findings and D93

All six points are done. `scripts/gate fast` on Linux: `RESULT: PASS`, on the finished tree; the checksums of all 50 changed files are the same after it.

- **`fetch` and `sync` had the same fault for a ledger's commit.** It is fixed in the same function, with tests at both levels.
- **I found a second way to finding 1 and closed it**: the ref can move for the fetch alone and be back at the look after it. No look can see that, so the command now also removes what no ref leads to whenever the commit was here before the fetch.
- **My change broke one existing test of `sync`**, and the first gate run showed it. Which connection the test cuts has changed; what it expects has not.

## What changed

| Point | What the code does now |
|---|---|
| 1. Git brought another commit | `Transport::fetch` asks beforehand whether the store has the commit. When it had it, or when the commit was filled in from the code repository or came with the last fetch, one more `ls-remote` decides: `Whole`, `Moved` or `Missing`. A commit that came fresh costs no extra connection. `bring.rs` removes what no ref leads to also when the kept ref was replaced and when the commit was here before. |
| 2. Git's words | `Answer` has a field `git`. Its lines go to standard error after the messages, as `  Git: <line>`, cut with `cut_words`. The sentence and `error` have the remote's name and gitregister's words. Words that are held back stay out, and the sentence says so. |
| 3. A listing without an end | `OutputTooLarge` while the fetched tree is listed or read is `refused (over a limit)`, and the next remote is asked. |
| 4. No locks | Asked once before any remote, and again at the hold of the fetch. Status 2, no fetch, `error` says why, `transcript.state` as usual. `help transcript` has a sentence. |
| 5. Models | `steps.rs` has a new step: the tree is on the remote before its entry. Refusing at the first look now turns it red. Two rows of `verification/models/README.md` are corrected. |
| 6. Report | The false sentence under decision 1 is gone. |

Files: `crates/host/src/transport/fetch.rs`; `crates/cli/src/{output,table}.rs`, `crates/cli/src/transcript/{bring,fetch,missing}.rs`; `verification/models/README.md`; the tests below. **Outside the lists**: one line each in `crates/cli/src/repair/show.rs` and `verify/show.rs` (`git: Vec::new()`, because `Answer` has a new field), `crates/cli/tests/cli/disturbed.rs` (locks that are missing from a given request on), and `crates/cli/tests/cli/sync/dry.rs`. The help sentence is in `table.rs`, where that page's text is; `help.rs` did not change. `scripts/remote` in the diff is yours.

**Existing expectations that changed**

| Test | Change | Why |
|---|---|---|
| `sync::dry::a_dry_run_remembers_no_connection_that_was_cut` | The real run cuts connection 4 and not 3. New: the ledger is `merged` there. The old expectations stand. | The dry run leaves the ledger's commit in the store, so the run looks once more. With 3 the cut hit that look, which is `unreachable` and is not remembered. |
| `crates/host/tests/transport/answers.rs` (7 tests), `unwritten.rs` (1) | The made-up machine expects one `cat-file` before the fetch; two tests also expect the look before `Whole`. | The new question and the new look. |
| `fetched.rs`, `the_next_remote_is_asked_when_one_cannot_be_reached`; the helper `says` in `world.rs` | They count gitregister's own lines, and Git's apart. | Point 2. Both are from round 1. |
| `refused.rs`, `a_scrubbed_snapshot_does_not_come_back` | The store is emptied before its last part. | The new removal hid the scrub rule, so its break went green. It is red again. |

## Evidence

### Tests

12 new ones. "Red" means that I saw it fail before the code.

| Point | Tests | Red before |
|---|---|---|
| 1, transport, session and ledger | `a_commit_that_was_here_before_is_not_taken_for_what_came`; `a_commit_that_was_here_is_looked_for_again` | first yes; second written with the code |
| 1, command, old state as kept ref and as own ref | `a_state_that_moves_on_is_not_judged_by_the_look_at_the_old_one` (at each request for the lock, both Gits), `a_state_that_moves_after_every_look_is_given_up` | yes; the second was rewritten after the code, and its break turns it red |
| 1, back at the next look | `a_state_that_was_there_for_a_moment_leaves_nothing` | yes |
| 1, ledger, for `fetch` and `sync` | `a_ledger_that_moves_on_is_not_taken_as_it_was_before` | yes |
| 2 | `what_git_says_is_not_in_the_error` (a path), `what_a_remote_says_is_cut`; `an_address_with_a_password_is_in_no_message` | yes, yes; the last passed before too, a guard |
| 3 | `a_tree_whose_listing_has_no_end_is_refused` | yes |
| 4 | `without_locks_nothing_is_fetched`, `at_each_request_the_lock_has_to_be_held` | yes, both |

After each case of point 1, `git fsck --unreachable --no-reflogs` of the store names nothing. The CLI tests are in `transcript/crossed.rs`, `said.rs` and `refused.rs`.

### Breaks

17 in all: 14 new ones, and three of round 1 again because their code changed. All are red, each file was restored and compared by SHA-256. One (no last removal for a scrubbed session) was green at first; the table above says what I did. The breaks ran before the change to `dry.rs`; no product file changed after them.

| Break | Went red |
|---|---|
| Refused at the first look | `an_entry_that_comes_between_two_looks_is_seen`, `an_honest_transcript_is_neither_refused_nor_sent_on` |
| No look when the commit was here (host; command) | both host tests; three of `crossed.rs` |
| No look when it was filled in; after the last fetch | `a_gap_that_is_filled_…` and one more; `the_last_fetch_…` |
| A look after every fetch | `after_a_tip_only_what_is_new_is_gone_through` |
| Nothing removed: ref replaced; commit was here | one of `crossed.rs` each |
| `OutputTooLarge` ends the command | the test of point 3 |
| No question about locks: before the remotes; at the fetch | one test of point 4 each |
| Git's words: in the sentence; not cut; lost at the fetch; lost at the look | the tests of point 2 |
| Nothing removed after a refusal; no last removal for a scrubbed session | 10 of `refused.rs`; `a_scrubbed_snapshot_…` |

### Hand trial, Git 2.56.1 and 2.34.8

Built binary, made-up content. The outputs of both agree apart from hashes, times and paths. After an older own state was followed by `--fetch`, `fsck --unreachable` named nothing. The remote moved away:

```
ben $ git register transcript my-agent:other --fetch
gitregister: my-agent:other was never captured here, and no remote gave it. origin: unreachable: There is no Git repository at the address of the remote. Check it with `git remote -v`. 'git register import <file>' records it from the file of the session.
  Git: fatal: '/private/var/.../remote.git' does not appear to be a git repository
  Git: fatal: Could not read from remote repository.
  ...
  [status 2]
      --json: "error" has the first sentence only; the Git: lines are on standard error
```

The file system without locks was not tried by hand, only with the tests' machine.

### What ran where

- **Linux**: `scripts/gate fast` twice. The first run failed in one of 1163 CLI tests, the one in `dry.rs` above. The second, on the finished tree, passed whole.
- **macOS**: all of `register-host --test transport`; the CLI filters `transcript::`, `table::`, `counting::`, `sync::`, `fetch::` (all pass; the last whole run of `sync::` and `fetch::` had 203 passed and the one in `dry.rs` failed, which passed after its correction); clippy; the breaks; the trial.
- **The full disk (16:25 to 16:40)**: no run was repeated for it. My last local results are from before 16:25:27, no file of the tree was written in the window, and the second gate ran on Linux. The two files that I wrote then, the draft of this report and the gate's log, are whole.
- **Not at all**: the full gate, the end-to-end tests, the larger models, `nix build`, a real network remote.

## Not done / known gaps

- **A hostile remote can still leave objects.** It can send a commit that contains the one asked for, or extra objects in the pack. Git does not say what it brought. Only a removal after every fetch would close it.
- **The removal packs the store (`git gc`).** It now also runs when somebody repeats `--fetch` while the remote still has only the older state that is here. I did not measure it on a large store.
- **A ledger that has grown while its commit came fresh** stays `Whole`, as before: the newer commit contains it, and an existing test fixes that. For a ledger, a ref that is away and back leaves the objects without a ref, because `fetch` and `sync` remove nothing. The same is left for a session whose commit only the code repository had (somebody fetched the refs by hand) when the ref is away and back.
- `crates/host/tests/transport/answers.rs` has 458 lines, over the guide of about 400.

## Needs a decision

None new. The two of round 1 are decided.

## Out-of-scope observations

- `sync` removes nothing when a session's ref moved after its look (`crates/cli/src/sync/there.rs`, `Ended::Moved`), so what Git brought stays without a ref.
- The same file does not take `OutputTooLarge` for the remote's fault, so I expect the tree of finding 3 to end a `sync`. Read, not tried.
- With several remotes that fail, the `Git:` lines do not say which remote they are from.

# Round 1, as reported then

`transcript <session> --fetch` gets one session from a remote, checks it against the local ledger, keeps it under the remote's name and prints it. The state `older` is in `show`, `sessions`, `status`, `transcript` and the viewer. The fast gate passes on Linux.

Three things to know first:

- **The scrub file of D77 (item 5 of the packet's "After the model of sharing") is half built.** The last removal runs in the hold of the lock. The `here` note in the session's file is not written, because nothing outside `crates/core/src/sync/purge.rs` can build it. See decision 1.
- **`purge::given_up::a_remote_can_be_given_up_by_name` can fail when the machine is busy.** It failed in one of my Linux runs. It is a test of M4-4a, and the cause looks like a race that `main.rs` already describes; see the observations.
- **Expectations of existing tests changed** in `status.rs`, `counting.rs` and, by your instruction, `table.rs`. They are listed below.

## What changed

Everything is in the copy `/Users/tomas/experiments/gitregister/.work/m45a`.

How it works: the clone is looked at first. Remotes are asked only with `--fetch` and only when the clone lacks something. Those whose ledger names the session come first, then the others. For each: one `ls-remote`, `receive` for the ledger, the fetch, then in one hold of the lock the question for a tombstone, the check, the ref, and the removal of what was refused. A snapshot without an entry gets a second look at the ledger. After each remote the clone is looked at again.

New product files:

- `crates/core/src/sync/demand.rs` (pure): the order of the remotes, the judgment by the ledger, the rule of the second look, which state is `older`.
- `crates/cli/src/transcript/fetch.rs`, `bring.rs`, `page.rs`: the loop over the remotes; one remote; the page (moved out of `transcript.rs`).
- `crates/host/src/store_io/shown.rs`: reads a snapshot from the clone's own ref or from a remote's.

Changed inside the lists: `crates/cli/src/{transcript,content,view,table,output,help}.rs`, `transcript/missing.rs`, `status/{recorded,show}.rs`, `crates/host/src/store_io/{session,held,error,mod}.rs`, `crates/render/src/{shown.rs,html/viewer/session.rs}`, `verification/models/README.md` (three rows name their tests).

**Member names for FORMATS section 8**

| Document | Member |
|---|---|
| `show`, `sessions` | `transcript.state: "older"`, with `transcript.olderSnapshot`. `snapshot` stays the current one. |
| `status` | `recorded.sessionsWithOlderTranscript`. Present when it is known, also as 0; absent when the store never stood still. These sessions also count in `sessionsWithoutTranscript`. |
| `transcript` | An older state starts with `"current":false,"snapshot":"<id>"`. A current one has neither key. |
| `transcript`, refused or not found | What each remote answered is in the text of `error` only, for example `origin: refused (wrong transcript).` |

The closed list of reasons: `newer format`, `over a limit`, `not a session`, `wrong manifest`, `wrong transcript`, `not in the ledger`, `scrubbed`.

**Files changed outside the packet's lists**

| File | Why |
|---|---|
| `crates/core/src/sync/mod.rs` | One line that declares `demand`. |
| `crates/cli/src/lib.rs` | One line that hands `--fetch` on. |
| `crates/cli/src/serve/session.rs`, `serve/api.rs` | View code for `older`, and a fetched transcript is readable in the viewer. The viewer asks and names no remote. |
| `crates/cli/src/repair/show.rs`, `verify/show.rs` | One line each: `warning: None`, because `Answer` has a new field. The line about an older state is printed before the transcript. |
| `crates/core/tests/sync.rs`, `crates/render/tests/viewer/summary.rs` | Declares the new test file; one more case for `older`. |
| `crates/cli/tests/cli/serve.rs` | Four test helpers are `pub` now. |
| `crates/cli/tests/cli/status.rs`, `counting.rs` | See the next table. |

**Existing expectations that changed**

| Test file | Change | Why |
|---|---|---|
| `status.rs` | The exact document has `"sessionsWithOlderTranscript":0`. | The new member. |
| `counting.rs`, the numbers of the document | The same member. | The new member. |
| `counting.rs`, `a_large_ledger_is_not_opened` and `a_git_that_fails_is_an_error_and_not_a_count` | The one `for-each-ref` for the sessions names the ledger, the remotes' refs and `refs/register/tmp` too. | A fetched transcript counts as here. The number and order of Git processes is the same. |
| `counting.rs`, one pattern | `Recorded::Opened { .. }` ignores the new field. | It did not compile otherwise. |
| `help.rs` with its test, `table.rs` (`"purge"` in the tier "Sharing") | The two faults of the join that you asked me to correct by hand. | Your message. |

## Evidence

- gate: `RESULT: PASS` (`scripts/remote -- scripts/gate fast`, Linux, on the finished tree; the checksums of all 41 changed files are the same after it)
- tests added: 40 in `crates/cli/tests/cli/transcript/`, 9 in `crates/core/tests/sync/demand.rs`, one case in render
- mutation check: 14 breaks, all red, each file restored and compared by SHA-256 (below). They ran before the last change to the viewer (`transcript.rs`, `serve/api.rs`); the four broken files are the same since
- verification: no proof harness belongs to this packet

### Acceptance

"Red" means that I saw the test fail before the command existed. All are in `crates/cli/tests/cli/transcript/`.

| Point | Tests | Red before |
|---|---|---|
| 1 | `a_transcript_is_fetched_when_somebody_asks_for_it` | yes |
| 2 | `a_fetched_transcript_is_kept_under_the_name_of_its_remote` | yes |
| 3 | `a_fetched_transcript_is_not_sent_on` | yes |
| 4 | `a_transcript_with_other_bytes_is_refused`, `a_manifest_under_another_id_is_refused`, `a_snapshot_without_an_entry_is_refused_after_a_second_look`, `a_tree_with_too_many_files_is_refused`, `a_tree_of_a_newer_format_is_refused`; and `a_transcript_that_is_newer_than_the_ledger_is_not_refused` | yes, each |
| 5 | `a_purged_session_is_not_asked_for`, `a_fetched_transcript_goes_with_the_tombstone` | yes, both |
| 6 | `the_next_remote_is_asked_when_one_cannot_be_reached` | yes |
| 7 | `a_shallow_and_a_partial_clone_read_a_transcript_too` (both Gits) | yes |
| 8 | the gate, the breaks and the hand trial in this report | |

Not seen failing before the code existed:

- the nine tests of `demand.rs`, which I wrote together with the code. Four of the breaks below are in `demand.rs`; three of them turn these tests red, and the scrubbed one a test of the command;
- `a_fetch_that_was_killed_is_made_again`: it passed for a wrong reason in the red run, and now first asserts that the fetch works and makes more than 20 calls;
- `what_was_scrubbed_or_asked_for_is_not_replaced_by_an_older_state`, a guard that also holds without the feature;
- `a_purge_after_a_fetch_that_was_killed_leaves_nothing`: without the command it looped without end, and I stopped it. The loop is bounded now;
- written later: `a_session_that_the_ledger_does_not_name_yet_is_asked_for`, `a_damaged_copy_does_not_hide_a_whole_one`, `the_page_of_the_viewer_says_older`, `the_line_about_an_older_state_comes_first`, the case in render.

### The promises of the models

| Promise | Tests | Break | Went red |
|---|---|---|---|
| `Purge.PurgedStaysAway` | `a_purge_between_the_look_and_the_fetch_holds`, `a_purge_after_a_fetch_that_was_killed_leaves_nothing` | No question for the tombstone in the hold; and separately, the fetch before the question | The first test, for both breaks. The second test did not go red for either. |
| `Sharing.NoHonestTranscriptIsRefused` | `no_honest_transcript_is_refused` (generated, pure), `a_transcript_that_is_newer_than_the_ledger_is_not_refused`, `an_entry_that_comes_between_two_looks_is_seen`, `an_honest_transcript_is_neither_refused_nor_sent_on` (generated steps) | Refused at the first look, in the pure rule and in the command | Pure rule: `no_honest_transcript_is_refused`, `a_second_look_decides`. Command: `an_entry_that_comes_between_two_looks_is_seen`. |
| `Sharing.OnlyOwnTranscriptsAreSent` | `a_fetched_transcript_is_not_sent_on`, `an_honest_transcript_is_neither_refused_nor_sent_on` | `sync` also reads the refs kept of remotes (`sync/there.rs`, restored) | Both |

### The other breaks

| Break | Went red |
|---|---|
| Nothing is removed after a refusal | 9 tests of `refused.rs` |
| The judgment by the ledger is skipped | `a_snapshot_without_an_entry_…` |
| Transcripts are not read in the check | 3, among them `a_transcript_with_other_bytes_is_refused` |
| The user's size limit is ignored | `a_transcript_over_the_limit_of_the_user_is_refused` |
| A scrubbed snapshot passes | `a_scrubbed_snapshot_does_not_come_back` |
| No last removal for a scrubbed session | the same test |
| `older` although the current state is here | 2 tests of `demand.rs` |
| Lists look at the own ref only | 3 tests |
| The remotes are not put in order | `a_remote_that_knows_the_session_is_asked_first` |

Two tests were too weak at first, and I made them stronger. `no_honest_transcript_is_refused` did not go red for its break: the generated remote moved too seldom. It now asserts that more than 100 looks met a tree that the ledger did not describe yet. The break "no last removal" was green until `a_scrubbed_snapshot_does_not_come_back` got a part of its own for it.

### Hand trial

The built binary of the copy with Git 2.56.1 and 2.34.8, `env -i`, made-up content, a local bare remote under `mktemp -d`. Both Gits gave the same output apart from hashes, times and the disk size.

```
ben $ git register transcript my-agent:run-7
gitregister: the transcript of my-agent:run-7 is not here: this clone does not have it. The ledger of origin names it, and 'git register transcript my-agent:run-7 --fetch' asks for it there. 'git register import <file>' records it from the file of the session.
  [status 2]
ben $ git register transcript my-agent:run-7 --fetch
Please parse the header of the file.
  ... (the whole session)                                                      [status 0]
ben $ git register show HEAD            -> transcript  here, with the first prompt
refs of the store: ledger, remotes/origin/ledger, remotes/origin/sessions/74/740dc3a9...   (no own session ref)
```

Then Ben's clone gets the first state as its own ref (planted with `git fetch` between the stores, because a second `import` gives a diverged session and not an older one), and Anna goes on and syncs:

```
ben $ git register sessions
my-agent:run-7  My-Agent m-1  2026-09-29 17:46 UTC  4 steps  1 commit  older
ben $ git register status               -> recorded      1 session, 1 without its current transcript here (1 has an older state)
ben $ git register transcript my-agent:run-7 --kind response
gitregister: this is an older state of my-agent:run-7, and the current one is not here: 'git register transcript my-agent:run-7 --fetch' asks for it.
  ... (the older state)                                                        [status 0]
      --json starts with {"current":false,"snapshot":"fd648b94...
ben $ git register transcript my-agent:run-7 --fetch --kind response
  ... (4 steps, both responses)                                                [status 0]
ben $ git register transcript my-agent:other --fetch      (the remote is away)
gitregister: my-agent:other was never captured here, and no remote gave it. origin: unreachable: There is no Git repository at the address of the remote. ...
  [status 2]
```

After Anna's `purge` and Ben's `sync` ("removed here: 1 transcript, purged or scrubbed by others"):

```
ben $ git register transcript my-agent:run-7 --fetch
gitregister: my-agent:run-7 was purged at 2026-12-27 11:52 UTC: its transcript was deleted and is never recorded again. 'git register sessions' lists what is recorded.
  [status 2]
```

The script and both outputs are `trial.sh`, `trial-new.txt` and `trial-old.txt` in `/Users/tomas/experiments/gitregister/.work/_scratch/m45a/`, with the breaks in `mutate.py` and `mutations.txt`. The file has the first run of 13 breaks; the repeat of the pure rule and the break "no last removal" ran after it and are only in this report.

### What ran where

- **Linux** (`scripts/remote`): `scripts/gate fast` three times. The first failed because a test of mine did not compile yet. The second failed in five tests of the CLI: two exact Git calls in `counting.rs`; `serve::still::nothing_is_written`, a real fault of mine (the viewer read the settings of the remotes; it does not now); and the two tests under "Out-of-scope observations". The third, on the finished tree, passed whole.
- **macOS**: the filters `transcript::`, `status::`, `counting::`, `serve::`, `sessions::`, `show::`, `table::`, `partial::` of the CLI (166 passed), all of `register-render`, `demand` of `register-core` (9 passed), clippy for the workspace, the breaks, the hand trial.
- **Not at all**: the full gate, the end-to-end tests, the larger model configurations, `nix build`. The whole suite did not run on macOS.

## Not done / known gaps

- The `here` note for a scrubbed session (decision 1).
- I rely on the result of the removal routine: `Bringing::remove` in `bring.rs` calls `remove_unreferenced` and then `unreached`. When either reports something, the command says that what was fetched "may still be in the store", with the routine's reason, and ends with status 2, also when another remote then served the transcript. (Since the second pass: only when the last removal of the command failed too, and `error` has it as well.) The copy has rounds 1 to 4 of the purge. The behaviour of D89 and D90 without locks was not tried.
- `receive` asks for the pattern of all session refs in its one `ls-remote`, not for two names. I called it as it is.
- `crates/host/src/store_io/session.rs` has 412 lines and `crates/cli/src/status/show.rs` 437, over the guide of about 400.
- No real network remote was used.
- Nix does not see the new files until they are staged.

## Needs a decision

1. **The scrub file.** D77 wants `here` in the session's file before the fetch of a session with a scrubbed snapshot, so that a killed run is finished later. `Purging` of `Kind::Scrub` with `here` cannot be built from outside `purge.rs`, which this packet may not change. Until it can, a run killed between the fetch and the removal can leave the objects of a scrubbed snapshot in the store without a ref. Nothing is told of them; a later purge's removal or Git's own pruning takes them. **Decided:** M4-4b.
2. **A session that was never captured here.** With `--fetch` and a whole key it is asked for at the remotes. ARCHITECTURE section 5.5 lists only purged, scrubbed and newer as what the ledger answers without the network, so I read it that way. **Decided:** yes.

## Out-of-scope observations

- **A test of M4-4a that can fail under load**: `a_remote_can_be_given_up_by_name` compares every file of the register before and after a refused `purge`. In one Linux run the file `lock.wait` was new. `Fixture::wait_for_lock` in `crates/cli/tests/cli/main.rs` describes the likely cause: a program that a test beside it starts holds the lock for a moment. The test does not call that helper before its first look. I did not reproduce it, and I did not change the test.
- **`scripts/remote` can test an old build.** It keeps the times of files. A file edited here while a run there is still to compile looks older than that run's build, so the next run may not compile it. I believe this is why `the_line_about_an_older_state_comes_first` failed once on Linux; I did not prove it.
- `verify` still counts `sessionsWithoutTranscript` by the clone's own refs only, so its number can differ from that of `status` after a `--fetch`.
- The viewer's API gives the document of `transcript --json`, so an older state goes out there with `current: false`.

## Joined with `main` (the lead, 2026-12-28, after `purge` landed)

`main` holds `purge` as one commit (`518c086`); this branch held the purge thread's commits, so the two were joined with that thread's last commit (`808b5fa`) as the merge base. Only texts differed, and the merge had no conflict. The code is the same as at the commit before it (`db5d277`).

On that code, on Linux: `scripts/gate fast` passed; the whole `e2e` package with the built binary passed, 508 of 508, with `GITREGISTER_TEST_OLD_GIT` as the dev shell sets it; `nix build` passed. A trial by hand with the built binary, with Git 2.56.1 and 2.34.8: record and share in one clone; `fetch`, `transcript --fetch`, `sync` and `verify` in a second one; `purge` in the first; `fetch` and `transcript --fetch` in the second, which say that the session was purged. No file of the three repositories had the word of the transcript afterwards. The bare remote still had it in objects that no ref leads to, until Git there removes them, which ARCHITECTURE §5.6 says that nobody can guarantee.

`main` then got two more commits (M7-5 group 5, and model `store` round 7c part 2 with D102). They joined without a conflict at `2465ebc`. On that commit: `scripts/gate fast` passed; `e2e` 516 of 516; `nix build` passed; the trial by hand gave the same with both Gits. One gate run before the pass had one failure under load, `repair::reading::doctor_reads_without_the_lock_and_beside_a_purge` (`assert!(is_free(&lock))`). It passed 10 times alone and in the next full gate. It is a test of `purge`; nothing on this branch changes the lock or `doctor`.
