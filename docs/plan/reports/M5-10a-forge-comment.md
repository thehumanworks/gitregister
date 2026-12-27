PACKET: M5-10a-forge-comment
STATUS: done (round 2, part A: points 1 to 6). Part B (points 7 to 9) is not built, as told.
REQS: REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, REQ-PRIV-004

# Round 2, part A

All six points are built. One effect of D81 point 2 needs your look: a clone that published a comment and then marks its session `private` can no longer take the session's provider and model off the page (see "Needs a decision").

## What changed

| Point | Change | Where |
|---|---|---|
| 1 held sessions | Digits only when `Sharing::is_held()`, by `effective`, for a session of mixed scope too, and at any depth. The ledger is read in parts up to 16 times; for a longer line of sessions the whole ledger is read once, so nothing is cut off | `crates/cli/src/forge/comment/private.rs` |
| 1 one reading of the marks | New file `marks.rs`; `sync` and `comment` both call it | `crates/cli/src/forge/comment/marks.rs`, `crates/cli/src/sync/there.rs` |
| 2 what counts | Links, withdrawals, entries and tombstones of held sessions do not count. The sentence of `left` adds "This clone holds back 2 sessions of these commits, and their records do not count." No new JSON member | `crates/core/src/forge/mark.rs`, `comment/page.rs` |
| 3 whose number | `Project::number_in` compares server and project without case. Another project, or a pipeline that does not say which, ends with status 2 and "Give the number", before any question to the forge | `crates/core/src/forge/comments.rs`, `crates/cli/src/forge/comment.rs` |
| 4 lock test | The pause calls the existing `Fixture::wait_for_lock`, which uses `is_free` | `crates/cli/tests/cli/forge.rs` |
| 5 words | New `Stop::StillListed`; `End` has `not_there` and `is_listed`. They change words only, no step of a run | `crates/core/src/forge/keeping.rs`, `comment.rs`, `page.rs` |
| 6 help | One sentence on what `comment` sends; the page has 38 lines | `crates/cli/src/table.rs` |

The marks reader sits under `forge/comment/` because that was inside my file list. `crates/cli/src/place.rs` would be a more natural home.

### `sync` does what it did

- The body of the moved function is the same text as in the committed `there.rs`, but for white space, `layout` for `self.layout`, and where the error is turned into a `Stop`. A script compared them.
- All `sync::` tests of `crates/cli` and the whole e2e package pass, with no test of `sync` changed.
- Two mutations of the moved reader turn tests of `sync` red (below).

### One expectation of round 1 changed

`the_comment_lists_every_commit` expected `replaced` after `private`. By D81 point 2 and §5.11 it is now `left`, and the test says so. Transcripts in some tests now have a `cwd` inside the repository; without one they are of mixed scope and held.

## Evidence

- `scripts/gate fast`, after the last change of code: `RESULT: PASS`
- `cargo test -q -p e2e --no-fail-fast`: 24 targets, 426 passed, 0 failed.

### Tests added

