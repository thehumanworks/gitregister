PACKET: M5-7-why
STATUS: done
REQS: REQ-QUERY-004, REQ-CAPTURE-010, REQ-QUERY-006, REQ-NFR-008, REQ-STORE-004, REQ-NFR-005, REQ-NFR-007, REQ-NFR-009, REQ-INST-005

# Round 5 (2026-12-27): R1 of the audit of round 4

- `Written::of` in `crates/cli/src/why/search.rs` makes a new text of the tool name's first 64 bytes. No other kept field had the fault: summary, prompt, both IDs and the path are already texts of their own size.
- New unit test `what_is_kept_has_no_room_for_the_rest` compares the capacity of all six with their length. It failed before the change for the name alone (100,005 bytes kept for 64).
- `scripts/gate fast`: `RESULT: PASS`. I did not run the whole end-to-end package, `cargo mutants` or the memory measurement of the audit again.

# Round 4 (2026-12-27)

N1, N2, N3, N5 and N6 of the audit of round 3 are built in `.work/accept-m57b`, as changes in the working tree on top of the staged round 3. N4 (time) was not for this round. No file outside the packet's list was needed. Where the rounds below say otherwise, this part counts.

## What changed
- `crates/cli/src/why/search.rs` (N1): one `Written` for a call, shared by its paths. **The prompt had the same fault**, which the audit did not name: its whole ID was copied for every call. It is shared too.
- `crates/core/src/written.rs` (N2): `Ends` also asks for the directories of the ends and takes the answer of several trees. A file in one of them is enough, and so is a submodule or a link in the way.
- `crates/cli/src/why/tree.rs` (N2, N6): asks `ls-tree` for the blamed commit and for the commit that the blame started from (`HEAD` without `<rev>`), one call when they are the same. If one of the two calls fails, there is no answer and nothing is claimed.
- `crates/cli/src/why/page.rs` (N3): the entry's ID is cut at 64 bytes in the text, with `…` behind it. `--json` has it whole.
- `crates/cli/src/table.rs`: the help has the limits of §5.7. It is 39 lines long, the most that its test allows; I shortened the paragraph about `exact` for that.
- **N6 was small**: every name goes to Git as `./<name>`. Git 2.34.8 and 2.56.1 then take `-x`, `--output=x`, `:x` and `:(top)x` as plain names, also with `GIT_LITERAL_PATHSPECS` or `GIT_NOGLOB_PATHSPECS` set.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`), twice: before and after the last test was added.
- end-to-end package after `cargo build --workspace --locked`: 24 test programs, 432 passed, none failed. After it only `crates/core/tests/written.rs` got one more test; no product code changed.
- mutation check, `cargo mutants` on `written.rs`: 82 mutants, 74 caught, 6 do not compile, 1 timeout (the endless loop of round 3), 1 missed: `>` against `>=` at the 64 KiB. I added core `a_question_of_64_kib`, which stands exactly on the limit, and ran the mutants of that function again: caught.
- **Memory** (N1), a copy of the audit's `mem.sh`, an ID of 1 MB: 12.0, 12.6 and 12.8 MB at the peak with 1, 100 and 300 files. The audit measured 23, 124 and 325 MB.
- **The audit's cases** (N2), a copy of `pr3.sh`: submodule, symbolic link and the file committed one commit later are `candidate`; the other case of the letters stays `exact`, the limit of §5.7. `-dash` and `:colon` are now `exact` when the commit has only the root's file.
- **Seen failing before the code**: cli unit `what_is_kept_has_each_id_once` (6,000 copies in the place of 20 calls and 1 prompt), `an_id_of_any_size`, `git_is_asked_once_for_the_files_of_the_commit`, `the_help_of_why_says_what_can_be_wrong`; e2e `a_file_behind_a_submodule_or_a_link`, `a_file_that_was_committed_later`, `a_directory_with_a_name_of_signs`; core `a_file_that_one_of_two_trees_has`, `the_ends_that_are_asked`, `a_question_has_an_end` and the property, against a stand-in with the behaviour of round 3.
- **Seen red only by a break**: the two tests of N5, whose rules existed, and e2e `a_file_that_was_removed_later`, which I added when only the check of Git's arguments caught the break "only the tree that the blame started from".

Breaks by hand, each put back (checksums compared):

| Break | Red |
|---|---|
| N1: a `Written` for each file of a call | unit `what_is_kept_has_each_id_once` |
| N1: a `Prompt` for each call | the same |
| N2: only the blamed tree | e2e `a_file_that_was_committed_later`, `a_directory_with_a_name_of_signs`; cli `git_is_asked_once_...` |
| N2: only the tree that the blame started from | e2e `a_file_that_was_removed_later`; cli `git_is_asked_once_...` |
| N2: `HEAD` although a commit was named | e2e `a_file_that_was_committed_later`; cli `git_is_asked_once_...` |
| N2: the same tree is asked twice | cli `git_is_asked_once_...` |
| N2: a tree that Git cannot tell of is left out | cli `git_is_asked_once_...` |
| N2: a submodule is in nobody's way | e2e `a_file_behind_a_submodule_or_a_link`, `a_file_that_was_committed_later`; core `a_file_that_one_of_two_trees_has`, the property |
| N2: a link is in nobody's way | e2e `a_file_behind_a_submodule_or_a_link`; the same two core tests |
| N2: the directories are not asked for | the two e2e tests of the submodule row; core `the_ends_that_are_asked`, `a_question_has_an_end` |
| N2: both trees must have the file | e2e `a_file_that_was_committed_later`, `a_directory_with_a_name_of_signs`; core `a_file_that_one_of_two_trees_has`, the property |
| N3: the ID is whole in the text; no `…` | cli `an_id_of_any_size` (each) |
| N5: the earliest calls are asked for first | cli `the_latest_calls_are_asked_for_first` |
| N5: only the inner of two nested names counts | core `a_call_that_wrote_several_files` |
| N6: without `./` | e2e `a_directory_with_a_name_of_signs`; cli `git_is_asked_once_...` |
| the help lacks one of the limits | cli `the_help_of_why_says_what_can_be_wrong` |

## How I read the specification
- **The 64 KiB** count the names, directories included, without the two bytes of `./`. A path is asked about whole or not at all, so one that does not fit takes no room from an earlier call.
- **The cut ID** is marked with `…` where it is cut. The line "(n bytes left out)" stays the sum of name and summary, as `bytesLeftOut` in the document.
- **The commit that the blame started from** is read as `HEAD` after the search, when no commit was named and there is something to ask.

## Not done / known gaps
- N4 (time for many sessions), as agreed.
- With the directories in the question fewer paths fit into 64 KiB. A path of many long names needs much, because every end has its own directories: 64 levels of 30 characters do not fit even alone. Such a call reads `candidate`.
- What is kept of a transcript is now at most its own IDs and paths once each. Over all sessions of a commit it still adds up.
- Not run: `scripts/gate full`, `nix build`, Linux, a transcript of a real agent.

## Needs a decision
none

## Out-of-scope observations
none beyond those of round 3; its remark on the entry's ID is settled for the text.

# Round 3 (2026-12-27)

The seven points of "Round 3" in the packet are built in `.work/accept-m57b`, on top of `dc82e0e`. The audit's cases B, C2, D and G and its failed call now read `candidate`. Its case A still reads `exact` as its script runs it, because its commit has no `docs/README.md`; §5.7 lists that limit. With that file in the commit it is `candidate`. No file outside the packet's list was needed, and the host's rules for commands are unchanged. Where round 1 or 2 below says otherwise, this part counts.

## What changed
- `crates/core/src/written.rs`: `Call::places` gives the paths by which a call would be a writing call (rules 2 to 5). `Ends` holds what has to be asked about them and decides with the answer (rule 1). Both are pure.
- `crates/cli/src/why/tree.rs` (new): the one question to Git.
- `crates/cli/src/why/search.rs`, `crates/cli/src/why.rs`: collect the calls of all sessions, ask once, take the last call that counts; leave out withdrawn sub-agents.
- `crates/cli/src/blame.rs`: `Printed::committed`, the committer time from what `git blame --porcelain` already printed.
- `crates/cli/src/why/page.rs`, `crates/cli/src/table.rs`: cuts, `bytesLeftOut`, the line about unread sessions, the texts, the help.
- Tests: `crates/core/tests/written.rs`, `crates/cli/tests/cli/{why,table,shapes}.rs`, `crates/cli/tests/json/why.json`, `tests/e2e/tests/why.rs`.

**The Git command** is `git ls-tree -z --full-tree <commit> -- <ends>`, which the host already allows. I did not take `cat-file --batch-check`: in a partial clone it says `missing` for a file of the commit whose content is not here, and `why` would then say `exact` wrongly. If `ls-tree` fails, every end counts as a file, so nothing is claimed.

## The seven points

| Point | Test |
|---|---|
| 1. Table length | `crates/cli/tests/cli/table.rs`, 29 |
| 2. The file | e2e `a_file_with_the_same_name_in_another_directory` (both Gits; same path with only one of the two in the commit, and a worktree that is gone, stay `exact`), `a_file_with_the_same_name_that_a_partial_clone_lacks`; core `a_file_with_the_same_name_in_a_directory`, `the_ends_that_are_asked`, `a_question_has_an_end`; cli `git_is_asked_once_for_the_files_of_the_commit` |
| 2. Which of several files | e2e `a_patch_of_two_files`; core `a_call_that_wrote_several_files` |
| 2. The text taken away | e2e `a_deleted_file_was_not_written` (both cases of F2); core `a_file_that_was_deleted` |
| 2. The time | e2e `a_call_after_the_commit` (also the same second, and no time), `a_call_before_an_amended_commit` (stays `exact`); core `a_call_that_was_too_late_or_failed`; unit `the_time_of_a_commit` |
| 2. The end | e2e `a_call_that_failed` (failure and cancelled do not count; pending, none and success do); the same core test |
| 2. Second implementation | core `any_call_has_the_answer_of_the_specification` (200,000 calls, all five rules, files from the generated call; it counts that each rule alone decides at least 50 cases); cli `any_transcript_that_is_read_has_an_answer` |
| 3. Withdrawn sub-agent | e2e `a_sub_agent_that_somebody_unlinked` |
| 4. `exact` with an unread session | e2e `an_exact_answer_says_what_could_not_be_read`; cli `the_document_of_why_is_that_of_the_example` |
| 5. Cuts and whole seconds | e2e `a_name_and_a_summary_of_any_size` (3 MB each) |
| 6. Help | cli `the_help_of_why_says_what_can_be_wrong` |
| 7. Files outside the list | none needed |

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`). The first run was red: clippy refused an escape in a unit test of mine. I rewrote that literal and ran the whole gate again.
- end-to-end package after `cargo build --workspace --locked`: 24 test programs, 428 passed, none failed. The first run had one failure, in a check that I had just added to the partial-clone test (below). The checksums of all changed files are those of these two last runs.
- mutation check, `cargo mutants` on `written.rs`: 75 mutants, 68 caught, 6 do not compile, 1 timeout, none missed. The timeout is an endless loop (the walk pushes the same array again).
- **Seen failing before the code**: the nine e2e tests of points 2 to 5 in the table except `a_call_before_an_amended_commit`, each for the missing rule; the six new core tests and the property, against a stand-in with the behaviour of round 2.
- **Written with or after the code, so seen red only by a break**: `git_is_asked_once_for_the_files_of_the_commit`, `the_time_of_a_commit`, `the_files_that_git_prints`, the help test, `a_call_before_an_amended_commit`. The changed members of `why.json` as well.
- **A test of mine that did not test what it said**: the partial-clone test had the same text in both files. That is one object in Git, so nothing was missing, and the break "`cat-file` instead of `ls-tree`" passed. The texts now differ, the test checks which object is missing, and that break turns it red with a wrong `exact`.

