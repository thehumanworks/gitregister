PACKET: M5-4-resolve
STATUS: done
REQS: REQ-LINEAGE-003, REQ-LINEAGE-005, REQ-LINK-004, REQ-STORE-007, REQ-QUERY-006, REQ-LINEAGE-002, REQ-STORE-004, REQ-NFR-005, REQ-NFR-006, REQ-NFR-007, REQ-NFR-008, REQ-NFR-009, REQ-INST-005

## What changed
- `crates/cli/src/resolve.rs` (new): the command. One function, `decide`, says what is recorded and what is left out. The preview and the write both use it; the write asks it again under the lock.
- `crates/cli/src/resolve/compare.rs` (new): which commits make the same change, and why some could not be compared.
- `crates/cli/src/resolve/page.rs` (new): the text and the JSON document.
- `crates/cli/src/link.rs`: its transaction is now `transaction(…)`, which `link`, `unlink` and `resolve` share. The order of the steps and every message of `link` are as before, and its tests are unchanged and pass.
- `crates/host/src/code_commands.rs`: the two `diff-tree` forms of §7.1. The same commands without their settings, and any other `diff-tree --stdin … -p`, are refused.
- `crates/cli/src/code.rs`: `objects` is public inside the crate. `table.rs`, `lib.rs`: the row, three options, the wiring.
- `tests/e2e/src/killing.rs` (new): the helper that kills a run at a call of Git, moved out of `concurrency.rs`. What the `import` test checks is unchanged.
- `crates/cli/tests/cli/machines.rs`: the test host can now say that an answer of a chosen command is too large (`hook/inside.rs` got the new field).
- Not touched: the blame files, `crates/cli/src/log/page.rs`, `crates/host/src/environment.rs`, the pure crates.

What it prints for a cherry-pick whose message names a session, and that has a linked original (the IDs are examples):

```
1f1f0a2e1755  Copy
  codex:picked  named in the message: not recorded yet
  my-agent:run_1  candidate 6e83cf90e3e1, the same change: left out, candidate not accepted
    Equal patches do not prove that one commit was made from the other.
    'gitregister resolve 1f1f0a2e1755 --write' records what is not recorded yet
    'gitregister resolve 1f1f0a2e1755 --write --accept-candidates' also records the candidate
```

**Choices the specification leaves open:**
- `isWritten` says that `--write` was given. It is true also when there was nothing to write; `written` is then empty.
- A range of `--from` is shown in the command to copy only when it is made of letters, digits and `._/~^@{}-`. Otherwise the line says "the same command with --write", because a branch name can hold shell code.
- A single commit after `--from` counts as a range of one.
- An answer of `diff-tree` over the memory limit is asked for again in halves. One commit that is too large alone counts as one that could not be compared.
- In a shallow clone a real first commit also counts as the end of the history, because Git tells no difference.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok). Only this report changed afterwards.
- end-to-end package after `cargo build --workspace`: 262 passed, none failed. After that run I removed two redundant conditions in `compare.rs` (see the mutation check) and ran only `resolve` (17) and `concurrency` (13) of the package again, plus the gate.
- tests added, by acceptance point ("both" = Git 2.56.1 and 2.34.8):

| Point | Test |
|---|---|
| 1 | e2e `a_session_that_the_message_names_is_recorded_once` (both) |
| 2 | e2e `a_rebase_that_no_hook_saw` (both) |
| 3 | e2e `a_squash_and_the_range_it_was_made_from`, `two_ways_to_one_origin_are_one_link` (both) |
| 4 | e2e `a_withdrawn_pair_is_never_proposed` (both; also after the pair is linked by hand again) |
| 5 | e2e `commits_without_a_patch_have_no_candidates` (both) |
| 6 | `verify` and the footprint are checked by the helper after each write; e2e `a_run_that_dies_before_each_step_is_continued`, `a_run_whose_git_goes_on_alone_is_continued`, `a_run_that_dies_after_each_step_is_continued` (at each call of Git; Git 2.56.1 only) |
| settings | e2e `the_configuration_starts_nothing_and_changes_no_candidate`, `no_daemon_is_started` (both) |
| host | `the_changes_of_many_commits_are_listed_in_two_forms` |
| partial clones | e2e `a_partial_clone_is_compared_as_far_as_its_files_are_here` (both; without files and without directories; missing objects or packs counted before and after) |
| shallow clone | e2e `a_commit_at_the_end_of_a_shallow_clone_is_not_compared` (both) |
| second writer | cli `another_writer_between_the_look_and_the_lock` (four cases, through a seam, no sleep), `a_ledger_that_moves_is_decided_on_again` |

  Also: the store that is made only when there is something to write; arguments that do not go together; safe output; a bare repository; 150 linked commits compared with one `diff-tree` of each form; answers of Git that are too large, garbage or failed; a register over the limits; records of a newer version; the two example documents `resolve.json` and `resolve-from.json`.
