PACKET: M5-6-e2e-reading
STATUS: done
REQS: REQ-QUERY-002, REQ-QUERY-003, REQ-QUERY-006, REQ-LINEAGE-002, REQ-LINEAGE-003, REQ-LINEAGE-005, REQ-STORE-004, REQ-NFR-008 (`reading.rs`); REQ-FORGE-003 (`reading_check.rs`, lands with M5-5)

60 black-box tests in two files. `reading.rs` has 41 tests of `log`, `blame`, `resolve` and the named sessions of `show`; all pass against the real binary on both Gits and none needs `check`. `reading_check.rs` has 19 tests of `check`, which does not exist yet; they pass against a stand-in on both Gits and land with packet M5-5.

I read neither `crates/` nor `tests/e2e/tests/{log,blame,resolve,check}.rs`.

## What changed
- `tests/e2e/tests/reading.rs` (new): 41 tests.
- `tests/e2e/tests/reading_check.rs` (new): 19 tests of `check`.
- `tests/e2e/src/reading.rs` (new): the helpers of both files.
- `tests/e2e/src/lib.rs`: `pub mod reading;`.
- `tests/e2e/src/store.rs`: `fn record` is `pub(crate)`.

Since the first report (F1, F2 and the readings are decided):
- F1: `log_names_each_provider_in_full` is now `log_cuts_the_names_of_providers_and_never_the_number_or_a_mark`. `2 claude-code, codex` stands whole; three providers, and a long name with both marks, are cut with `…` within 22 characters; the number and the marks are whole; the subjects stand under each other; the document has every provider in full.
- F2: `the_preview_can_be_asked_what_accepting_the_candidates_would_record` is now `a_preview_counts_no_candidate_as_written_and_takes_no_acceptance`.
- Reading 9 (an empty range over an unread queue holds) is in `check_over_an_unread_queue`; reading 13 (one item, `mark` `named`) in `check_linked_wants_the_session_that_the_message_names`.
- From the packet M5-5, not named in the follow-up: the policies stand in the order `linked`, `transcripts`, `signed`, and one given twice counts once (my test had expected the order of the arguments, which was wrong); the text of a cut range has the word "shallow".

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, on the files as they are now). `scripts/gate full` was not run; it runs the end-to-end tests, so it is red while `reading_check.rs` is there without `check`.
- `reading.rs`, real binary (built from the copy at `8481dfb`), Git 2.56.1 and 2.34.8: 41 passed, 0 failed, 115 s.
- `reading_check.rs`, my stand-in, both Gits: 19 passed, 0 failed. The stand-in and the tests have the same author, so this shows that the scenes work and that one program can satisfy all the tests, not that my reading is right. Against the real binary I did not run the file after the split; before it every one of the 19 failed with "the command is missing: check".
- Dead code: a build without `reading_check.rs` (`cargo clippy -p e2e --lib --test reading -- -D warnings`) gives no warning. The helpers that only `check` needs are public items of the library, so the compiler does not report them.
- mutation check: a stand-in that passes every command but `check` to the real binary and changes one thing. 80 faults, each run against the test that should catch it, on the current Git only; all are caught in the end. After the split I ran the 11 new faults and the 31 older ones of `check` again; the other older ones ran before it, and their tests only moved or kept their text.

| Scenario | Faults caught |
|---|---|
| 1 lineage | named sessions left out; candidates written without being accepted; another origin |
| 2 `log` | order by date; `-n` counted before the filter; `hasMore` always false; `rangeIsCut` false; no word about a commit that a filter left out; a commit twice where two pieces meet; no `?`; a wrong number, a missing `…`, a cut mark and subjects out of line in the column; a provider cut in the document |
| 3 `blame` | no `originalPath`; zeros for uncommitted lines; `rev` as typed; path relative to the directory; cut history not said; text conversion started |
| 4 `check` | 35: marks 5; links, unread records and queue for `linked` 6; the cut range 1; `transcripts` 8; `signed` 4; no ledger, precedence (2), status of "not checked", closed output, sentences and empty range 7; and new: policies in the order of the arguments, two items for one commit, an empty range that waits for the queue, no "shallow" 4 |
| 4a `resolve` | second ledger commit; `--from` that also records named sessions; wrong reason; nothing left out; the commit itself not said; incomplete comparison not said; offered command with a short ID, or not quoted; an equal patch called "the same change"; `--accept-candidates` taken without `--write`; a candidate counted as written |
| 4b | pieces asked by the name of the branch |
| 5 messages | last paragraph only; lines with words before the key; more than 64 not said; named shown as linked; `hasEntry` always true |
| 6 footprint | index refreshed; a line in the register's log; a preview that writes; a queue that was not read not said |
| 7 hostile text | raw escapes in output and in errors; a member that FORMATS does not have |

- "last paragraph only" was missed at first, because all lines of the test's message stood in one paragraph; the test now spreads them. Two more were first aimed at tests that do not cover them and are caught by the right ones.

