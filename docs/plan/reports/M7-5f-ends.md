PACKET: M7-5f-ends
STATUS: done
REQS: REQ-QUERY-001, REQ-QUERY-005, REQ-QUERY-007, REQ-QUERY-008, REQ-LINK-009, REQ-LINEAGE-002, REQ-INST-004, REQ-INST-005

## What changed

**Item 19, the rest**

- `crates/cli/src/code/unborn.rs` (new): the question `is_unborn` and the sentence moved here from `log.rs`, unchanged. `refused` puts "There is no commit on this branch yet." after a refusal. `walk_unless_unborn` gives no walk for the default range on such a branch.
- `crates/cli/src/code.rs`, `code/walk.rs`: every place that refuses a name or a range goes through `refused`. Git is asked the question only after a refusal, so a command that finds its commits starts no process more.
- `crates/cli/src/log.rs`, `log/page.rs`: use the shared functions. `log` says what it said.
- `crates/cli/src/stats.rs`, `export.rs`, `export/notes.rs`: status 0 without a commit, as described below.

**Item 137**

- `crates/core/src/plan/{mod,stream}.rs`: `Transcript::New` is gone. No product path used it. The tests of `core`, `host` and `cli` that named it now make a `Hashed`, as the product does.

**Item 139**

- `crates/host/tests/host/deleted.rs`: the test waits for a sign. The other thread begins when the first file, in the order in which the deletion reads them, is gone. Then it removes the hundred after it, from the last to the first. The deletion has those names already, so one that the other thread gets is a file that went before its turn. When it gets none, the round is repeated.

## What each command does on a branch without a commit

| Command | Before | Now |
|---|---|---|
| `show`, `link`, `unlink`, `resolve`, `sessions <range>`, `sessions --path` | status 2, "names no commit" or "cannot list the commits" | the same, followed by "There is no commit on this branch yet." |
| `stats`, `stats HEAD` | status 2 | status 0: "0 commits: 0 linked to a session", "There is no commit on this branch yet, so there is nothing to count.", and the fixed last sentence. The document is that of any range without a commit |
| `export`, `export HEAD` | status 2 | status 0, nothing on standard output, and on standard error "gitregister: There is no commit on this branch yet, so there is nothing to export." |
| `stats` and `export` with another name or range | status 2 | the same, followed by "There is no commit on this branch yet." |
| `log` | status 0 for the default range | unchanged |

- REQ-QUERY-007 and REQ-QUERY-008 allow the empty answer: they speak of a range that can be left out and ask for no error. As in `log`, a typed `HEAD` cannot be told from none and is treated alike.
- `blame <rev>`, `why <rev>` and `forge sync <range>` find their commits through the same functions, so they say the sentence too. `blame` is tested; the other two are not.

## Evidence

- gate: `scripts/gate fast`: `RESULT: PASS`. An earlier run was red: clippy found an import in `log.rs` that was not used any more.
- end-to-end tests on the final code, all passed: `blame` 16, `export` 16, `log` 12, `queries` 33, `resolve` 36, `stats` 5. `commands`, `messages`, `reading` and `repositories` passed once, before that unused import went. The other targets were not run.
- tests that failed with the code from before:
  - `queries::a_name_on_a_branch_without_a_commit`: `show nope` did not say the sentence. It covers `show`, `link`, `unlink`, `resolve`, `sessions`, `blame`, `stats` and `export` with four names on a new branch, in a repository with commits (no such sentence), on an orphan branch beside one with commits, and with a damaged ref (no such sentence).
  - `stats::a_branch_without_a_commit` and `export::a_branch_without_a_commit`: status 2 instead of 0. Both compare with a range without a commit.
  - All three run with both Gits and both object formats.
- item 139: the old test with a pause of 400 ms before the deletion fails as in the report of M7-7 (`4000`). The new one passed 60 of 60 runs beside 12 busy processes on this machine of 4 cores.
- item 137 has no test that failed first: it takes code out, and the tests of the plan pass with `Hashed`.
- mutation check, each line broken alone and put back:
  - `unborn.rs`, `refused` without the sentence; `is_unborn` true for a damaged ref; `is_unborn` true although `HEAD` has a commit; every range taken for the default one: each fails `queries::a_name_on_a_branch_without_a_commit` and `log::the_log_of_a_branch_without_a_commit`.
  - `crates/host/src/store.rs`, a file that is gone counts as an error in `empty`: `deleted::files_that_go_meanwhile_stop_no_deletion` fails.
- All builds here ran with `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0` and `CARGO_PROFILE_TEST_DEBUG=0`, because the disk was full. The last two leave out debug information only.

## Sentences for the specification

- ARCHITECTURE section 5.7, for every command: "On a branch that has no commit yet, a command that refuses a name or a range says so after its sentence: 'There is no commit on this branch yet.' A branch whose ref is damaged is not such a branch."
- `log`, `stats` and `export`: "Without a range, or with `HEAD`, the answer there is an empty one with status 0. `log` and `stats` say in their text that there is no commit yet, `export` says it on standard error, and the documents have no member for it."

## Not done / known gaps

none

## Needs a decision

1. **`sessions --path <path>` without a range** takes `HEAD`, so on a branch without a commit it is still an error with status 2, though nobody typed the name. The packet says that what a command does otherwise stays, so only the sentence is new. Item 19 in the hardening list wanted an empty list with status 0 from `sessions`. I recommend that for `--path` alone, in a later packet.

## Out-of-scope observations

none