Breaks by hand, each put back (checksums compared):

| Break | Red |
|---|---|
| rule 1: a longer end that the commit has does not matter | both same-name e2e tests; core: 4 tests and the property |
| rule 2: any text of a call with several files counts | core `a_call_that_wrote_several_files`, the property; the second form also e2e `a_patch_of_two_files` |
| rule 3: a deleted file is a text like any other | e2e `a_deleted_file_was_not_written`; core `a_file_that_was_deleted`, the property |
| rule 4: a later call counts; a call in the same second does not | e2e `a_call_after_the_commit`; core `a_call_that_was_too_late_or_failed`, the property (each break) |
| rule 4: the author's time instead of the committer's | e2e `a_call_before_an_amended_commit`; unit `the_time_of_a_commit` |
| rule 5: a failed call counts | core `a_call_that_was_too_late_or_failed`, the property |
| rule 5: a cancelled call counts | e2e `a_call_that_failed` |
| an end without an answer is no file | core `the_ends_that_are_asked`; cli `git_is_asked_once_...` |
| 65 ends are asked | core `the_ends_that_are_asked` |
| `cat-file` instead of `ls-tree` | e2e, the partial-clone test |
| a directory counts as a file | unit `the_files_that_git_prints` |
| Git is asked for each call | cli `git_is_asked_once_...` |
| the first call, not the last | e2e `the_last_call_of_the_last_session` and three more |
| point 3: a withdrawn sub-agent is looked at | e2e `a_sub_agent_that_somebody_unlinked` |
| point 4: nothing is said | e2e `an_exact_answer_says_what_could_not_be_read` |
| point 5: the name is not cut; the sum lacks the name's bytes | e2e `a_name_and_a_summary_of_any_size` |
| point 5: parts of a second | cli `the_document_of_why_is_that_of_the_example` |
| point 6: the sentence is changed | cli `the_help_of_why_says_what_can_be_wrong` |