- Tests first: the end-to-end file was written before the code, and the host test failed before its change (`NotReading`). Of the end-to-end tests I ran two before the code, and both failed with "there is no command 'resolve'"; I did not run the others then. Five of them failed on the first run with the code through mistakes in the tests themselves (an evidence tag that is not valid, a wrong commit name, a store that did not exist yet), which I corrected without changing what they check. In the partial-clone test I also changed the expected words of the refusal to the final wording. The tests in `crates/cli/tests/cli/resolve.rs`, the unit test in `compare.rs` and the example documents came after the code.
- mutation check, by hand in a copy, with the `resolve` tests of the cli and the end-to-end package (the kill tests left out). `scripts/qa/mutants.sh` covers only the pure crates, and this packet changes none:

| Break | Caught by |
|---|---|
| no `core.fsmonitor=false`, in either form | `the_configuration_starts_nothing_and_changes_no_candidate`, `no_daemon_is_started` |
| no `diff.suppressBlankEmpty=false` | `the_configuration_starts_nothing_and_changes_no_candidate` |
| the write uses the ledger of the first look (`resolve.rs`) | `another_writer_between_the_look_and_the_lock`, `a_ledger_that_moves_is_decided_on_again` |
| no check for the end of a shallow clone | `a_commit_at_the_end_of_a_shallow_clone_is_not_compared` |
| no check for missing files; no refusal of a Git that would fetch; `NotAsked` left as it is | `a_partial_clone_is_compared_as_far_as_its_files_are_here` |
| `--accept-candidates` not refused when nothing was searched | the same, and `a_register_over_the_limits_has_no_candidates` |
| commits with only newer records not looked at | `records_of_a_newer_version_are_mentioned` |
| a store made for nothing | `a_store_is_made_when_there_is_something_to_write` |
| `--from` with several commits | `arguments_that_do_not_go_together_are_refused` |
| patches of every linked commit | `many_commits_are_compared_together` |
| any range in the command to copy | `everything_is_safe_to_print_and_to_copy` |
| a cut `--from`, or commits not compared, missing in `mayBeIncomplete` | the shallow test, the partial test |
| no `--no-textconv`; no `--no-ext-diff` (`compare.rs` and the host) | **survive**. Tried with both Gits: `diff-tree` runs neither program unless `--textconv` or `--ext-diff` is given, so nothing changes. They stay because §7.1 fixes the form |
| a commit as its own candidate; candidates without a link | survived, because the core leaves both out. I removed the two conditions |

## Not done / known gaps
- The drain still starts the monitor of `core.fsmonitor` when events wait (M3-13). `the_configuration_starts_nothing_and_changes_no_candidate` and `no_daemon_is_started` therefore have no waiting events, and can be widened after M3-13.
- The kill tests run with Git 2.56.1 only, and with SHA-1.
- A linked commit that is not in this clone is not compared, and the answer does not count it. This is what §5.7 says ("that this clone has").
- With Git 2.34 two changes of one binary file can be candidates of each other (the known limit in §5.7). There is no test for it.
- `--write` reads the ledger twice, once before the lock and once under it. I did not measure the time on a large register.

## Needs a decision
None.

## Out-of-scope observations
- The packet cites REQ-NFR-006 for a killed run. In PRODUCT.md that is the rule about secrets in messages; the crash rule is REQ-STORE-007. The tests name REQ-STORE-007.
- FORMATS §8 `resolve` has no member that says a range of the commits asked for was cut. The text output says it; the document does not. `show` has `rangeIsCut` for this.

# Round 2 (audit of 2026-12-25)
PACKET: M5-4-resolve
STATUS: done
REQS: REQ-LINEAGE-002, REQ-LINEAGE-003, REQ-LINEAGE-005, REQ-LINK-003, REQ-LINK-004, REQ-QUERY-003, REQ-QUERY-006, REQ-STORE-007, REQ-NFR-005, REQ-NFR-008, REQ-NFR-009, REQ-INST-005

