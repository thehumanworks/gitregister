# M7-5f-ends: what the landings made free
Milestone: M7    Agent: implementer    Depends on: M5-8 (on main), M7-7 (on main), M7-5

## Goal
The rest of item 19, and items 137 and 139 of `docs/plan/tasks/M7-5-hardening.md`, are closed.

## Requirements
REQ-QUERY-001 (`show`, `sessions`), REQ-LINK-009, REQ-LINEAGE-002 (`resolve`), REQ-NFR-006, REQ-STORE-004.

## Design
1. **19, the rest.** On a branch without a commit, `show`, `link`, `resolve`, `sessions HEAD`, `stats` and `export` say only that `HEAD` names no commit. Say that there is no commit on this branch yet, as `log` does (`is_unborn` in `crates/cli/src/log.rs` is the question; put it where both can use it). What a command does with no commit otherwise stays: a command that a person typed with a name that names nothing stays an error with status 2. `stats` and `export` without a range: look at what each does in an empty repository (an empty answer with status 0 is what `log` gives) and do the same, if their requirement allows it; say in the report. Their sentences are `no_commit` and `cannot_list` in `crates/cli/src/code.rs`.
2. **137.** `Transcript::New` is used by tests only (report of M7-7). Take it out with the tests that name it, or show that a product path needs it.
3. **139.** `deleted::files_that_go_meanwhile_stop_no_deletion` (`crates/host/tests/host/deleted.rs`) failed once under load: the other thread had removed all 4,000 files before the deletion began. Let the test wait for a sign and not for time.

## Model
none: sentences and tests.

## Files
May change: `crates/cli/src/{code.rs,code/**,log.rs,log/**,show.rs,show/**,link.rs,resolve.rs,sessions.rs,stats.rs,export.rs,export/**}`, `crates/cli/tests/**`, `tests/e2e/tests/**`, for 137 `crates/core/src/plan/**` and the tests of `crates/core` and `crates/host` that name it, for 139 the one test file.
Must not change: `crates/cli/src/{content,doctor,purge,drain,scan,fetch}*`.

## Acceptance
Each sentence has a test with both a repository without a commit and one with commits that shows the other sentence; `scripts/gate fast`; the end-to-end targets of the commands that changed.