Copies of the audit's `probe.sh` and `pr2.sh` ran against the new program. Beside the results above: 6 MB of name and summary print 637 bytes; a transcript of 26.7 MiB takes 1.5 s on the loaded machine (debug build). The limits that §5.7 lists (context of a patch, part of a line, old and new text in one string) still read `exact`. The audit's case with a line that begins with `- ` did not run: its `printf` refuses the text.

## How I read the specification
- **Relative paths**: one that is equal to the blamed path names the file; a longer relative one names nothing, as in round 1 (FORMATS §5.1 says that `files` are absolute).
- **Ends that cannot be asked** count as files, so the path names nothing: over 4,096 bytes, with a NUL, with an empty part, `.` or `..`, and those whose first character is `-` or `:`, which Git would read as an option or a pattern.
- **All ends together** are at most 64 KiB, so that they fit on a command line. The latest calls are asked first; a path beyond that names nothing. §5.7 does not have this limit; please add it or tell me another.
- **A sub-agent of a withdrawn sub-agent** is still looked at, because point 3 speaks only of a session whose own pair was withdrawn.
- **`bytesLeftOut`** of `tool` counts name and summary together; the text form prints one line for both.

## Not done / known gaps
- Not run: `scripts/gate full`, `nix build`, Linux, a transcript of a real agent.
- All transcripts of the sessions are now read, where the first match ended the search before. Without that the count of unread sessions would be wrong.
- What the rules cost, all in the direction of `candidate`: a patch that changes and renames a file has its text below the old path, so lines of the new path are not placed; text that one patch moves from one file to another is refused, because it is also old text of the same call; a commit made with a clock that is behind, or with an older committer date, loses its calls.
- `git add -N crates/cli/src/why/tree.rs` is needed before `nix build` sees the new file.