## What changed
1. **Copies are no origins (MAJOR).** `crates/core/src/resolve.rs`: `gives_candidate` is the one rule. A session that a commit has only by `patch-id` links gives no candidate; `--from` takes it like any other. `crates/cli/src/resolve.rs` uses the same function to choose the commits to compare.
2. **Changes that are not text (MAJOR).** `crates/cli/src/resolve/printed.rs` (new) reads Git's `Binary files …` line for each commit, and `compare.rs` leaves such a commit out as one that could not be compared: "a part of the change is not text to Git". The reader of the first `diff-tree` form moved into the same file, unchanged.
3. **`rangeIsCut` (MAJOR)** is in the document, for the ranges asked about. A cut range of `--from` still sets only `mayBeIncomplete`.
4. **The command to copy (MAJOR)** has the whole ID, and a range with braces is not shown.
5. **Words.** "an equal patch" in the page, the help, `show`'s hint and the reason of a `patch-id` link, both in `show` (`view.rs`) and in the viewer (`crates/render/src/html/viewer/shown.rs`). Purged sessions are said with `link`'s own constant.
6. **Submodules.** `--ignore-submodules=none` ends both forms, in `compare.rs` and in the host.
7. **Commits that Git cannot compare** are found in halves (`in_parts`, which now also serves the answers that are too large). When Git makes no patch at all, the search ends with `candidatesNotSearched`, and named sessions are still recorded.
8. **The two missing tests** exist (below).
9. to 11. **`blame`**: in the report of M5-3, round 2.

New lines of the output:

```
  my-agent:run_1  candidate 6e83cf90e3e1, an equal patch: left out, candidate not accepted
  codex:picked  named in the message: recorded  (the content of the session was purged)
  no session is named in the message, and none is found by an equal patch
    '--from <candidate>' instead of '--accept-candidates' records the sessions of that one alone
  --from took one commit, 6189374d1b31. A range such as main..topic takes the commits of a branch.
  1 linked commit could not be compared with it: a part of the change is not text to Git
No candidates were looked for: Git makes no patch of the commits that would be compared. 'git show' of one of them says why.
```

**Choices the specification leaves open:**
- The search in halves splits at most 100 times for commits on which Git fails, so at most 201 calls for each of the two forms. A setting that Git refuses for every commit would otherwise cost two calls for each. What is not split any further counts as not compared, also a good commit that is in such a part.
- "Git makes no patch at all" means that every patch this command asked for failed. If the commit and its only candidate have lost the same content, that is such a case: `candidatesNotSearched`, and `--accept-candidates` is refused with status 2.
- In a partial clone a failure of the first form still means missing directories, as before, and is not looked into in halves.
- "none is found by an equal patch" and not "no linked commit has an equal patch": the second would be false for an original whose copies are linked.
- `--from took one commit` is also printed for an ID or a tag, not only for a branch.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, after the restart of the machine). Only this report changed afterwards.
- end-to-end package after `cargo build --workspace`, with both Gits: 276 passed, none failed. Run before the restart and again after it, on a new build.
- tests added or changed. "Failed before" means that I ran the test on an export of `0a6d0f8` with the new tests in it, and saw it fail for the finding itself:

| Item | Test | Failed before |
|---|---|---|
| 1 | core `a_session_that_came_by_an_equal_patch_gives_no_candidate`, `a_second_run_over_copies_writes_nothing` | yes |
| 1 | e2e `a_second_run_over_copies_writes_nothing` (both Gits, SHA-1 and SHA-256), `thirty_commits_with_one_patch_have_one_origin` (both) | yes: 2 records for a commit instead of 0; 842 links instead of 30 |
| 2 | e2e `a_change_that_is_not_text_is_not_compared` (both, both formats: two updates of a `-diff` lock file, one update twice, a picture, text with each; `--from` records in every case) | yes |
| 2 | e2e `text_that_looks_like_the_words_of_git_is_text`, unit `only_git_says_that_a_file_is_no_text` | the first passes on both, as it should; the second is of new code |
| 3 | e2e `a_range_that_a_shallow_clone_cuts` (the auditor's clone; both, both formats), `resolve.json`, `resolve-from.json` | yes |
| 4 | e2e `a_command_that_is_copied_does_what_was_shown`, `a_range_that_a_shell_reads_otherwise_is_not_shown` (the printed line goes through `sh`, and the ledger is compared with the preview) | yes |
| 5 | cli `a_purged_session_is_recorded_and_said`, `one_of_several_candidates_can_be_taken`; e2e `a_branch_is_one_commit`; the changed words in older tests | yes |
| 6 | e2e `a_change_of_a_submodule_is_seen`; host `the_changes_of_many_commits_are_listed_in_two_forms` | yes |
| 7 | e2e `a_linked_commit_that_git_cannot_compare_is_left_out` (lost content, a lost directory, both), `a_setting_that_git_refuses_ends_the_search_and_nothing_else` (`xfuncname = (`, and `xfuncname` without a value, which `cat-file` refuses too) | yes, status 2 |
| 7 | cli `commits_that_git_cannot_compare_are_found_in_few_calls` (300 commits), `a_search_that_ended_is_not_begun_again` | yes |
| 7 | cli `a_damaged_commit_that_is_linked_meanwhile_ends_no_search`, `a_damaged_copy_is_not_missed` | not run on the old code; the mutations below break them |
| 8 | e2e `linked_commits_that_a_shallow_clone_lacks_are_no_candidates`; cli `a_named_session_has_its_entry_with_a_range_too` | no: the behaviour was right and had no test; the mutations below break them |

- One older check changed with rule 1: in `a_rebase_that_no_hook_saw` the original had its copy as a candidate ("already linked") and has none now.
- On the first run with the new code two expectations of mine were wrong and corrected: what is incomplete beside a commit at the end of a shallow clone, and beside one with a lost directory. The case `xfuncname` without a value found a real gap (`cat-file` ended the command), which I closed.
- mutation check, core: `scripts/qa/mutants.sh --file crates/core/src/resolve.rs`: 29 mutants, 24 caught, 5 do not compile, none missed.
- mutation check, by hand in a copy, 34 breaks with the `resolve`, `blame`, `parsing` and `table` tests of the cli and, where those passed, the e2e tests of `resolve` and `blame` (the kill tests left out). 30 were caught at once:

| Break | Caught by |
|---|---|
| copies chosen for the comparison | `a_damaged_copy_is_not_missed` |
| `Binary files` not seen, or also taken from the lines of a file; such a commit compared all the same | `only_git_says_that_a_file_is_no_text`, `a_change_that_is_not_text_is_not_compared` |
| `rangeIsCut` true for `--from`, or for any name in a shallow clone, or not for a shallow clone | `a_range_that_a_shallow_clone_cuts` |
| twelve digits in the command; braces shown; `^` not shown | `one_of_several_candidates_can_be_taken`, `a_range_that_a_shell_reads_otherwise_is_not_shown` |
| purged sessions not read with `--from`, or not said | `a_purged_session_is_recorded_and_said` |
| no search in halves, one that ends at 9 splits, one without an end | `commits_that_git_cannot_compare_are_found_in_few_calls` |
| what Git did at the first look forgotten under the lock | `a_damaged_commit_that_is_linked_meanwhile_ends_no_search` |
| "nothing was compared" not noticed, or said twice | `commits_that_git_cannot_compare_are_found_in_few_calls` |
| a setting that `cat-file` refuses ends the command | `a_setting_that_git_refuses_ends_the_search_and_nothing_else` |
| linked commits that are not here are asked about | `linked_commits_that_a_shallow_clone_lacks_are_no_candidates` |
| named sessions not read with `--from` | `a_named_session_has_its_entry_with_a_range_too` |
| the advice for several candidates with one; `took one commit` for a range | `one_of_several_candidates_can_be_taken`, `a_branch_is_one_commit` |
| `blame`: only the first line, or nothing without `fatal: `; the partial clone not said | `the_first_line_of_git_is_passed_on`, `what_a_blame_lacks_is_said` |
| a missing argument found by its place, or an optional one demanded | `arguments_stand_in_the_order_of_the_table` |

  Four survived because of holes in my tests: `--ignore-submodules=none` missing in one of the two forms (each form covered for the other), a partial clone searched in halves, and `fatal: ` in the middle of a line. I widened `a_change_of_a_submodule_is_seen`, `a_search_that_ended_is_not_begun_again` and `the_first_line_of_git_is_passed_on`, and all four are caught now.

## Not done / known gaps
- `rangeIsCut` is also true for a range in a partial clone that lacks a commit of it, as for `show`. No test of `resolve` covers that case.
- A linked commit that is not in this clone is still not counted.
- The kill tests run with Git 2.56.1 and SHA-1 only, as in round 1.

## Needs a decision
- **Copies with a trailer still become each other's origin.** Rule 1 names links with the evidence `patch-id` only. A cherry-pick keeps the message, so with a trailer in it each copy also gets a `trailer` link, and that one still gives a candidate. Three cherry-picks of a linked commit with an `Agent-Session` line, `--write --accept-candidates` four times: 6 links, then 6 more, then nothing. The 6 of the second run are each copy from the other two. I built the rule as written. I recommend that a session which a commit has only by `patch-id` or `trailer` links gives no candidate. What that costs: a commit linked by its trailer alone is no longer offered to a copy whose message lost the trailer. `--from` still takes it.

## Out-of-scope observations
- `show` and `log` also print `resolve` commands with twelve digits (`crates/cli/src/show/page.rs`). A branch of that name wins there too. The new sentence of §5.7 is about the output of `resolve`, so I changed only the words of the hint.

# Round 3 (2026-12-25)

PACKET: M5-4-resolve
STATUS: done
REQS: REQ-LINEAGE-003, REQ-LINEAGE-005, REQ-LINK-004, REQ-LINK-009, REQ-QUERY-006, REQ-NFR-009

Built on the scratch commit `b163478`. This is what changed since then.

## What changed
1. **No candidate for a session that the commit has** (`crates/core/src/resolve.rs`). A session counts as had when the commit has a link to it that counts, with any evidence, or when its message names it and this run may record that. Such a session is taken out of `candidates`, and a commit without another session is no candidate. `--from` is as before. The rule of round 2 stays.
2. **Whole IDs in the hints of `show`** (`crates/cli/src/show/page.rs`). Both commands have them. `log` offers no `resolve` command: it prints a note that points to `show <commit>`. My round 2 report was wrong there, and so is "`show` and `log` offer" in §5.7, harmlessly.
3. **The missing test** of a range in a partial clone that lacks a commit. The code was right.

Two sentences had to follow from item 1:
- "no session is named in the message, and **no new one** is found by an equal patch". The old words ("none is found") would be false at every second run, where the original has an equal patch and its session is recorded.
- The help of `resolve` says "with those of their sessions that it does not have".

## What a void does today (nothing changed in the rule for voids)
- **Open void** (withdrawn): the commit does not have the session. The candidate is listed and left out as `withdrawn`, and so is a line in the message. Nothing is written, with or without `--accept-candidates`. The line in the message does not count as having the session either, because this run does not record it.
- **Answered void** (a person linked the pair again): the link stands, so the commit has the session and the candidate is gone from the output. Before this round it was listed as `withdrawn`. A line in the message is still left out as `withdrawn`, although the link counts. Nothing is written, before and now.

## What a reader of the output sees otherwise
- For evidence `patch-id` the reasons `already linked` and `already recorded` no longer occur: such a session is no candidate. They still occur for `trailer` and `range`.
- Several candidates with one session still give one link each in the run that accepts them, since the commit does not have the session then. The second run writes nothing.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok). Only this report changed afterwards.
- end-to-end package after `cargo build --workspace`, both Gits: 279 passed, none failed.
- new tests, run on the code of `b163478` first:

| Item | Test | Failed before |
|---|---|---|
| 1 | core `a_commit_gets_no_candidate_for_a_session_that_it_has` (nine ways to have a session, the line in the message, a withdrawn link) | yes |
| 1 | core `copies_that_name_their_session_are_no_origins_of_each_other` | yes: 6 records instead of 3 |
| 1 | e2e `copies_that_name_their_session_get_no_candidate_for_it` (three cherry-picks with the line, twice; then a copy that lost the line, in a clone where only a trailer links the other; both Gits, both formats) | yes |
| 2 | e2e `a_command_of_show_that_is_copied_is_about_the_commit_that_was_shown` (branches named as the first twelve digits; the printed line goes through `sh`) | yes |
| 3 | e2e `a_range_that_lacks_a_commit_in_a_partial_clone` (both Gits, with and without a commit-graph) | no, the behaviour was right |

- **Tests of the hints changed for item 2:** cli `nothing_linked_and_withdrawn_links` and `records_of_a_newer_version_are_mentioned` (`crates/cli/tests/cli/show.rs`); e2e `the_log_of_a_history` and `a_cherry_picked_commit_names_its_session` (`tests/e2e/tests/log.rs`).
- **Older tests changed for item 1:**
  - core: `accepted_candidates_are_written_with_their_origins` (the message names another session), `nothing_is_written_for_a_pair_that_was_withdrawn`, `a_second_run_writes_nothing_and_says_so`, `nothing_is_written_beside_a_link_by_a_hook_or_a_person`.
  - cli: `another_writer_between_the_look_and_the_lock`.
  - e2e: `a_second_run_over_copies_writes_nothing` (and a fourth copy, asked about later, has the original alone as candidate), `a_withdrawn_pair_is_never_proposed`, `a_store_is_made_when_there_is_something_to_write` (words), `commits_without_a_patch_have_no_candidates` (each commit has a session of its own now; with one session for all of them the test would have passed for the wrong reason).
