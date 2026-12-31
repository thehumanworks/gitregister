PACKET: E2E-scan (acceptance tests for M3-7b-scan, at b25f358)
STATUS: partial
REQS: REQ-CAPTURE-007, REQ-CAPTURE-008, REQ-CAPTURE-010, REQ-LINK-007, REQ-LINK-008, REQ-LINK-009, REQ-STORE-005, REQ-PRIV-001, REQ-PRIV-004

55 new tests: 51 pass, 4 fail. All four failures are behaviour that is being built in the other checkout. `crates/*/src` and the reports of the
authors were not read. Changed after the first report, by the architect's decisions of 2026-12-28 on the hint and on the line about waiting
commits (last section).

## What changed

- `tests/e2e/tests/scan.rs` (new, 34 tests): which sessions a scan takes, what it refuses, what it says and leaves.
- `tests/e2e/tests/scan_commits.rs` (new, 21 tests): which commits it links, beside hooks, people, kills and a second clone.
- `tests/e2e/src/scan.rs` (new): sessions and commits of a fixed past (January 2026), the numbers of the document.
- `tests/e2e/src/agent.rs`: an `Agent` can have a clock of its own (`past`, `at`, `set_modified`) and run any Git command, also without hooks
  (`git`, `git_unseen`, `NO_HOOKS`). What existed behaves as before.
- `tests/e2e/src/lib.rs`: the new module and `NO_HOOKS`.

## Evidence

- gate: `scripts/gate fast`: `RESULT: PASS`, before the tests were changed for the decisions. After it only its steps for source rules,
  requirement references, format and clippy (of the e2e package) ran again, and pass. It leaves out the end-to-end package, so
  `scripts/gate full` (not run) is red until the four failures below are settled.
- scan tests: `scan` 30 passed, 4 failed; `scan_commits` 21 passed, 0 failed (one run of each on the final files).
- whole e2e package, before the tests were changed for the decisions: 535 passed, 4 failed, all four in the scan tests.
- mutation check (on the tests of the first report): no line of the implementation was broken, because it may not be read. Instead the test programs ran against a wrapper around
  `gitregister` that misbehaves in one way. Tests that failed and pass with the plain program:
  `--dry-run` dropped: `a_dry_run_says_what_the_scan_then_does_and_writes_nothing`, `no_byte_of_another_project_is_kept_or_shown`.
  Every `--since` read as `all`: 14, among them `the_bound_is_the_first_second_that_counts`.
  Status always 0: 5, among them `a_file_that_cannot_be_read_costs_only_itself`.
  Transcripts copied into the log: 11, among them `no_byte_of_another_project_is_kept_or_shown` and `a_secret_in_an_old_transcript_reaches_nothing`.
  A `git fetch` after the scan: 4, among them `a_scan_uses_no_network`.
  (`without_zstd_…` fails under every wrapper, the harmless one too: the wrapper's `bash` is not on that test's `PATH`. It passes without.)
  No wrapper made a wrong or doubled link, so for the link tests this shows less.

### Tests by requirement

[2] = with both Gits (2.56.1 and 2.34.8). A test stands under each requirement that it covers.

| Requirement | Tests |
|---|---|
| REQ-CAPTURE-007, sessions | `a_first_install_takes_the_sessions_of_the_past` [2], `a_repository_with_long_object_names_and_unusual_file_names` (SHA-256), `the_bound_is_the_first_second_that_counts` [2], `since_all_takes_everything`, `a_since_that_is_no_time_is_refused_with_the_three_forms`, `without_the_time_of_init_a_scan_asks_for_since`, `a_repository_without_a_register_gets_none`, `a_file_from_before_the_bound_is_not_opened`, `every_worktree_is_looked_at_and_none_is_mixed_up_with_another` [2], `a_thread_of_codex_is_one_session_wherever_its_files_lie`, `no_byte_of_another_project_is_kept_or_shown` [2], `a_session_that_worked_in_two_projects_is_mixed_and_not_shared`, `a_purged_session_is_never_captured_again`, `a_secret_in_an_old_transcript_reaches_nothing`, `a_transcript_of_ten_megabytes` |
| REQ-CAPTURE-007, the hint and known sessions | `a_scan_with_nothing_before_the_bound_does_not_speak_of_it`; FAIL `a_scan_says_how_to_get_the_sessions_from_before_the_bound`, FAIL `a_session_that_the_register_has_is_taken_whatever_the_bound_is` [2], FAIL `the_hint_comes_when_older_files_were_not_opened`, FAIL `the_hint_comes_when_no_session_was_found` |
| REQ-CAPTURE-007, output and footprint | `a_scan_changes_nothing_but_the_register`, `a_second_scan_changes_nothing` [2], `a_dry_run_says_what_the_scan_then_does_and_writes_nothing` [2], `the_document_has_the_keys_of_the_format`, `the_text_has_a_line_for_each_session_and_the_numbers`, `many_files_are_announced_in_one_line` |
| REQ-CAPTURE-007, commits | `a_plain_scan_finds_what_no_hook_told_of` [2], `an_amend_whose_event_was_lost_gets_its_link_back` [2], `amends_of_the_past_pass_the_link_on` [2], `commits_that_a_rebase_replaced_are_counted_as_unreachable` [2], `a_repository_without_a_commit` [2], `a_commit_that_waits_for_another_session_is_linked_by_the_first_scan` [2], `a_quiet_commit_waits_until_the_other_session_has_spoken` [2], `what_the_hooks_recorded_is_not_written_again` [2], `scans_beside_commits_with_hooks` [2], `a_scan_that_was_killed_is_completed_by_the_next`, `two_clones_scan_and_then_sync` [2], `a_scan_does_not_write_while_the_lock_is_held`, `only_a_commit_without_its_link_is_said_to_wait` [2] |
| REQ-CAPTURE-008 | `without_zstd_a_packed_file_is_named_as_compressed`, `a_file_that_cannot_be_read_costs_only_itself`, `an_excluded_session_is_counted_and_nothing_else`, `a_transcript_over_the_limit_is_refused_and_the_others_are_captured` (the strict statuses), `scans_beside_commits_with_hooks` [2], `an_amend_whose_event_was_lost_gets_its_link_back` [2] |
| REQ-CAPTURE-010 | `sub_sessions_are_sessions_of_their_own` [2], `the_text_names_the_session_that_started_another` |
| REQ-LINK-007 | `a_commit_that_was_fetched_is_never_linked` [2], `a_session_that_did_nothing_for_a_commit_is_not_linked`, `a_session_counts_for_thirty_days`, `a_squash_merge_is_assisted_by_the_session_of_the_branch`, `a_pick_and_a_revert_of_the_agent_are_linked` [2], `commits_that_a_rebase_replaced_are_counted_as_unreachable` [2], `every_worktree_…` [2] |
| REQ-LINK-008 | `two_sessions_that_commit_at_once_are_told_apart`, `a_first_install_…` [2], `every_worktree_…` [2], `sub_sessions_…` [2], `a_quiet_commit_…` [2], `what_the_hooks_recorded_…` [2] |
| REQ-LINK-009 | `a_link_that_a_person_withdrew_stays_withdrawn` [2] |
| REQ-STORE-005 | `a_transcript_over_the_limit_is_refused_and_the_others_are_captured` (also a small packed file that unpacks to a large one), `a_transcript_of_ten_megabytes` |
| REQ-PRIV-001 | `a_scan_uses_no_network`, `a_scan_of_a_partial_clone_fetches_nothing` [2] |
| REQ-PRIV-004 | `a_paused_register_captures_no_session`, `an_excluded_session_is_counted_and_nothing_else`, `a_session_that_worked_in_two_projects_is_mixed_and_not_shared` |