## Needs a decision
none. Everything in D79 and §5.7 could be built as written; the 64 KiB above is the one thing that I added.

## Out-of-scope observations
- The ID of an entry comes from the transcript and is printed whole, in the text and in `tool.entry`. It has no limit, as the name had none.
- `Code::pathspec` (`crates/cli/src/code.rs`) uses `:(literal)`. By reading only: Git takes that as a plain name when the user has set `GIT_LITERAL_PATHSPECS`. Not tried.
- The e2e tests of `why` now date their calls before the harness's first commit, because of rule 4. Tests of a later packet that expect `exact` have to do the same.

# Round 2 (2026-12-27)

The four points of "Round 2" in the packet are built. A line that a call only replaced and a person put back is now `candidate`, `no tool call matches`. Nothing is open for a decision. Where round 1 below says otherwise (its "Needs a decision", the `exact` in its last trial case, the remark on `footprint.rs`), this part counts.

## What changed
- `crates/core/src/written.rs`: the rule of D74 is in `Call::wrote`, so `export` gets it with the same function. A string under one of the four names is not searched, and a call that has the block whole in one is no writing call for that block.
- `crates/cli/src/why/page.rs`: `parent` (`{key, id}`) in `session` and in each of `sessions`, after `state`. It is the parent that the text form already named.
- `tool.name` was already left out when the transcript has none; the specification now says so. `transcript --fetch` stays in the text. Neither needed a change.
- Tests: `crates/core/tests/written.rs`, `tests/e2e/tests/why.rs`, `tests/e2e/tests/footprint.rs` (`why` twice in the list of commands), `crates/cli/tests/cli/why.rs`, `crates/cli/tests/cli/shapes.rs`, `crates/cli/tests/json/why.json`.

**Readings of D74 that you may want to know**
- *Text in pieces*: everything below one of the four names is old text, also in an array or an object there (`"old_string": ["a", "b"]`). The specification speaks of "a string under a key"; I took the reading that never says more than is known.
- *Several edits in one call*: when one edit takes the block away and another one of the same call puts it in, the call is no writing call for it. So a line that one call moves within a file is not credited to that call. This follows the words of §5.7.
- *How old text is compared*: like any argument, as it is or without one leading `+`.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, first run). No code changed after it (checksums compared).
- end-to-end package after `cargo build --workspace`: 349 passed, none failed (347 of round 1 and the two new ones). That includes `footprint.rs` with `why` in its list.
- mutation check of `written.rs` (same command as in round 1): 42 mutants, 36 caught, 6 do not compile, none missed.
- **Seen failing before the code**, each for the missing rule or the missing `parent`:

| Test | What it holds |
|---|---|
| core `the_text_that_a_call_takes_away` | a replaced line; lines that the new text repeats; the added line alone and with its neighbours |
| core `the_old_text_in_an_array_of_edits` | one edit of several, in both orders; text in pieces |
| core `the_names_of_the_old_text` | 13 spellings of the four names; 13 other names, which are still searched (the limit that §5.7 states) |
| core `any_arguments_have_the_answer_of_the_specification` | 60,000 inputs; the second implementation has the rule, and the test counts that enough cases have the block in an old and in a new text |
| cli `any_transcript_that_is_read_has_an_answer` | 4,000 changed transcripts through the real readers |
| cli `the_document_of_why_is_that_of_the_example` | `parent` in both places |
| e2e `a_replaced_line_that_somebody_put_back` | your trial case, text and document whole |
| e2e `an_edit_that_repeats_the_lines_of_an_earlier_call` | the earlier call is named, in the same session and in an earlier one |
| e2e `a_line_of_a_sub_agent` | `parent` for each level, none for the session that nobody started |

