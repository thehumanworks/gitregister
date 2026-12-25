PACKET: M5-2b-ledger-part-by-level
STATUS: done
REQS: REQ-NFR-005, REQ-NFR-008, REQ-STORE-004, REQ-QUERY-002, REQ-QUERY-006

## What changed
- `crates/host/src/store_io/ledger.rs`: `read_directories` asks Git in two rounds instead of one.
  - Round 1: the commit, its tree, and the directories that many commits and sessions share (`links`, `links/ab`), listed or not. They are at most 4 + 4 x 256, however many commits and sessions are wanted.
  - Round 2: the directories of one commit or one session (`links/ab/<id>`), only those that a directory of round 1 lists.
  - The bytes of round 1 are carried into the check of round 2. Signature, result, limits and every check after the reading are unchanged.
- `crates/host/tests/store/part.rs` (new), `crates/host/tests/store/main.rs` (its `mod` line): five tests.
- `crates/cli/tests/cli/show.rs`, `crates/cli/tests/cli/log.rs`: the two tests that count questions (below).

**Why two rounds and not one for each level.** I built one round for each level first. Four tests of `crates/cli` failed, two of them not in the packet's file list: `drain::rewrites::many_pairs_cost_as_many_commands_as_one` (22 commands, fewer than 20 allowed) and `import::the_common_cases_read_little` (12 `cat-file` calls, fewer than 12 allowed). Two rounds leave both green and unchanged. The price: up to 1,028 shared directories are asked for although the level above may not have them. So the goal's sentence "only for directories that the directory above really has" holds for the directories of one session or commit, not for the shared ones.

**Why by path and not by the ID in the list.** Git does not find every entry of a tree that is not sorted. Today such an entry is reported as damage; by ID it would be read. By path, the set of directories found is the same as today for any tree, because a path that Git finds is always listed in a directory of round 1. The one exception is a top directory with an entry named like `links/ab/<id>`, slashes and all: that directory is no longer read, and the ledger is refused for its shape as before.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, every step ok, first run, load 50 to 60). Only this report changed afterwards.
- end-to-end tests after `cargo build --workspace`: 231 passed, none failed.
- tests added, all in `crates/host/tests/store/part.rs`:

| Acceptance | Test | On the old code |
|---|---|---|
| 1 | `a_session_or_commit_that_is_not_in_the_ledger_costs_no_question`: 10,000 sessions and 10,000 commits, none there, three ledgers | failed (first form of the test): 41,028 paths asked; now 1,028, none of a session or commit |
| 2 | `a_part_is_what_one_question_for_each_path_finds`: 12 random ledgers, SHA-1 and SHA-256, names missing on every level. The records equal `read_ledger` cut down; the trees read equal those that one question for each path finds (the old way, asked in the test with plain Git) | passed |
| 3 | `a_tree_that_git_would_not_write_is_read_as_git_reads_it`: 14 trees (not sorted, a name twice, a slash in a name, another mode, a file as directory and the reverse, empty), each with its exact error | passed |
| bytes together | `many_small_directories_count_together_against_the_limit`: 20 small directories on each of two levels; the limit one byte below the sum up to each level | passed |
| common case | `what_is_there_is_asked_for_once_and_in_few_rounds` | not run in its final form; the old way used 4 batches, the test allows 6 |

  The existing refusal tests (`untrusted.rs`: file, link, submodule entry, missing directory, name twice, limits) pass unchanged.
- mutation check: `cargo mutants` on the changed functions and `check_bytes`: 17 mutants, 15 caught, 2 do not compile, none missed. By hand:

| Break | Caught by |
|---|---|
| second `add_directories` starts from 0 instead of `bytes` | `many_small_directories_count_together_against_the_limit` |
| round 2 asks for all wanted names, listed or not | `a_session_or_commit_that_is_not_in_the_ledger_costs_no_question` |
| round 2 asks by ID instead of by path | `a_tree_that_git_would_not_write_is_read_as_git_reads_it` |

**What Git is asked, one reading** (a batch is one question and its answer; all go to a reader that is already open, no new process):

| Case | Before | After |
|---|---|---|
| wanted and there: names | commit, tree, each path once | the same |
| wanted and there: batches | 4 | 6 |
| nothing of it there: batches | 4 | 4 |
| 10,000 sessions and 10,000 commits not there: paths | 41,028 | 1,028 |

So the common case asks for no more names, but in one more round (two batches).

**The two changed tests of `crates/cli`:**
- `show::queries_only_read_and_ask_git_little`, measured counts: `show HEAD` 10 to 12 and `show HEAD --json` 10 to 12 (one reading of a part each, plus one round); `sessions HEAD~1..HEAD --path file` 15 to 19 (two readings). `sessions` (6) and both `transcript` (9) did not change, nor did their bounds.
- `log::a_named_session_is_looked_up_once_or_not_at_all`: the question for `codex:one`, which has no entry, went (1 to 0). With only the number changed, the test would no longer notice a session that is looked up again for each piece. So it now counts the session that has an entry too: still 0 for text and 1 for `--json`. This is one line more than "only their counts".

**Times** (acceptance 5). Release builds, 1,000 commits with 64 different names each, two runs each, load 28 to 51, elapsed (processor time) in seconds:

| Command | Before | After |
|---|---|---|
| `log --json` | 28.2 (19.5); 14.1 (13.0) | 0.83 (0.56); 0.58 (0.54) |
| `show HEAD~900..HEAD --json` | 20.6 (15.6); 20.2 (15.3) | 0.51 (0.42); 0.63 (0.50) |
| `log` | 0.48 (0.46); 3.4 (0.63) | 0.44 (0.27); 0.35 (0.29) |
| `show HEAD~900..HEAD` | 1.2 (0.81); 0.89 (0.47) | 0.35 (0.26); 0.34 (0.32) |

Peak memory of `log --json`: 125 and 129 MB before, 87 and 95 MB after.

On one repository of that kind with five links, both builds printed the same bytes for `log`, `show HEAD`, `show` of the range (text and JSON each) and `sessions`.

One commit in a ledger of 100,000 links (`store measure`, 30 runs, load 26 to 34): `read_ledger_part` median 1.1 ms before, 1.4 ms after; 95th percentile 1.3 and 1.9 ms.

## Not done / known gaps
- `show` for one commit was not measured as a whole command with 100,000 links: `tests/perf` does not exist yet. Only the reading inside it was measured (above).
- The times and the comparison of output were made just before a last small simplification of `listed_in` (a branch for entries of the top directory with slashes in their names, which are refused anyway, was removed). They were not repeated; the tests, the mutants and the gate ran on the final code.
- The errors are the same except when one ledger has two faults, which I reasoned out and did not test. An unreadable tree in round 1, or the top entry with slashes named above, together with a size that passes the limit only through round 2 or that entry: the error is now about the tree or the shape, where it was "too large". It is refused either way.

## Needs a decision
- Is one more round in the common case acceptable? The packet says that the common case must not ask Git more often, and also leaves the number of rounds to me. By names it does not ask more; by batches it does (4 to 6, about 0.3 ms here). Recommendation: accept. Asking for everything at once when few are wanted would keep 4 batches, but then `many_pairs_cost_as_many_commands_as_one`, which wants the same number for 1 and for 1,000 pairs, would have to change.

## Out-of-scope observations
none