- `tests/e2e/tests/forge_comment.rs`: `a_session_of_mixed_scope_shows_its_digits_until_it_is_allowed` (the auditor's probe, and a child of that session), `a_private_session_far_above_makes_the_session_private` (18 levels), `sessions_that_are_held_back_do_not_stand_in_the_way`, `the_number_of_a_pipeline_is_for_its_own_project` (with `--remote`, a fork, another server, a pipeline that names no project), `a_comment_that_the_forge_does_not_let_go_of_is_said`, `a_comment_that_goes_at_once_is_not_said_to_be_there`.
- `crates/core/tests/forge_comment.rs`: `records_of_a_held_session_do_not_count`, `the_number_of_a_pipeline_of_github`, `the_number_of_a_pipeline_of_gitlab`, `a_comment_that_is_listed_and_cannot_be_changed`, `a_created_comment_that_is_not_listed`.

The tests were written before the code. I did not record a red run before it; the mutations below are what shows that they bite.

### Mutation check

14 changes, one at a time, each restored. All 14 turned a test red.

| Broken | Red |
|---|---|
| entries of held sessions count; their links count | `records_of_a_held_session_do_not_count` |
| server not compared; project not compared; case counts | both `the_number_of_a_pipeline_of_…` |
| "still listed" always; never | `a_comment_that_is_listed_and_cannot_be_changed` |
| `not_there` not counted | `a_write_that_was_not_answered_ends_the_run` |
| `is_listed` always true | `a_created_comment_that_is_not_listed` |
| only `private` is held, not mixed scope | `a_session_of_mixed_scope_shows_its_digits_until_it_is_allowed` |
| no whole ledger after 16 parts | `a_private_session_far_above_makes_the_session_private` |
| number of held sessions not told | `sessions_that_are_held_back_do_not_stand_in_the_way` |
| marks not read | four tests of `sync::levels` and `sync::sessions` |
| a link in the place of a mark is ignored | `sync::levels::a_state_that_cannot_be_read_keeps_the_session_here` |

For the lock test I let another holder keep the lock for 300 ms after `unlock`: without the new line the test fails, with it it passes. That is the failure that round 1 could not explain.

## Not done / known gaps

- Part B: a short page before the last still ends a list, a created comment that a person took over is still replaced or deleted, and the property tests are as they were.
- The pipeline variables come from the packet and were not tried in a real pipeline.
- `CI_SERVER_HOST` has no port. For a GitLab on another port than 443 the number has to be given.
- `effective` is worked out anew for each session. For a request with very many sessions whose line of parents is longer than 16, that means one pass over the whole ledger for each. I did not measure it.
- `scripts/gate full`, `cargo mutants` and `nix build` were not run. `crates/cli/src/forge/comment/marks.rs` is new and untracked, so it has to be staged before `nix build`.

## Needs a decision

**A session marked `private` after it was in this clone's own comment stays on the page.** D81 point 2 accepts this because "the others have" the provider and model anyway. That does not hold when nothing was ever shared: the comment is then the only place that shows them, and every later run of this clone leaves it. In round 1 the next run replaced it. It is built as §5.11 says, and nothing waits for the answer. The way out today is to delete the comment by hand and run the command again.

- *Keep it, and say the way out* in the sentence of `left`: small, but the user has to act.
- *Replace a comment whose larger number comes only from records that this clone now holds back*: takes the session off the page by itself. It is a new rule for `ANewerTextIsLeft`, so it belongs in the model first.

I would take the second with the model's second round, because a person who runs `private` expects the next run to respect it.

## Corrections to the report of round 1

- The help of `forge` lost a fourth statement about `sync`, which I did not list: that the setting of the repository itself comes last.
- "One unexplained failure": explained by the audit and confirmed above. It was the test, not the product.
- The property tests cover less than that report says. By the audit, six of them fail at seed 128999 when run with 200,000 cases, and none catches the loss of rule R3 (pages read back from the last) at 4,000. That is point 9 of part B.
- "What `records` counts" and the observations about `--remote`, the second copy of the marks reader and the unexplained failure are settled by this round.

---

# Round 1

STATUS: done
REQS: REQ-FORGE-001, REQ-FORGE-002

`git register forge comment [--remote <name>] [--dry-run] [<number>]` works against stand-ins for `gh`, `glab` and `curl`. It was never run against a real GitHub or GitLab. One existing test failed once and I do not know why (see "Not done / known gaps").

## What exists now

- **Decision of a run**: `crates/core/src/forge/keeping.rs`. A run is one of `Read`, `Make`, `Send`, `End` or `Stop`; each state takes only the answer it waits for. No step was needed that the model does not have.
- **Hidden lines, digest, record count, equality of bodies**: `crates/core/src/forge/mark.rs`.
- **Questions and their answers**: `crates/core/src/forge/comments.rs`.
- **Text**: `crates/render/src/comment.rs`, written through the shared `Page` of §7.6.
- **Command**: `crates/cli/src/forge/comment.rs`, with `comment/page.rs` (output) and `comment/private.rs` (private marks).
- **Stand-ins that keep comments between calls**: `tests/e2e/src/notes.rs`, used by `tests/e2e/src/forge.rs`.

### Changed outside the packet's first list, as approved

- `crates/host/src/forge.rs`: `Method::Delete`, with a test for `gh`, `glab` and `curl`.
- `crates/cli/src/lib.rs`: dispatch and the refusal sentence. `forge sync` without a range is now refused there, because the second argument became optional.
- `crates/cli/src/forge.rs`: the `mod` line and the entry function.
- `crates/core/src/forge.rs`: the `pub mod` lines and `Project::url` for `graphql`.
- `crates/render/src/markdown.rs` and `crates/render/src/markdown/page.rs`: visibility only (the module, `Page`, `new`, `ours`, `words`, `span`).

### Existing expectations and texts that changed

- The refusal sentence changed no expectation: "it knows 'sync' and 'comment'" still contains what the test of `forge sync` looks for.
- One expectation in `crates/cli/tests/cli/table.rs` changed for another reason: the usage line is now `forge <what> [<target>] [<options>]`.
- The help of `forge` has to stay under 40 lines, so I shortened the paragraphs about `sync` too. Gone from them: that `--dry-run` asks the same questions, that waiting events are handled first, and the list of what is left out.

## Evidence

`scripts/gate fast`, last run, after the last change of code: `RESULT: PASS`
`cargo test -q -p e2e --no-fail-fast`: 24 targets, 420 passed, 0 failed.

### Acceptance

End-to-end tests are in `tests/e2e/tests/forge_comment.rs`. "All ways" is `gh`, `glab`, and `curl` for each forge; "own programs" is `gh` and `glab`.

| Point | Test | Ways |
|---|---|---|
| 1 create, unchanged, replace, another account's comment left | `one_comment_is_kept` | all |
| 2a two runs, creates held until both have listed | `two_runs_at_once_leave_one_comment` | all |
| 2b two of the account, `deleted` is 1 | `a_second_comment_is_deleted` | all |
| 2c fewer records: `left`, both numbers | `a_clone_with_fewer_records_leaves_the_comment` | own programs |
| 2d format 2: `left` | `a_comment_of_a_newer_format_is_left` | own programs |
| 2e first of page 2, a comment of page 1 deleted between the readings | `a_comment_that_moves_to_another_page_is_found` | all |
| 2f account not known: status 2, no write | `without_an_account_nothing_is_written` | all |
| 2g write answered 403 or not at all: status 2, no second write | `a_write_that_was_not_done_is_not_sent_again` | all |
| 2h carriage returns: `unchanged` | `a_text_with_other_line_ends_is_the_same`; the white space part is in core, `what_a_forge_does_to_a_text_changes_nothing` | all |
| 3 number, `--dry-run` | `the_number_comes_from_the_argument_or_the_pipeline`; `a_dry_run_writes_nothing` | own programs; all |
| 4 whole body, private session | `the_comment_lists_every_commit`, `what_a_private_session_started_is_private` | all; `gh` |
| 5 marker | `what_no_comment_has` in `crates/render/tests/comment.rs`; every end-to-end run also looks for a marker in its output | |
| 5 size | `a_long_comment_is_cut_at_a_commit`, `a_commit_that_is_too_long_is_left_out` in the same file | |
| 6 property tests, gate, e2e | below and above | |
| Design 8, a refusal with status 0 | `a_write_that_was_not_done_is_not_sent_again` (`RefusedInWords`) | all |

### Property tests

`crates/core/tests/forge_comment_properties.rs`, 4,000 generated sequences for each property. The small forge has writes that land late or never, runs that overlap, a person who edits, takes over or deletes, a list that lags, a push and growing ledgers.

| Test | Model line |
|---|---|
| `one_comment_in_the_end` | `Comment.OneCommentInTheEnd` |
| `a_comment_is_there` | `Comment.ACommentIsThere` |
| `the_last_run_wins` | `Comment.TheLastRunWins` |
| `a_newer_text_is_left` | `Comment.ANewerTextIsLeft` |
| `unchanged_sends_nothing` | `Comment.UnchangedSendsNothing` |
| `a_run_creates_once` | `Comment.ARunCreatesOnce` |
| `only_ours_is_replaced` | `Comment.OnlyOursIsReplaced` |
| `every_run_ends` | `Comment.EveryRunEnds` |
| `the_next_run_puts_everything_right` | the first three |

The four promises about a single write are asserted at every write of every sequence, so breaking one rule turns several tests red.

### Mutation check

I broke nine rules of `keeping.rs` one at a time, ran the two core test files each time, and restored the file. All nine turned a test red:

| Rule broken | A test that goes red |
|---|---|
| no second listing after a create | `one_comment_in_the_end` (alone) |
| a run may create again | `a_run_creates_once` |
| a newer text is replaced | `a_newer_text_is_left` |
| the largest ID is kept | `how_a_run_would_end` (no property test catches this one) |
| the author is not compared | `only_ours_is_replaced` |
| a system note counts as own | `only_ours_is_replaced` |
| an equal text is sent | `unchanged_sends_nothing` |
| listings without an end | `every_run_ends` (alone) |
| the created comment counts only when listed | `the_last_run_wins` (alone) |

### Order of work

The property tests were written against a stub of the decision and were red before the decision existed; the host test was red before `Delete`. The tests of the readers, of the text and of the command were written after their code.

## Not done / known gaps

- **One unexplained failure.** `forge::a_commit_that_is_linked_while_the_lock_is_waited_for_is_left_as_it_is` (existing, about `forge sync`) failed in my first gate run, at a load of about 80. The gate's output cuts the message off, so the cause is not known. It then passed 40 times alone, 200 times with 20 copies at once, and in the last gate run. This packet changes the dispatch of `forge sync` and the visibility of helpers it uses, not its steps, but I cannot rule out a real race.
- The first gate run also failed on the length of the `forge` help. That was my fault and is fixed.
- No end-to-end test uses a SHA-256 repository or the old Git with `forge comment`. The reader of commit lists is tested with 64 digits in core.
- `scripts/gate full`, `cargo mutants` and `nix build` were not run. The new files are untracked, so `nix build` does not see them until they are staged.

### Facts about the forges that I assumed and could not confirm (no network)

1. GraphQL `viewer { databaseId }` gives the number that a comment has as `user.id`, also for the token of GitHub Actions.
2. GitHub Enterprise has GraphQL at `/api/graphql`.
3. `GET /user` answers for a GitLab project access token with the account that its notes have as `author.id`.
4. GitHub answers 201, 200 and 204 to a create, a change and a deletion, and 404 for a comment that is gone; its list is in ascending order of ID.
5. `GET pulls/{n}` has the full count in `commits`, while the list of commits ends at 250.
6. Both lists of commits have the whole message (`commit.message`, `message`).
7. `gh api graphql` with `--input -` sends the body as it is.
8. No line of the comment is taken for a quick action by GitLab.
9. A body of 60,000 bytes is accepted by both.

For GitLab, the order of notes, the statuses 201, 200, 204 and 404, `system`, and the lost line feeds come from `docs/plan/reviews/M5-9-real-gitlab-trial.md`.

## Needs a decision

Each is built as described; nothing waits for the answer.

1. **What `records` counts.** §5.11 says "the sessions named". I count the sessions that any link or withdrawal of the commits names, and those the messages name, also when the comment no longer shows them. Otherwise a withdrawal would lower the number, and an older clone could bring the session back.
2. **A deletion answered with 404.** Design point 8 can be read as status 2. I follow the model: the comment is gone, the run goes on, and it does not count in `deleted`.
3. **The last line of a cut comment.** Point 6 and point 1 both ask for a last line. The number of commits not listed stands after the list, and the sentence about hand edits stays last.
4. **GitHub gets one more read.** The count from `pulls/{n}` is asked before the list of commits, to tell that the list was cut. I take it for a part of the model's step "asks for the commits".

## Out-of-scope observations

- With `--remote <other>` in a pipeline and no number, the pipeline's number is used for the other project. §5.11 says nothing about it.
- Two clones with the same ledger, one with a private mark, replace each other's text at every run. §5.11 names the private mark as the exception, not this effect.
- The reading of the private marks now exists twice: `crates/cli/src/sync/there.rs` was not in my list, so `comment/private.rs` has its own copy.
- `verification/models/README.md` still says that these property tests are to be written.
- `scripts/gate` keeps only the end of a failed step's output, which is why the failure above has no cause.