- **Not seen failing**: `no_command_changes_the_code_repository` with `why` in its list. It passed at once, because the command already changed nothing.
- In `why.json` I wrote the three `parent` members by hand before the code. The snapshot ID and the size (18 bytes more) are the program's own output: the test's transcript now has a parent in its first line.
- Breaks by hand, each put back (checksums compared):

| Break | Caught by |
|---|---|
| old text is searched like any other | core: the three new tests and the property |
| old text is skipped, but does not refuse the call | core `the_text_that_a_call_takes_away`, `the_old_text_in_an_array_of_edits`, the property |
| the first new text ends the search | the same three |
| what is nested under an old name is not old | core `the_old_text_in_an_array_of_edits`, the property |
| underscores count | core: the three new tests and the property |
| capitals count | core `the_names_of_the_old_text`, the property |
| one of the four names is wrong | the same two |
| no `parent` in the document | cli `the_document_of_why_is_that_of_the_example` |

Hand trial (built binary, repository under `mktemp -d`, invented transcripts, empty home). The commit in the documents is cut here:

```
$ gitregister why src/sum.rs:2
exact

src/sum.rs:2
  commit      395ce1a34e02  Do not overflow
  session     my-agent:helper  My-Agent m-1  2026-12-26 10:05 UTC  2 steps in 7 s  started by my-agent:main
  tool        Edit  2026-12-26 10:05 UTC  entry 2, line 3
  prompt      Make add saturate in src/sum.rs

'gitregister transcript my-agent:helper' prints the whole session.
[status 0]

$ gitregister why --json src/sum.rs:2
{"path":"src/sum.rs","line":2,"result":"exact","commit":{...},"session":{"key":"my-agent:helper","id":"108bc6a62bb46eb7b73216a5b1a9039546dd2807b9c831d966c983826e707372","parent":{"key":"my-agent:main","id":"0412cc66a99d9ae8f413f68786c1a306b4ea173f385d3f5e40eb008c26a7dff4"}},"sessions":[{"key":"my-agent:main","id":"0412cc66a99d9ae8f413f68786c1a306b4ea173f385d3f5e40eb008c26a7dff4","state":"here"},{"key":"my-agent:helper","id":"108bc6a62bb46eb7b73216a5b1a9039546dd2807b9c831d966c983826e707372","state":"here","parent":{"key":"my-agent:main","id":"0412cc66a99d9ae8f413f68786c1a306b4ea173f385d3f5e40eb008c26a7dff4"}}],"tool":{"name":"Edit","at":"2026-12-26T10:05:09Z","entry":"3"},"prompt":{"text":"Make add saturate in src/sum.rs","bytesLeftOut":0,"entry":"2"},"mayBeIncomplete":false,"queueNotRead":false}
[status 0]

--- a line that a call only replaced, and that a person put back
$ gitregister why src/kept.rs:1
candidate

src/kept.rs:1
  reason      no tool call matches
              It may be a person's or a formatter's line, or a shell command made it.
  commit      f56a42e18b39  Keep it
  session     my-agent:old  my-agent  2026-12-26 11:00 UTC  1 step in 0 s
[status 0]

$ gitregister why --json src/kept.rs:1
{"path":"src/kept.rs","line":1,"result":"candidate","reason":"no tool call matches","commit":{...},"sessions":[{"key":"my-agent:old","id":"d8a58244051d88bc987398fd50ec5f79e326f985912e2dda43868ab5dc4cdf50","state":"here"}],"mayBeIncomplete":false,"queueNotRead":false}
[status 0]

--- a line that a later edit repeats, and the one that it adds
$ gitregister why src/list.txt:1
exact

src/list.txt:1
  commit      1346d684b374  A list
  session     my-agent:ctx  my-agent  2026-12-26 12:01 UTC  4 steps in 1 min 5 s
  tool        Write  2026-12-26 12:00 UTC  entry 2, line 3
  prompt      Start the list

'gitregister transcript my-agent:ctx' prints the whole session.
[status 0]

$ gitregister why src/list.txt:2
exact

src/list.txt:2
  commit      1346d684b374  A list
  session     my-agent:ctx  my-agent  2026-12-26 12:01 UTC  4 steps in 1 min 5 s
  tool        Edit  2026-12-26 12:01 UTC  entry 4, line 5
  prompt      Add a second entry

'gitregister transcript my-agent:ctx' prints the whole session.
[status 0]
```

## Not done / known gaps
- Not run: `scripts/gate full`, `nix build`, Linux, a transcript of a real agent. Speed was not measured.
- A call now has all its arguments read before it counts; before, the first match ended the search. The work stays bounded by the size of the transcript.