### Tests in `reading.rs` (41)
`every_line_form_that_names_a_session_is_read_and_no_other`, `a_key_is_read_up_to_its_limits`, `sixty_four_named_sessions_are_read_and_more_are_said`, `a_named_session_is_listed_apart_from_the_links_by_every_command`, `the_resolve_command_that_show_offers_records_the_session`, `log_lists_the_commits_of_a_range_in_the_order_of_rev_list`, `log_says_how_many_sessions_of_which_providers_a_commit_has`, `log_cuts_the_names_of_providers_and_never_the_number_or_a_mark`, `log_filters_and_then_counts`, `log_says_that_a_filter_left_out_a_commit_with_an_unread_record`, `log_of_nothing_is_an_answer_and_of_no_range_a_refusal`, `log_of_a_shallow_clone_says_that_the_range_is_cut`, `log_goes_round_a_lost_commit_and_says_so`, `log_of_a_long_history_is_whole_and_can_be_closed_early`, `log_is_of_one_state_of_a_branch_that_moves`, `blame_has_the_commit_and_the_sessions_of_each_line`, `blame_of_some_lines`, `blame_refuses_what_git_cannot_blame`, `blame_in_a_bare_repository_needs_a_revision`, `blame_of_files_that_are_not_plain_lines`, `blame_finds_a_file_whatever_its_name_and_from_below`, `blame_in_a_shallow_clone_says_that_lines_may_be_older`, `blame_uses_the_settings_of_the_user_and_starts_no_program`, `resolve_records_the_named_sessions_once`, `a_candidate_is_shown_and_recorded_only_when_the_user_says_so`, `a_preview_counts_no_candidate_as_written_and_takes_no_acceptance`, `what_is_a_candidate_and_what_is_not`, `resolving_a_history_with_copies_comes_to_an_end`, `resolve_from_records_the_sessions_of_the_commits_of_a_range`, `resolve_from_takes_no_session_that_is_only_named_in_the_range`, `resolve_says_why_it_leaves_something_out`, `a_range_that_holds_the_commit_itself`, `two_ways_to_one_origin_are_one_link_with_both`, `resolve_refuses_what_it_cannot_do_and_writes_nothing`, `resolve_says_when_something_could_not_be_compared`, `the_commands_that_resolve_offers_are_safe_and_whole`, `no_subject_path_or_line_steers_the_terminal`, `a_range_with_strange_names_is_shown_safely`, `no_query_writes_anything_in_any_kind_of_repository`, `every_query_says_that_the_queue_was_not_read`, `a_lineage_is_shown_and_repaired_at_every_step`.

### Tests in `reading_check.rs` (19)
`check_linked_sees_every_mark_and_nothing_else`, `check_linked_wants_the_session_that_the_message_names`, `check_linked_takes_no_candidate_for_a_link`, `check_linked_over_what_was_not_read_is_no_verdict`, `check_over_an_unread_queue`, `check_over_links_that_were_not_read`, `check_of_a_range_that_a_shallow_clone_cuts`, `check_transcripts_judges_each_session_of_the_range`, `check_transcripts_judges_each_current_snapshot`, `check_transcripts_judges_a_session_only_by_a_commit_that_was_read_whole`, `check_transcripts_asks_the_remotes_only_when_told`, `check_transcripts_says_that_no_remote_has_it_or_that_it_is_damaged`, `check_signed_judges_every_commit_that_was_published`, `check_signed_without_the_program_or_the_history_is_no_verdict`, `check_of_several_policies_has_the_worst_result`, `check_gives_no_verdict_without_a_ledger_or_a_range`, `check_of_an_empty_range_holds_and_says_so`, `check_keeps_its_verdict_when_nobody_reads`, `check_follows_a_lineage_through_its_repairs`.

`log_is_of_one_state_of_a_branch_that_moves` is scenario 4b: a `git` first on `PATH` moves `refs/heads/main` and then starts the real Git, so the branch moves before every call that the command makes, and the answer must be one of the states that the branch had.

## Not done / known gaps
- Not tested: `check` in a bare or a partial clone; `check --fetch` where one remote is away and another has the transcript, and a remote that refuses; `signed` with SHA-256; a CR followed by blanks at the end of an `Agent-Session` line; `-n 0`; the value of `isWritten` when `--write` had nothing to write; a single revision instead of `a..b` as the range of `check`.
- Load: nothing uses a sleep as proof, but the harness ends a command after 120 s, and a few tests wait for the next second of the clock. `reading.rs` took 115 s; `reading_check.rs` against the stand-in took 354 s at a load of about 300, with no failure. Most exposed: `a_lineage_is_shown_and_repaired_at_every_step`, `check_linked_wants_the_session_that_the_message_names`, `log_of_a_long_history_is_whole_and_can_be_closed_early`.
- `check_over_links_that_were_not_read` depends on the 512 MiB limit of ARCHITECTURE §7.2 (9,000 names of one 65,000-byte object; little is written to the disk).

## Needs a decision
Nothing new. The places where the specification allowed two readings, by their numbers in the comments of the tests:

| No. | Question | State |
|---|---|---|
| 1 | `hasMore` when `-n` ends the list and only commits that the filter drops follow | open; tested only where both readings agree |
| 2 | the words for a cut range | "shallow" stands in the text (`log`, `check`) |
| 3 | `rangeIsCut` for a range in a shallow clone that does not reach the end of its history | open; not tested |
| 4 | `-L` in other forms than `<start>,<end>` | open; a refusal and Git's meaning are both accepted |
| 5 | provider names in the column of `log` (F1) | decided: 22 characters, names cut with `…` |
| 6 | `--from` over a range whose messages only name sessions | decided: those are not taken over |
| 7 | `--accept-candidates` without `--write` (F2) | decided: refused with status 2 |
| 8 | whether a `manual` link satisfies `linked` | decided: it does |
| 9 | an empty range over an unread queue | decided: holds |
| 10 | links over the size limit in `check` | decided: a verdict document with `links not read` |
| 11 | the words for an empty range | decided: "nothing", "no commit", "0 commits" or "empty" |
| 12 | the text of `check` | decided: result, reasons and sentences word for word |
| 13 | a commit marked by a name and by an address | decided: one item, `mark` `named` |

## Out-of-scope observations
- In a trial repository with one commit whose links are over the size limit, `show` and `log` end with status 2 and no list. I did not try whether `log` also refuses a range in which other commits can be read.