- mutation check, core (`scripts/qa/mutants.sh --file crates/core/src/resolve.rs`): 32 mutants, 27 caught, 5 do not compile, none missed.
- mutation check, by hand, with the end-to-end tests of `resolve` and `log`: 11 breaks, one at a time. 10 are caught end to end:
  - twelve digits in the hint of `show`; the old words;
  - a lost commit not counted in `rangeIsCut`, not counted for `--from`, or not said (one break for each of the two ranges); a cut `--from` that sets `rangeIsCut`;
  - links, or the line in the message, not counted as having the session; a withdrawn line counted as having it.
  - The eleventh, the rule of round 2 taken out of `resolve` in the core, is caught by the core test `a_session_that_came_by_an_equal_patch_gives_no_candidate` and by no end-to-end test: the command does not even compare such copies (`commits_with_links` in the cli).

## Not done / known gaps
- With an old Git (2.34.8) and no commit-graph, `resolve` of a range that lacks a commit ends with status 2 and "Git cannot list the commits of …", as §5.7 allows. The test holds that.
- A linked commit that could not be compared makes the answer `mayBeIncomplete` also when the commit has every session of it already. That is cautious and not wrong.

## Needs a decision
None.

## Out-of-scope observations
None.

# Round 4 (2026-12-25)

PACKET: M5-4-resolve
STATUS: done
REQS: REQ-LINEAGE-003, REQ-LINEAGE-005, REQ-LINK-004, REQ-NFR-005, REQ-NFR-009, REQ-STORE-004

Built on the joined tree `92a0e8e`, in `.work/m54-r4`. This is what changed since then.

## What changed
1. **Whole ID where a candidate is to be typed** (`crates/cli/src/resolve/page.rs`). When the page offers `--from <candidate>`, each candidate stands there with its whole ID. With one candidate, which nobody is told to type, it keeps twelve digits.
2. **The search goes on after a commit that Git cannot compare** (`crates/cli/src/resolve/ask.rs`, new; `compare.rs`; `printed.rs` reads how far Git came).
   - **Patches:** as the auditor found, the last ID that a failing call prints is the commit on which it failed. That holds for lost or damaged content and for a setting that Git refuses. One call for each such commit, and one more.
   - **Files, the first of the two calls: the last ID is not the failing commit.** With a lost or damaged directory, commit or parent, both Gits print nothing of the commit on which they fail. The last ID is that of the last commit that was listed whole (`.work/_scratch/m54/last_id.py`: 12 kinds of damage, 2.34.8 and 2.56.1). Commits that change nothing, and merges, are not printed either and can stand between. So the next commit is asked about alone. If it is not the one, the call is made for 2, 4, 8 … more. That is two calls for each such commit, and a few more where a commit without a change stands before it. No halves are left.
   - **An answer that is too large** is asked for again with half as many commits, and with twice as many after each success.
   - **The limit:** 500 failing calls for each of the two forms. The rest is counted as "Git failed on too many commits, and no more were looked at". The answer then has no `candidatesNotSearched`, because nobody knows whether Git makes a patch of the rest; it has `mayBeIncomplete`. The commits asked about come first, so the limit takes linked ones.
   - In a partial clone the first failure to list files still means missing directories, as before.
3. **One candidate for each session** (`choose_one` in `crates/core/src/resolve.rs`): the commit with the smallest ID. The page says how many others there are: `candidate 6e83cf90e3e1, an equal patch (2 others have one too): …`. The document has no new key. The help says it too. A commit whose session came by `patch-id` alone is not counted, since it is no candidate. `--from` takes every commit, as before.
4. **FORMATS §8 and the examples:** `resolve.json` and `resolve-from.json` still agree and are unchanged. Neither has a candidate or a search that did not happen.