## Needs a decision
none

## Out-of-scope observations
none beyond those of round 1

# Round 1

Two things need you before users see this: `why` can say `exact` for a line that a call only *replaced* (shown in the hand trial), and it names `transcript --fetch`, which does not exist yet. Both follow the specification as written; see "Needs a decision".

### What changed
- `crates/core/src/written.rs` (new), `crates/core/src/lib.rs`: `Call::wrote(path, block)`, the matcher; `line_block(blame, line)`, the block rule, with the constants 12 and 2 named once; `with_started(linked, started)`, the family, three levels. The matcher does not apply the 12-byte rule, because `export` must not have it (FORMATS §9).
- `crates/cli/src/why.rs`, `why/search.rs`, `why/page.rs` (new): the command, the search through the transcripts, the output.
- `crates/cli/src/blame.rs`, `blame/git.rs`, `blame/page.rs`: the first half of `blame` (path, commit, the one Git call, its errors) is now `blame::ask`, which both commands use. What `blame` prints is unchanged. **`blame.rs` itself is not literally in the file list** (`blame/**` is); the shared code was in it.
- `crates/cli/src/table.rs`, `lib.rs`: the row and the wiring. `why` is in `help --all` and not in the short list (§7.5 does not name it).
- Tests: `crates/core/tests/written.rs`, `crates/cli/tests/cli/why.rs`, `crates/cli/tests/json/why.json` and `tests/e2e/tests/why.rs` are new; `why` was added to the shared tests `table.rs`, `ranges.rs`, `shapes.rs`, `went/history.rs`, `main.rs`.

**Choices the specification leaves open**
- *Order of the reasons*: not committed; no link; no linked session has its transcript here; line too short; no call matches. A call found in a sub-agent's transcript is `exact` also when the transcript of the linked session is not here.
- *CR*: one CR at the end is ignored on the line of the file too, not only on that of the argument. Otherwise no line of a file with CRLF could ever be `exact`.
- *Whole lines*: what follows the last line feed of an argument is a line only when something stands there.
- *Short line*: all neighbours that qualify are added, not only as many as are needed.
- *Prompt in force*: a prompt of blanks alone is passed over.
- *Start of a session*: the end, when the transcript states no start; then the key.
- *`mayBeIncomplete`* is true exactly when the text form has a note: a newer record, a register too large to be read whole (so sub-agents were not looked at), or a shallow clone that ends at the blamed commit.
- *`tool.name`* is left out when the transcript has none. FORMATS §8 does not mark it as optional.

### Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, first run). No code changed after it: the breaks below were restored and the checksums of the four product files compared.
- end-to-end package after `cargo build --workspace`: 347 passed, none failed.
- Tests by acceptance point:

| Point | Test |
|---|---|
| 1 | core `a_write_of_the_whole_file`, `an_edit_whose_new_text_has_the_line`, `a_patch_with_the_lines_that_it_adds`, `a_call_that_wrote_another_file`, `a_block_that_no_argument_has_whole` (split text; four of five lines), `lines_that_end_with_cr`, `an_argument_deep_inside` (60 levels, and 5,000 built by hand), `a_short_line_has_its_neighbours`, `a_neighbour_of_another_commit_is_none`, `the_sessions_that_were_started`. Properties: `any_arguments_have_the_answer_of_the_specification` (60,000 inputs against a plain second implementation), `any_line_has_a_block_of_its_own_commit` (20,000), and cli `any_transcript_that_is_read_has_an_answer` (4,000 changed transcripts of all four formats, through the real readers) |
| 2 | e2e `every_answer_and_every_reason`: three answers, ten reasons, text and document compared whole; Git 2.56.1 with SHA-256 and Git 2.34.8 with SHA-1. Also `several_sessions_have_one_reason`, `the_last_call_of_the_last_session` |
| 3 | e2e `a_brace_is_known_by_its_neighbours` |
| 4 | e2e `a_line_of_a_sub_agent` (also the fourth level, which is not looked at) |
| 5 | e2e `a_line_with_a_secret_is_a_candidate_at_most` |
| 6 | every e2e test of `why` that checks an answer whole runs it with `register_watched`, the footprint check. `footprint.rs` is not in my file list, so `why` is not in its list of commands |
| status 2 | e2e `what_is_no_line_is_refused` |

  Also: a renamed file, a shallow clone, a withdrawn link, one Git blame for each question, newer records, a register over the limits, a capture at every point of the query, Claude Code's own format with a refused call.
