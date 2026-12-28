PACKET: M4-5a-on-demand
STATUS: partial (round 4: paused by the owner; code and tests are written and pass in filtered runs on macOS, the gate did not run)
REQS: REQ-SYNC-007 (the part on demand), REQ-QUERY-005, REQ-QUERY-009, REQ-PRIV-002 (nothing comes back by `--fetch`)

# Round 4: the fetch names the commit, and a second look (D93 point 5)

## State at the pause (2026-12-28)

### Finished and checked, all of it on macOS with filtered tests

The product code of points 1 to 6 of the packet's "Round 4" (files below) and the tests of point 8.

| Run | Result |
|---|---|
| `cargo test -p gitregister --test cli transcript::` | 73 tests, 5 failed. One was an expectation in a new test, four were expectations of existing tests. After correcting them: |
| the same without `transcript::schedules` | 67 passed. The six tests of `schedules` had passed in the run before, and neither they nor the product changed since |
| `every_order_of_a_remote_keeps_the_promises` with `GITREGISTER_TESTS=whole` | passed, 600 runs: 211 kept, 129 purged, 99 killed, 70 no such ref, 48 failed, 43 refused; 18 minutes under load. No run ended with "changed by others"; `a_state_that_moves_after_every_look_is_given_up` covers that |
| the four `nothing_stays_…` with `GITREGISTER_TESTS=whole` (128 orders each) | passed, but before the last product change (the removal after a ledger that was not taken). Their samples passed after it |
| `cargo test -p register-host --test transport` | 89 passed. `a_fetch_by_id_brings_that_commit_or_fails` was tidied afterwards (an unused clone and a `mut`) and not run again |
| `cargo test -p register-core --test sync` | 197 passed |

**Old code (the index) under the new tests**: 14 of 73 red.
- New tests that were red: `a_tombstone_of_another_session_costs_a_try_and_not_the_transcript`, `a_ledger_that_moves_at_every_connection_costs_no_second_download`, `a_fetch_that_fails_leaves_nothing`, `a_purge_between_any_two_connections_is_seen`, `a_ref_that_goes_away_after_the_look_brings_nothing`, `a_transcript_costs_the_connections_that_it_needs`, `every_order_of_a_remote_keeps_the_promises`, and three of the four `nothing_stays_…`. Three of these are red for the number of connections alone, or stopped there first: the tombstone of another session, the moving ledger and the fetch that fails. `every_order…` stopped because the test counts only looks for the ledger and the session together, which the old code does not make; it says nothing about a promise there.
- `nothing_stays_beside_a_kept_state` was green with the old code, in its sample.
- Red because of a changed expectation: `a_remote_that_knows_the_session_is_asked_and_no_other`, `a_state_that_was_there_for_a_moment_leaves_nothing`, `a_state_that_moves_on_is_not_judged_by_the_look_at_the_old_one`, `an_honest_transcript_is_neither_refused_nor_sent_on`.

**The order was wrong**: the product code of this round was written before its tests. The run above makes up for a part of it. The host and core tests of the new form cannot compile with the old code, so nobody saw them red.

**Breaks** (`.work/_scratch/m45a/r4/mutate.py`, results in `mutate.log` beside it): three of 17 ran, all red.

| Break | Red tests |
|---|---|
| 2, a moved or missing ref at the second look is ignored | 6, among them `a_ref_that_goes_away_after_the_look_brings_nothing`, `a_purge_between_any_two_connections_is_seen`, `every_order…` |
| 3, the ledger of the second look is not taken | 6, among them `a_tombstone_of_another_session…`, `a_ledger_that_moves_at_every_connection…`, `every_order…` |
| 4, a moved ledger costs a try | 3, among them `a_ledger_that_moves_at_every_connection…`, `every_order…` |

### Changed and not checked

- `scripts/gate fast` did not run on this tree, nor anything else on Linux.
- Clippy ran on the product code before the last change to `bring.rs` (three lines), and never on the new tests. `cargo fmt` ran after the last edit of Rust code.
- The ten `OnDemand` rows in `verification/models/README.md` are taken over with the places of the tests. They link to `sharing/OnDemand.tla`, which this copy does not have yet.
- `fetch::`, `sync::`, `purge::`, `table::` and `counting::` of the command's tests were not run in this round, although `receive.rs` and the transport changed.
- The hand trial with both Gits was not made in this round.

### Half done, and what was running

The trial of the breaks was running, on this Mac only. I stopped it by process ID at break 5 (`mutate.py`, its `cargo` and the test program). It had left its break in `crates/cli/src/transcript/bring.rs`: `if false {` where `if self.is_purged(known) {` belongs. **I put that line back**; the six product files have the checksums from before the trial (`r4/keep.sum`, copies in `r4/keep/`). Breaks 5 to 18 have no result. No process of mine is left, and no `scripts/remote` run of mine was going.

### The next three steps

1. Run `python3 .work/_scratch/m45a/r4/mutate.py 4 5 6 7 8 9 10 11 12 13 14 15 16 17` (about two minutes each; the numbers are positions from 0, so 4 is break 5). Each has to turn a test red; look closely at 8 and 9, which should turn `nothing_stays_beside_a_kept_state` red. Do not stop it halfway: it restores the file only at the end of each break. Compare with `shasum -c .work/_scratch/m45a/r4/keep.sum` from inside the copy.
2. Run clippy with tests, `fetch:: sync:: purge:: table:: counting::` of `cli`, `register-host --test transport`, the four `nothing_stays_…` with `GITREGISTER_TESTS=whole`, and a short hand trial with both Gits (`.work/_scratch/m45a/trial.sh <git bin directory>`).
3. Have the three new files tracked (below), run `scripts/remote -- scripts/gate fast` after the last edit, and finish this report. Then round 5 with `M4-7`.