**A test of dev was red on the joined tree, not because of this round:** `environment::the_monitor_of_the_user_does_not_run` (`crates/host/tests/transport/environment.rs`, M3-13) runs `rev-list --indexed-objects --objects`, and the host refuses `--objects` on the user's repository since M5-3. The test now runs `rev-list --indexed-objects HEAD`. It proves for itself that this form loads the index: without the rule the monitor runs. No product code changed for it.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok). Only this report changed afterwards. The first run failed on the test above and on nothing else.
- end-to-end package after `cargo build --workspace`: 286 passed, none failed.
- new and changed tests, run on the code of `92a0e8e` first (for the core tests I added the empty field `others`, without which they do not compile):

| Item | Test | Failed before |
|---|---|---|
| 1 | e2e `a_candidate_that_is_typed_is_the_one_that_was_shown` (branches named as the twelve digits; what the page shows is typed) | yes: `range codex:wrong` |
| 1 | cli `one_of_several_candidates_can_be_taken` | yes |
| 2 | e2e `every_original_is_found_among_damaged_commits` (400 originals; 20 and 150 damaged; both Gits; calls counted) | yes: 182 calls for 20 instead of 22. It stopped there, so 150 was not seen to fail |
| 2 | e2e `a_setting_that_git_refuses_for_some_files_hides_no_other_commit` (120 commits, half with a refused driver, all 60 others found) | yes: an original not found |
| 2 | cli `the_search_goes_on_after_a_commit_that_git_cannot_compare`, `the_search_ends_when_git_fails_too_often` (instead of `commits_that_git_cannot_compare_are_found_in_few_calls`), `a_search_that_ended_is_not_begun_again` | yes |
| 2 | unit `what_git_printed_says_how_far_it_came` | new code |
| 2 | cli `a_commit_that_git_cannot_list_is_found_behind_many_that_change_nothing` | not run there; one of the breaks below fails it |
| 3 | core `a_commit_gets_one_candidate_for_each_session`, `copies_of_many_linked_commits_get_one_link_each` | yes: 900 records instead of 30 |
| 3 | e2e `copies_of_many_linked_commits_get_one_link_each` | yes: 110 links instead of 20 |
| 3 | cli `how_many_other_commits_have_an_equal_patch_is_said` | yes |

- Changed with item 3: core `accepted_candidates_are_written_with_their_origins`, `a_session_that_came_by_an_equal_patch_gives_no_candidate`; cli `an_answer_that_is_too_large_is_asked_for_in_parts` (each origin has a session of its own, so that all five are still seen).
- The test machine's `broken` (`crates/cli/tests/cli/machines.rs`) now fails as Git does: it answers for the commits before.
- The auditor's scripts on this build:
  - `q4b.py`: 10,000 linked commits with 1, 8, 20 and 150 damaged: 50 of 50 originals found each time, both Gits, 3, 10, 22 and 152 calls. 150 lost directories: 50 of 50, 302 calls.
  - `q5b.py`: 60 of 60 good copies, 121 calls; the page shows whole IDs.
  - `q2.py`: see "Needs a decision".
- mutation check, core (`scripts/qa/mutants.sh --file crates/core/src/resolve.rs`): 43 mutants: 35 caught, 7 do not compile, 1 missed. The missed one (`<` or `<=` between IDs that are never equal) changed nothing that can be seen. I wrote the comparison as `min` instead; the mutants of that function, run again: 8, 6 caught, 2 do not compile, none missed.
- mutation check, by hand: 14 breaks for this round, all caught in the end. One was not at first: asking for commits one by one, instead of 1, 2, 4, 8, when a commit is looked for behind many that change nothing. The new cli test `a_commit_that_git_cannot_list_is_found_behind_many_that_change_nothing` catches it. The other 13:
  - short IDs where one is typed; the others not said; the largest ID in the place of the smallest;
  - no limit; a limit of 100; the limit said as "no patch"; linked commits before those asked about; a partial clone that goes on;
  - the commits before the failing one lost, the failing one not marked, those after it left out; the last ID read wrongly in each of the two forms.

## The signal in round 3
Yes, one step had to be started again, and no result was taken from it. The shell that got the signal was to run the end-to-end tests, then the mutants, then `breaks.py`.
- The end-to-end tests had ended before 15:55 (279 passed).
- The mutants ran from about 15:53 to 16:19, so over the signal, and ended with their own summary (32 mutants, 27 caught, 5 do not compile).
- `breaks.py` never started: the shell ended with status 1 and there was no log. I started it by itself later and it ran to its end. My report of round 3 did not say so.