- **Seen failing before the code**: all 12 core tests (against functions that answer nothing) and all 9 end-to-end tests ("there is no command 'why'"). **Not seen failing before the code**: the tests in `crates/cli/tests/cli/why.rs` and the example `why.json`, which I wrote after it. The example is the program's own output, which I read against FORMATS §8.
- mutation check of `written.rs`: `cargo mutants --package register-core --file crates/core/src/written.rs -- --test written`: 35 mutants, 29 caught, 6 do not compile, none missed. I ran the tool directly with the one test file, not through `scripts/qa/mutants.sh`.
- breaks by hand, each put back:

| Break | Caught by |
|---|---|
| 12 bytes -> 11 | core `a_short_line_has_its_neighbours` |
| 2 neighbours -> 3 | the same, and `any_line_has_a_block_of_its_own_commit` |
| 3 levels -> 4 | core `the_sessions_that_were_started` |
| `+` taken off line by line, not for the whole block | core `a_patch_with_the_lines_that_it_adds`, `any_arguments_have_the_answer_of_the_specification` |
| a file whose name only ends alike | core `a_call_that_wrote_another_file` |
| the first session with a call, not the last | e2e `the_last_call_of_the_last_session` |
| the name of the file today, not in the commit | e2e `a_line_that_came_from_another_name` |
| sub-agents count as linked for the reason | e2e `a_line_of_a_sub_agent` |
| no second reading when a capture came between | cli `a_capture_during_the_query_is_waited_out` |
| a register over the limits is not said | cli `a_register_over_the_limits_is_said` |
| the bytes left out of a prompt are not said | e2e `the_last_call_of_the_last_session` |

Hand trial (built binary, repository under `mktemp -d`, invented transcripts, empty home). Line 2 was written by the sub-agent `helper` of `main`; line 5 by hand; line 6 is not committed:

```
$ gitregister why src/sum.rs:1
exact

src/sum.rs:1
  commit      3939d1f3675e  Add a sum
  session     my-agent:main  My-Agent m-1  2026-12-26 10:05 UTC  3 steps in 5 min
  tool        Write  2026-12-26 10:00 UTC  entry 2, line 3
  summary     Write the sum
  prompt      Write a function that adds two numbers.

'gitregister transcript my-agent:main' prints the whole session.
[status 0]

$ gitregister why src/sum.rs:2
exact

src/sum.rs:2
  commit      38f075d978f3  Do not overflow
  session     my-agent:helper  My-Agent m-1  2026-12-26 10:05 UTC  2 steps in 7 s  started by my-agent:main
  tool        Edit  2026-12-26 10:05 UTC  entry 2, line 3
  prompt      Make add saturate in src/sum.rs

'gitregister transcript my-agent:helper' prints the whole session.
[status 0]

$ gitregister why src/sum.rs:3
candidate

src/sum.rs:3
  reason      line too short
              With its neighbours of the same commit it has fewer than 12 bytes that are not blanks.
  commit      3939d1f3675e  Add a sum
  session     my-agent:main  My-Agent m-1  2026-12-26 10:05 UTC  3 steps in 5 min
  session     my-agent:helper  My-Agent m-1  2026-12-26 10:05 UTC  2 steps in 7 s  started by my-agent:main
[status 0]

$ gitregister why src/sum.rs:4
candidate

src/sum.rs:4
  reason      no tool call matches
              It may be a person's or a formatter's line, or a shell command made it.
  commit      38f075d978f3  Do not overflow
  session     my-agent:main  My-Agent m-1  2026-12-26 10:05 UTC  3 steps in 5 min
  session     my-agent:helper  My-Agent m-1  2026-12-26 10:05 UTC  2 steps in 7 s  started by my-agent:main
[status 0]

$ gitregister why src/sum.rs:5
candidate

src/sum.rs:5
  reason      no tool call matches
              It may be a person's or a formatter's line, or a shell command made it.
  commit      38f075d978f3  Do not overflow
  session     my-agent:main  My-Agent m-1  2026-12-26 10:05 UTC  3 steps in 5 min
  session     my-agent:helper  My-Agent m-1  2026-12-26 10:05 UTC  2 steps in 7 s  started by my-agent:main
[status 0]

$ gitregister why src/sum.rs:6
unavailable

src/sum.rs:6
  reason      not committed
[status 0]

$ gitregister why HEAD~1 src/sum.rs:2
exact

src/sum.rs:2
  commit      3939d1f3675e  Add a sum
  session     my-agent:main  My-Agent m-1  2026-12-26 10:05 UTC  3 steps in 5 min
  tool        Write  2026-12-26 10:00 UTC  entry 2, line 3
  summary     Write the sum
  prompt      Write a function that adds two numbers.

'gitregister transcript my-agent:main' prints the whole session.
[status 0]

$ gitregister why --json src/sum.rs:2
{"path":"src/sum.rs","line":2,"result":"exact","commit":{"id":"38f075d978f3b0a1deadef51849a97d17f78a28a","subject":"Do not overflow","isHere":true,"sessions":[{"key":"my-agent:main","id":"0412cc66a99d9ae8f413f68786c1a306b4ea173f385d3f5e40eb008c26a7dff4","provider":{"kind":"my-agent","agent":"My-Agent","model":"m-1"},"startedAt":"2026-12-26T10:00:00Z","endedAt":"2026-12-26T10:05:00Z","steps":{"prompts":2,"tools":1,"responses":0},"title":"Write a function that adds two numbers.","transcript":{"state":"here","snapshot":"9288542419cc1cbb69524404236e5486a937f36bbb352638f64780f9051ace26","bytes":768,"format":"generic-jsonl","otherSnapshots":[],"scrubbedSnapshots":[]},"diverged":false,"mayBeIncomplete":false,"links":[{"kind":"manual","evidence":[],"at":"2026-12-26T23:25:34Z","observations":1}],"withdrawn":false,"withdrawals":[],"firstPrompt":{"text":"Write a function that adds two numbers.","bytesLeftOut":0}}],"named":[],"mayBeIncomplete":false},"session":{"key":"my-agent:helper","id":"108bc6a62bb46eb7b73216a5b1a9039546dd2807b9c831d966c983826e707372"},"sessions":[{"key":"my-agent:main","id":"0412cc66a99d9ae8f413f68786c1a306b4ea173f385d3f5e40eb008c26a7dff4","state":"here"},{"key":"my-agent:helper","id":"108bc6a62bb46eb7b73216a5b1a9039546dd2807b9c831d966c983826e707372","state":"here"}],"tool":{"name":"Edit","at":"2026-12-26T10:05:09Z","entry":"3"},"prompt":{"text":"Make add saturate in src/sum.rs","bytesLeftOut":0,"entry":"2"},"mayBeIncomplete":false,"queueNotRead":false}
[status 0]

$ gitregister why src/sum.rs:9
gitregister: Git cannot blame 'src/sum.rs'. Git says: fatal: file src/sum.rs has only 6 lines
[status 2]

$ gitregister why src/sum.rs
gitregister: 'src/sum.rs' names no line: give the file, a colon and the number of the line, counted from 1, such as src/main.c:12. Run 'gitregister help why'.
[status 2]

--- a line that a call only replaced, and that a person put back
$ gitregister why src/kept.rs:1
exact

src/kept.rs:1
  commit      d74fe65d4587  Keep it
  session     my-agent:old  my-agent  2026-12-26 11:00 UTC  1 step in 0 s
  tool        Edit  2026-12-26 11:00 UTC  entry 1, line 2
  prompt      none before the call

'gitregister transcript my-agent:old' prints the whole session.
[status 0]
```