## What changed

| File | Change |
|---|---|
| `crates/core/src/sync/transport/command.rs` | `What::FetchCommit { commit, is_alone }`: the source of a fetch is a full commit ID, without a negotiation tip |
| `crates/host/src/transport/fetch.rs` | `fetch_commit` and `has`. By an ID there is no question whether the commit was here before, and no look after a fetch that worked. The look after a failed fetch stays |
| `crates/cli/src/sync/receive.rs` | For a caller that has the lock: `Steps` (`begin`, `look`, `take`), `Looked`. `Run::receive` is cut into the same three parts, which it calls itself. **Moved**: the start of `receive` (other name, link, letters) into `begin`, the look into `look`, the call of `locked` with what it remembers into `take`. `Done` and its `merge` are `pub`, `Stop` is exported. `locked`, `fetch`, `check_and_merge` and `merge` did not change |
| `crates/cli/src/transcript/bring.rs` | The two looks, five tries, the removal at the end of a try |
| `crates/cli/src/transcript/judged.rs` | **New**: the checks and the words, taken out of `bring.rs` for its size. Not in the packet's list, as is its `mod` line in `transcript.rs` |
| `crates/cli/tests/cli/transcript/schedules.rs`, `served.rs` | **New**: the generated runs, and the remote that changes before each command. `served.rs` is not in the packet's list |
| `crates/cli/tests/cli/disturbed.rs`, `crates/host/tests/transport/main.rs` | Test support outside the list: `before_git`; `Clone::fetch_commit` |
| `crates/cli/tests/cli/transcript/*.rs`, `crates/host/tests/transport/{fetch,answers}.rs`, `crates/core/tests/sync/transport/commands.rs` | Tests |

`judged.rs`, `schedules.rs` and `served.rs` are untracked, and Nix sees only tracked files.

One fault was found by the generated runs and corrected: nothing was removed after a try that ended because the ledger could not be taken.

**The hold.** Each try is one hold of the lock: the first look without it, then its ledger, the question for the tombstone, the fetch, the second look, its ledger if that moved, the checks, the ref, the removal. The model takes the first ledger outside the hold. One hold has fewer orders and no step that the model lacks.

**Connections**: 3 for a transcript that is fetched, 2 when only the code repository has it, 1 when the store has all of it; one more for a ledger that moved.

## Existing expectations that changed

| Test | Change and reason |
|---|---|
| `fetched.rs`: `a_remote_that_knows_the_session_is_asked_and_no_other` | Two looks and not one: the second follows the fetch. Both have to be at `origin` |
| `crossed.rs`: `a_state_that_moves_on_is_not_judged_by_the_look_at_the_old_one` | When the ref moves after the look, the answer is now "has only an older state", and the next run gives the new one: the store has the old state whole, so there is no fetch and no second look (packet point 2) |
| `crossed.rs`: `a_state_that_moves_after_every_look_is_given_up` | The look now sees the new state and the others the old one. A look at the old one, which the store has, ends the command at once |
| `crossed.rs`: `a_state_that_was_there_for_a_moment_leaves_nothing` | It also expects one connection, for the same reason. The case itself is now in `nothing_stays_…` |
| `steps.rs`: `an_honest_transcript_is_neither_refused_nor_sent_on` | Still two looks, counted at `origin` alone, because the other remote can be asked before |
| `purged.rs`: `a_purge_between_the_look_and_the_fetch_holds`; `refused.rs`: `a_remote_whose_ledger_is_refused_is_passed_over`; `said.rs`: `at_each_request_the_lock_has_to_be_held` | They look for a fetch by the commit and not by the ref's name. With the name they would have passed whatever happened |

## Not done / known gaps

- `a_merge_that_was_cut_since_the_look_is_ended_in_the_hold` and its code: round 5, after `M4-7`.
- D93 point 7: what a remote sends beside the commit that was asked for can stay.
- `scrub` is not covered by this text.
- A second `transcript --fetch` of the same session at the same time (M7-5 item 121).
- Only a local path and `file://` were tried, no forge (M7-5 item 122).
- With protocol 0, a ref that is away at the fetch and back at the look after it gives "could not fetch … although it is there", also when a tombstone came meanwhile. Nothing is kept. Packet point 4 asks for the ref alone there.
- The tests leave out, as not this command's, objects of a newer ledger that came with a fetch of the ledger by its name.

## Needs a decision

- ARCHITECTURE §5.6 says that no file is needed when the look that brought a tombstone saw no ref of the session. The look has only two names now. For a tombstone of another session that this clone does not know, the ref can still be on the remote, and no file is written; the old look at all sessions wrote one. I read this in the code and did not try it.

## Out-of-scope observations

- `crates/host/tests/transport/fetch.rs` (about 505 lines), `answers.rs` (522) and `schedules.rs` (474) are longer than the usual 400 lines.

GATE-BLOCKED: paused by the owner before the gate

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
- I rely on the result of the removal routine: `Bringing::remove` in `bring.rs` calls `remove_unreferenced` and then `unreached`. When either reports something, the command says that what was fetched "may still be in the store of this clone", with the routine's reason, and ends with status 2, also when another remote then served the transcript. The copy has rounds 1 to 4 of the purge. The behaviour of D89 and D90 without locks was not tried.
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
