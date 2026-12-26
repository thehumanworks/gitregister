PACKET: M5-3-blame
STATUS: done
REQS: REQ-QUERY-003, REQ-STORE-004, REQ-QUERY-006, REQ-NFR-008, REQ-NFR-009, REQ-NFR-005, REQ-NFR-007, REQ-LINEAGE-002, REQ-INST-005

## What changed
- `crates/core/src/blame.rs` (new), `crates/core/src/lib.rs`: the pure parser of `git blame --porcelain`. It gives the runs of lines with commit, place and path, and the text of each line; or an error that names the line of Git's answer and never its content.
- `crates/host/src/code_commands.rs`: `blame` runs in the one form of §7.1, and `rev-list --objects` in the one form that lists what is missing. Every other `rev-list --objects…` on the user's repository is now refused; nothing used one.
- `crates/cli/src/blame.rs`, `blame/git.rs`, `blame/path.rs`, `blame/page.rs` (new): the command, its two Git calls, the path from the top of the repository, and the output.
- `crates/cli/src/code.rs`: the sentence for a Git that would fetch is shared with `sessions --path`; four functions are now public inside the crate.
- `crates/cli/src/table.rs`, `help.rs`, `lib.rs`: the row, `-L`, and the wiring.
- `crates/render/src/terminal.rs`: `Safe::line` escapes as `Safe::escape` does and keeps tabs.
- Tests: see below. `crates/cli/tests/json/blame.json` is the example of the document.

What a line looks like (the first column is 13 wide, so that "not committed" fits):

```
bfc60a6b5bf1  (1 claude-code ~1        2) use register_kernel::limits::MAX_TIME;
not committed (-                       3) changed
```

**Choices the specification leaves open:**
- *Shallow clone.* I do not use the `boundary` mark in Git's answer. With `blame.showRoot=true` in the user's settings Git leaves it out, and `historyIsCut` would then be false. Instead, in a shallow clone alone, Git is asked which of the blamed commits have no parent here (`rev-list --no-walk --max-parents=0 --stdin`). It is the same set of commits, whatever the setting.
- *A hunk* joins two groups of Git when the commit, the path and both line numbers go on. Git splits such a run when `blame.ignoreRevsFile` marks only some of its lines.
- *The arguments in the table.* The parser (not in my file list) takes required arguments first. So the row has `<file>` and then `[<rev>]`, and the help prints an optional one before the required one: `blame [<rev>] <file>`.
- *Git's own error text is not shown.* The message says what is likely and to run `git blame` with the same arguments.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, first run, 26 minutes at load 57 to 71). Only this report changed afterwards.
- end-to-end package after `cargo build --workspace`, with both Gits: 245 passed, none failed.
- tests added, by acceptance point ("both" = Git 2.56.1 and 2.34.8):

| Point | Test |
|---|---|
| 1 | e2e `the_blame_of_a_file`, `a_bare_repository_needs_a_commit` (both, SHA-1 and SHA-256; text and document compared whole; also a linked worktree) |
| 2 | e2e `the_settings_of_the_user_apply` (both; the commit of each line equals `git blame --line-porcelain`) |
| 3 | e2e `a_blame_writes_nothing_and_starts_no_program` (both): every file of the Git directory, the index included, by content and time, and every ref. `a_partial_clone_is_not_completed_by_a_blame` (both): the number of missing objects before and after |
| 3a | e2e `a_long_subject_and_a_long_line` (both) |
| 4 | core `any_bytes_give_an_answer_or_an_error` (45,000 generated inputs), `an_answer_of_another_form_is_refused`, `an_answer_that_ends_early_is_noticed` and four more; cli `what_git_really_prints_is_read` (both): 13 kinds of blame of the fixtures and 4 names that Git puts in quotes; the lines equal those of `--line-porcelain` |
| 5 | e2e `everything_but_a_tab_is_escaped`; render `a_line_of_a_file_keeps_its_tabs_and_no_other_control` (every character of Unicode) |
| daemon | e2e `a_blame_starts_no_daemon` (both) |
| program in `core.fsmonitor` | in the test of point 3 (both) |
| pipe in `mailmap.file` | e2e `a_pipe_as_the_mailmap_is_not_read` (both, bound of 60 s) |
| shallow | e2e `a_shallow_clone_says_where_its_history_ends` (both) |
| host | `a_blame_and_the_list_of_what_it_lacks_run_in_one_form`: 7 accepted commands, 58 refused, on the real and the fake host |
| no commit yet, other mistakes | e2e `what_cannot_be_blamed_is_said` (both) |

  Also: a file with 1,100 commits, each looked up once (`each_commit_is_looked_up_once`); records of a newer version; an answer over 256 MiB; the words for each case of a partial clone.
- The tests were written first. The host, core and end-to-end tests failed before the code (`NotReading`, empty answers, "there is no command 'blame'"). Not seen failing before the code: the tests in `crates/cli/tests/cli/blame.rs`, the unit tests beside the code, and the render test of `Safe::line`. They came with or after it.
- mutation check: `scripts/qa/mutants.sh --file crates/core/src/blame.rs`: 43 mutants, 37 caught, 6 do not compile, none missed. By hand:

| Break | Caught by |
|---|---|
| no `core.fsmonitor=false` (host and cli) | `a_blame_starts_no_daemon`, `a_blame_writes_nothing_and_starts_no_program` |
| no `--no-textconv` (host and cli) | `a_blame_writes_nothing_and_starts_no_program` |
| `mailmap.file` not emptied | `a_pipe_as_the_mailmap_is_not_read` |
| `ends_at` always false; or without `--max-parents=0` | `a_shallow_clone_says_where_its_history_ends` |
| no refusal for a Git that would fetch | `a_partial_clone_is_not_completed_by_a_blame` |
| no refusal of a bare repository without `<rev>` | `a_bare_repository_needs_a_commit` |
| the path of `rev-list` as a pattern | nothing at first; now `a_partial_clone_is_not_completed_by_a_blame` |

- The daemon test ends with `git fsmonitor--daemon stop` in its own repository, not with a process ID: Git asks the daemon of that directory alone. After the first break, which does start a daemon, only the three old processes were left (31948, 31950, 31951, not touched).

## Not done / known gaps
- A pipe named `.mailmap`, or named by `core.attributesFile` or `blame.ignoreRevsFile`, makes Git wait (decided: known limit).
- In a partial clone the missing versions are looked for under the path that was asked for. When only a version under an earlier name is missing, the message says that this can be so and names none.
- A path that is not UTF-8 is refused, as in every command. With two arguments the message can call the commit `<file>`.
- `-L2,3` without the space is refused.
- The whole answer of Git is held in memory (at most 256 MiB), and the text form as well. Nothing is written before all of it is known.
- The daemon test was run on macOS only.
- The parser cannot see that an answer was cut off exactly between two groups. The command relies on Git's exit status for that.

## Needs a decision
none

## Out-of-scope observations
- `gitregister show -- --output=x` and `log -- --output=x` answer that `git rev-list` "was not run … This is a bug of gitregister". The host looks for `--output` also after `--end-of-options`, where it is a name. Nothing unsafe happens; only the message is wrong. `blame -- --output=x <file>` says the same.
- The lines that explain `~` and `?` are now in `log/page.rs` and in `blame/page.rs`, and so are the few lines that fill the sessions column. `log/page.rs` was not in my file list. One place for both would be better when somebody has both files.
- The host sets `GIT_NO_REPLACE_OBJECTS`, so a user with `refs/replace` can get another commit for a line than their own `git blame` names. I did not try it.

# Round 2 (audit of 2026-12-25)

PACKET: M5-3-blame
STATUS: done
REQS: REQ-NFR-008, REQ-QUERY-003, REQ-INST-005, REQ-NFR-009

## What changed
1. **Memory (MAJOR).** `crates/core/src/blame.rs` holds each distinct path once, and the hunks share it, also between commits. `crates/cli/src/blame/page.rs` leaves `originalPath` out when it equals `path`. `crates/cli/src/blame.rs` refuses a document whose `originalPath` values have more than 16 MiB together, right after Git's answer is parsed and before any commit is looked up.
2. **Git's words.** `crates/cli/src/blame/git.rs`: our sentence has no guess any more. The first line of Git's words follows, escaped and cut at 300 bytes as printed. This holds for every failed blame, also where our sentence names what a partial clone lacks. If Git says nothing, the sentence advises to run `git blame`.
3. **Help.** `crates/cli/src/table.rs`: settings count as the configuration files have them, and replaced objects are not followed.

The audit's repository (a name of 100,000 bytes, 4,000 old lines, a new line after each), largest resident memory with Git 2.56.1:

| Command | Before | Now |
|---|---|---|
| `gitregister blame f` | 470 MB | 10.4 MB |
| `gitregister blame --json f` | 1,738 MB | 10.4 MB, refused with status 2 |
| `git blame --porcelain f` | 11 MB | |

The words now:

```
gitregister: Git cannot blame 'src/parse.txt'. Git says: fatal: file src/parse.txt has only 6 lines
gitregister: the paths that lines of 'f' had in earlier commits take more than 16 MiB, the most that one document has. Name some of the lines, such as -L 1,100, or run 'git blame --porcelain' with the same arguments.
```

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, one run at the end). Only this report changed afterwards.
- end-to-end package after `cargo build --workspace`, with both Gits: 263 passed, none failed. The test of the help came after that run; `blame.rs` with it passes (16).
- tests added or changed:

| Point | Test |
|---|---|
| 1 | core `a_path_is_held_once`: counts the bytes at distinct places in memory, for 20,000 generated answers, the audit's case in small, and nine commits with one path |
| 1 | cli `a_document_has_a_limit_for_repeated_paths`: exactly 16 MiB is printed, one byte more is refused before a commit is looked up, and the text form still works |
| 1 | e2e `a_long_name_in_many_hunks` (both Gits; the audit's name with 200 old lines). The e2e documents and `blame.json` now have no `originalPath` that equals `path` |
| 2 | cli `the_first_line_of_git_is_passed_on` (11 answers of Git and an empty one), `what_a_blame_lacks_is_said` |
| 2 | e2e `what_cannot_be_blamed_is_said` (`-L 0,3`, `-L 3,0`, too few lines, an untracked file, a directory, two bad `blame.ignoreRevsFile`), `a_lost_version_of_a_file`, `a_partial_clone_is_not_completed_by_a_blame` (both Gits; in a partial clone only the new one is asked) |
| 3 | e2e `what_differs_from_git_blame_is_in_the_help` (both; also that the command does what the help says) |

- Tests first: all but the test of the help were written before the change and failed on the old code. `a_path_is_held_once` and the tests of Git's words failed for the reason meant. `a_document_has_a_limit_for_repeated_paths` and `a_long_name_in_many_hunks` stopped on the old code at mistakes of mine (our JSON reader takes 8 MiB at most; too few similar lines for Git to see the rename), so I did not see these two fail for the missing limit itself; the hand mutations of the limit show it for the first. Two more expectations were wrong and corrected: Git gets the whole commit ID and not `HEAD`, and a file has 6 lines and not 5.
- Two checks of round 1 changed because the rule changed: the cli test no longer demands that Git's words are held back, and the partial-clone test no longer expects "under an earlier name", which was a guess.
- mutation check: `scripts/qa/mutants.sh --file crates/core/src/blame.rs`: 42 mutants, 36 caught, 6 do not compile, none missed. By hand, in a copy, all caught: a copy of the path for each hunk; paths not shared between commits (`a_path_is_held_once`); `originalPath` always there; the limit a byte larger, a byte smaller, also for the text, or with the file's own path counted (`a_document_has_a_limit_for_repeated_paths`); no cut, a cut by unescaped length, an empty first line taken (`the_first_line_of_git_is_passed_on`).

## Not done / known gaps
- `what_git_really_prints_is_read` failed once, during one of the hand mutations, which cannot affect it (it runs Git and the parser, and the break was in the cli). I did not keep its message. 24 more runs, 12 of them with that same break, all passed. The cause is not known.
- The limit counts bytes of the paths, not of the JSON text: a name full of control characters takes up to six times as many there.

## Needs a decision
- **A warning can hide the cause.** The rule is Git's first line. When a setting makes Git warn before it fails, that line is the warning. With `blame.coloring=bad` and `-L 7,9` on a file of one line, both Gits print `warning: invalid value for …` first and `fatal: file f has only 1 line` second, and we pass on the warning. I built the rule as written. I recommend the first line that begins with `fatal: `, and the first line only when there is none.

## Out-of-scope observations
none

# After round 2 (built with M5-4 round 2)
## What changed
- **Git's words**, item 9 of M5-4 round 2 and the decision asked for above: `crates/cli/src/blame/git.rs` passes on the first line that begins with `fatal: `, and the first line that says something when none does. With `blame.coloring=bad` and `-L 7,9` on a file of one line both Gits now give `fatal: file one.txt has only 1 line`.
- **The order of arguments (MAJOR of the re-audit)**, item 10. The table lists the arguments in the order in which they are typed, and the help prints them so. `name_of` in `help.rs` reorders nothing any more; `blame` has `[<rev>]` before `<file>` in its row; the comment on `positionals` in `table.rs` says this. `crates/cli/src/parse.rs` changed with it: it found a missing argument by its place, which is wrong when an optional one stands first, and now counts the required ones. `Command` has no new field, so rows such as `share` need no change.
- **A renamed file in a partial clone**, item 11. When the clone lacks no version under the file's present name, our sentence is now: "Git cannot blame 'src/parse.txt'. This is a partial clone: if it lacks a version of the file, 'git blame' with the same arguments fetches it. Git says: fatal: …". It stands in every such answer, also for a path that does not exist, because Git's words do not tell the cases apart for certain.

## Evidence
- Each test failed before its change:

| Item | Test |
|---|---|
| 9 | cli `the_first_line_of_git_is_passed_on` (five more answers, and one of blank lines), e2e `what_cannot_be_blamed_is_said` (both Gits) |
| 10 | cli `arguments_stand_in_the_order_of_the_table`: two table entries made in the test, `share <remote> [<level>]` with the names that dev has, and `blame [<rev>] <file>`; the usage line, the list, a missing argument and one too many. It gave `Usage: x share [<level>] <remote>` before. My copy has no command with a required argument before an optional one |
| 11 | e2e `a_partial_clone_is_not_completed_by_a_blame`: the clone gets the one version that it lacks under the present name, and the blame then fails on the older name, without a fetch; cli `what_a_blame_lacks_is_said` |

- In a partial clone Git 2.34 is never asked for a blame (it would fetch), so item 11 is tested with Git 2.56.1. The refusal for the old one is unchanged and tested.
- The real `share` row of dev was not tried here.
- The gate, the end-to-end package and the mutations are in the report of M5-4, round 2.