### Not done / known gaps
- Speed was not measured (the machine was at load 40 to 80). One transcript is held in memory at a time, and the search stops at the first session, from the last, that has a call.
- Not run: `scripts/gate full`, `nix build`, Linux, and a transcript of a real agent. `nix build` needs the new files staged.
- `why` for a file whose five lines are together over Git's output limit is refused with "Its lines are too long for this command."; no test reaches that sentence.

### Needs a decision
1. **`exact` for a line that a call only replaced.** The rule takes any argument, so the old text of an edit counts too. The last case of the trial shows it: the call replaced `let kept = "by a person";`, the person put it back, and the answer is `exact`. In the same way, unchanged context that an edit repeats in its new text is credited to the call. REQ-QUERY-004 says "never more certain than the evidence". Telling old text from new needs either argument names (`old_string` and the like, which D53 avoids) or a rule such as: a block that stands in one argument of a call and is missing from another that shares lines with it is not `exact`. I recommend deciding this before `export` (M5-8), which will claim `ai` by the same function. I built the rule as it is written.
2. **`transcript <key> --fetch` does not exist yet** (M4-5a). Until it lands, the line that `why` prints for a transcript that is not here is refused with "'transcript' has no option '--fetch'" (I ran it). The specification and the packet both name it, so it is printed. Either M4-5a lands before a release, or that one line in `why/page.rs` (`missing`) waits for it.
3. **The parent of a sub-agent is only in the text form.** FORMATS §8 gives `session` as `{key, id}` and `sessions` as `{key, id, state}`, so a program that reads `--json` sees a sub-agent as if it stood alone, against REQ-CAPTURE-010. I recommend an optional `parent` (`{key, id}`) in `session` and `sessions`. I added no key.

### Out-of-scope observations
- A generic transcript can have `files` on a call with status `failure`; the matcher follows `files` and does not look at the status. The readers of Claude Code, Codex and Antigravity leave `files` empty for a failed call.
- A session that a person unlinked from the commit is still looked at when a linked session started it, because step 2 of §5.7 follows the parents alone.
- `docs/spec/FORMATS.md` §8 has no `historyIsCut` for `why`, as `blame` has; a shallow clone sets `mayBeIncomplete` here.