I cannot rule out that the signal reached the test of one mutant and made it look caught. This round's run covers the whole of the same file. I also ran the 11 breaks of round 3 again on the new tree, with the same results: 10 caught by the end-to-end tests, and the rule of round 2 taken out of the core only by the core test.

## Not done / known gaps
- With 500 failing calls and nothing compared the command takes some seconds, and does not say that a setting may be the cause.

## Needs a decision
- **"The second run writes nothing" (item 3) holds only when the first run finds the links.** In `q2.py` it gives 29, then 30, then 0, not 29 and 0. The first run records the 29 trailers. Only then can these commits give a candidate, so the second run writes one link for each of the 30 copies without the line, and the third writes nothing. §5.7 lets *linked* commits give candidates, and I built that. To have the 30 in the first run, a commit would have to give a candidate for a session that the same run is about to record for it. I recommend leaving it: the page would then show a candidate that is not linked yet, and the command it offers for that one commit would find nothing.

## Out-of-scope observations
- `diff-tree --always` prints the ID of every commit it is done with, so the failing one would always be the next (seen with both Gits). It would save the second call for a lost directory. It changes the form in §7.1, so I left it.

# Join onto M3-11 (2026-12-25)

Base `6d044cb` (dev with M3-16 and M3-11), with the whole change of M5-3 and M5-4 on it.

## What changed
1. **`crates/cli/src/lib.rs`:** `blame` and `resolve` take `with_register`, as `sessions` does now. A register that goes while one of them works gives "this repository has no register yet", status 2.
2. **`crates/cli/src/link.rs`:** the lock stays in `transaction`, which `link`, `unlink` and `resolve --write` share, and is taken by M3-11's `take_lock(machine, layout, …)`, which never makes a register. The check after the unlock (`no_register`) stays in `record`, after `write`, because only `link` can have made the register itself.
3. **`crates/cli/src/resolve.rs`: `resolve --write` no longer makes a register.** §4.1 and §5.9 do not name it among the commands that do. The call of `ensure_store` is gone, and every form begins with `enter_store`, as `blame` does.
4. **Looked for elsewhere:** `blame` and `resolve` write nothing else below the register. The drain before them (`up_to_date`) is M3-11's own code and needed no change.

## Evidence
- New cli tests in `crates/cli/tests/cli/went/history.rs`, each for `blame` (plain, with a commit and `--json`) and `resolve` (plain, `--json`, `--write`, `--write --accept-candidates --json`, `--from … --write`). All three failed on the joined code before items 1 and 3:

| Test | Failed before with |
|---|---|
| `blame_and_resolve_create_no_register` | `resolve --write`: status 0 and a new register |
| `blame_and_resolve_say_that_the_register_went` (deleted before every single call of the machine) | `blame`, `resolve`: "the register is damaged"; `resolve --write`: a new register |
| `blame_and_resolve_after_a_drain_whose_register_went` (the hook `before_write`) | `resolve --write`: status 0 and a new register |

- `no_command_brings_a_deleted_register_back_with_its_lock` has a case for `resolve --write` now. It passed before too, since `take_lock` of M3-11 is already the guard there.
- Each guard taken out alone: `with` for `blame`, `with` for `resolve`, and `link` without its check. Each time a test failed (the second of the table twice, and M3-11's `a_command_that_loses_the_register_it_made_says_that_there_is_none`).
- Two end-to-end tests stood on the old rule and were changed:
  - `a_store_is_made_when_there_is_something_to_write` said the opposite. It is now `no_register_is_made_for_what_is_to_be_recorded`: status 2 and no register, then `init`, then the session is recorded.
  - `a_range_that_a_shallow_clone_cuts` wrote without an `init`. It has one now in both repositories; what it checks is the same.
- gate: `RESULT: PASS` on the final code (`scripts/gate fast`). Only this report changed afterwards.
- end-to-end package after `cargo build --workspace`: 288 passed, 1 failed. The failure was `a_range_that_a_shallow_clone_cuts`, for the reason above and not for time. After the change to that test its file passed whole (36 tests). The other files were not run again, since no product code changed in between. The run of that file overlapped the end of the first run.

## Needs a decision
- ARCHITECTURE §5.7 still says "`--write` without a store makes one only when there is something to write, as `link` does". That is the opposite of §4.1, §5.9 and this code. Proposed: "`resolve` never makes a store: without one the status is 2, with or without `--write`, as for `show`."