### Failures, all expected (new behaviour, not in this copy)

1. `a_scan_says_how_to_get_the_sessions_from_before_the_bound`. Two sessions of the repository from before `init`, the earlier one begun
   2026-01-09 23:30 UTC. `gitregister scan` prints
   `2 sessions of this repository began before that and were not taken. To take them too, say from when on: --since 2026-12-01, or --since all.`
   New behaviour: `--since 2026-01-09`.
2. `a_session_that_the_register_has_is_taken_whatever_the_bound_is`. Captured with `scan --since all`, then it grew and made a commit. A plain
   `scan` prints `grown` 0, `before` 2, `links` 0. New behaviour: `grown` 1, `before` 1, `links` 1.

Both tests stop at that first difference. To see that their later steps are right, they ran once in a changed form that this program can meet
(the first without the day, the second with `--since all` and the numbers for it), and passed. The files were then put back.

3. `the_hint_comes_when_older_files_were_not_opened`. Two sessions of January, files last changed in January, then:

       $ gitregister init
       $ gitregister scan
       Read 0 transcripts from 2026-12-28 13:26 UTC on; 2 last changed before that.
       Sessions: 0 captured, 0 grown, 0 unchanged, 0 of elsewhere.
       Commits: 0 looked at, 0 links added.

   New behaviour: `Older sessions were not looked at. To take them too: --since all.`
4. `the_hint_comes_when_no_session_was_found`. The same line is missing when there is no session at all, or only one of another project.

Tests 3 and 4 passed against a wrapper that adds that line to every text scan whose bound is not `all`, so their later steps hold.

## Not done / known gaps

- The acceptance point of 2026-12-25 (going back to the state before the last fixup of an agent's `rebase -i`): no test. The packet leaves open
  whether `scan` links such a commit, so there is nothing to assert.
- Purge is tested with a tombstone written by hand: this version has no `purge` command.
- `files.refused.newer`: only that the key is there. The sources do not say which file of Claude Code or Codex is of a newer format.
- That the lock is given back between the rounds of a long scan (decisions 2 and 11), a merge with a commit of its own, and a shallow clone.
- Lost events are shown for an amend by deleting them from `events/`; elsewhere the hooks did not run (`core.hooksPath=/dev/null`).
- The time and the number of Git processes with 300 files (acceptance 3) were not measured.

## Needs a decision

None. Decided by the architect on 2026-12-28, after the first report:

1. The hint appears only when the bound is not `all`. With sessions before the bound it names the UTC day of the earliest and `all`. Otherwise,
   when files were left unopened or no session of this repository was found, it says that older sessions were not looked at and names `all`.
2. The line about waiting commits counts only those for which the scan held something back. `a_scan_says_how_many_commits_wait`, which failed,
   became `only_a_commit_without_its_link_is_said_to_wait`, which passes: the program did this already.

Decisions 9 and 12 of the packet, and ARCHITECTURE 5.10, do not say this yet.

## Out-of-scope observations

- A Codex thread that was begun before the bound and goes on later stays in the directory of its first day. By 5.10 a plain `scan` does not look
  there (seen: such a file, changed after `init`, was in neither `opened` nor `notOpened`). So the new rule for sessions that the register has,
  "when its file is opened", does not reach the growth of such a thread, and the hint does not count it.
- After two amends in a row (A, B, C) that only a scan sees, C has the link with origin B, and B, which nothing reaches, has none. That fits
  "C gets the links of A with origin B"; the test does not look at B.
- FORMATS 8 says that `started` is only in the documents that were made from every session. `scan --json` has it in the elements of `captured`,
  with the values of `sessions --json`. The test accepts that ("as the elements of `sessions`"); FORMATS could name `scan` there.

GATE-BLOCKED: acceptance tests fail, see list
