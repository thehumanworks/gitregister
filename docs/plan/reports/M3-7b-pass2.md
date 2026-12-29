PACKET: M3-7b-scan
STATUS: done
REQS: REQ-CAPTURE-005, REQ-CAPTURE-006, REQ-CAPTURE-007, REQ-CAPTURE-008, REQ-CAPTURE-010, REQ-LINK-005, REQ-LINK-007, REQ-LINK-008, REQ-LINEAGE-001, REQ-PRIV-001, REQ-PRIV-002, REQ-STORE-005, REQ-NFR-004, REQ-NFR-008

Second pass on `git register scan`. The three faults of the trial and the three points of the coordinator are done. I found six more faults and fixed them. The gate and the end-to-end suite pass on the final tree. One question about `register.exclude` needs a decision, and it also concerns the drain. A test that is not from this pass failed once; its cause is likely but not proven ("Not done").

New files that the architect has to stage: `crates/cli/src/scan/hold.rs`, `crates/cli/src/scan/recorded.rs`.

## What changed

### Asked for

1. **A recorded session is taken whatever the bound is** (`scan/look.rs`). The ledger is asked once for the sessions that began before the bound. Those that it has go on being recorded, and `sessions.before` counts only the others. A purged one is counted under `purged`, not under `before`.
   Test: `scan::captured::a_session_that_is_recorded_is_taken_whatever_the_bound_is`.
2. **The hint** (`scan/show.rs`, `words.rs`), only when the bound is not `all`:
   - with sessions before the bound: "N sessions of this repository began before that and were not taken. To take them too: --since <UTC day of the earliest>, or --since all."
   - else, when files were left unopened or no session of this repository was found: "Older sessions were not looked at. To take them too: --since all."

   Tests: `the_day_to_ask_for_is_that_of_the_earliest`, `whoever_finds_nothing_is_told_how_to_look_further_back`.
3. **`init` and `resume` name `scan`.**
   - `init`: `scan --since <day>        record the sessions that ran here since that day`
   - `resume`: "What happened while it was paused was not noted; '<program> scan' finds the sessions and commits of that time."
4. **A recorded Codex thread of an earlier day** (the coordinator's lead; `scan/recorded.rs`, 55 lines). The paths in `state/captured/` are added to the files when they changed since the bound and were not listed. The usual rules for the agent's folders hold for them. Where `captured/` does not exist (no locks) nothing is added.
   Test: `a_recorded_thread_of_an_earlier_day_is_found_when_it_goes_on`.

### Faults that I found

| # | Fault | How it showed | Fix | Test |
|---|---|---|---|---|
| F4 | A reflog that could not be read was passed over in silence, and that of a worktree whose directory was deleted was never read, though Git still has it | reading, then by hand | Both are read or said. Unreadable: status 2, "Git could not read the reflog of N worktrees ...". An unborn branch is no fault (decision 17) | `scan::decided::the_commits_of_a_worktree_that_was_deleted_are_found`, `scan::output::a_question_that_git_cannot_answer_is_said` |
| F5 | The three tries for a round that others disturbed were counted over all rounds of the captures, so a long scan in a busy repository gave up too early. The loop was there twice | reading | One `hold` (`scan/hold.rs`), three tries for each round | `scan::output::each_round_is_tried_three_times` |
| F6 | One Git history walk for each amended commit, and one look at all sessions for each commit | measured: 200 commits with 200 amends started 596 Git processes | A replaced commit takes the answer of a commit with the same first parent; the sessions of a worktree are found once | `scan::measure::the_commands_of_git_do_not_grow_with_the_amends` |
| F7 | When a later step failed, the scan said nothing of the sessions that it had already stored | reading | They are printed together with the problem, status 2 | `scan::output::what_was_captured_before_a_scan_ended_is_said` |
| F9 | A commit still in the queue whose marker names a session that is unknown, excluded or purged: the scan left the named one out, and the marker then counted for another session. The drain does not do this | test | The named session always takes part in the decision, but only a recorded one gets a link. For one that is still unknown the commit waits, as in the drain | `scan::decided::a_marker_counts_for_nobody_but_the_session_that_it_names`, `words_alone_do_not_count_while_the_named_session_is_unknown` |
| F10 | With more than 10,000 waiting events the scan saw a part of them and decided a commit whose own event was in the rest | test | Such a commit is left to the drain, and the text says that it waits | `scan::traces::a_commit_is_left_alone_when_the_queue_holds_too_much` |

F6 is in `drain/history.rs`, which the drain uses too. Its answers are the same; it asks Git less often.

**Measured** (test build, noisy machine), first and second scan:

| Case | Before | After |
|---|---|---|
| 20 sessions, 200 commits, 200 amends | 11.1 s and 10.6 s, 596 Git processes | 2.0 s and 1.2 s, 14 Git processes |
| 300 sessions, 1,500 commits, 200 calls each | 20.3 s and 13.8 s | 19.8 s and 10.4 s |

The rest of the second case is the link decision itself (`core/link`), 64 sessions for each commit. I did not touch it.

I changed none of the files that decision 10 protects.

### Expectations that I changed

- `what_was_before_init_has_to_be_asked_for`: the new hint (item 2 and the coordinator).
- The tests of the texts of `init` and `resume` (item 3).
- `scan::reflog::each_worktree_is_read_once`: an unborn branch now gives an empty reflog and not "none", and a deleted worktree is listed (F4).
- core `scans.rs`: a session that only a marker names is now a member without facts; before, it was left out (F9, the rule of `drain/round/decision.rs`).
- Unit tests in `drain/history.rs`: the printed form has the parents, because the format asks for them (F6).

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, third run, on the final tree). The first run failed in clippy only: two needless borrows in my test, fixed. The second failed in 8 tests under `drain::`, and **I caused that**: beside it I ran 60 copies of a test at once, which filled the disk ("No space left on device"). I changed nothing between the second run and the third. The other agent's builds could have hit the full disk too, at about 14:10 to 14:13 UTC: a failure of theirs from those minutes should be run again.
- e2e: `cargo build --workspace`, `cargo test -p e2e --no-fail-fast`: 485 passed, 0 failed.
- red first: the tests of items 1, 2 and 3 failed before their fix (for item 2 in its first wording). For item 4, the coordinator's wording of the hint and F4 to F10, the evidence that a test can fail is the mutant that takes the fix out.
- mutation check: 33 breaks by hand in a copy, 32 caught in the end.
  - Example: the ledger question in `look.rs` ignored, caught by `a_session_that_is_recorded_is_taken_whatever_the_bound_is`.
  - Nine of the 32 were not caught at first, so I wrote or extended tests. New: `a_session_whose_state_cannot_be_read_is_not_stored`, `a_session_that_only_wrote_a_file_here_is_found`, `a_commit_is_left_alone_when_the_queue_holds_too_much`. Extended: the tests of a marker, of every worktree, of a thread in several files, of a recorded thread and of a second scan.
  - One survives: the line that notes a pause which begins within a single round (`captures.is_paused |=`).
- verification: none run beyond the small models in the gate. `Scan.tla` is unchanged, and the code needs no step that it does not have. No `scripts/gate full`, no `cargo mutants`.

### Looked at and found right

- By hand: a symlinked parent of a worktree, spaces and non-ASCII letters in names, a bare, an empty and a shallow repository, a detached HEAD, the middle of a rebase, a transcript without times, and garbage, a FIFO, a link or a directory in the place of a transcript. Reflogs that are off, missing or damaged, with both Gits.
- By reading: the order of the writes against the model for a kill between any two of them; a store that somebody changes without a lock; `tried` that is damaged or newer (queued commits are then left to the drain).
- Privacy: I found nothing of a session of elsewhere in the store, the register's directory, the log or the output, error paths included.
- Memory: 141 MB at most for 200 own Codex files of 1 MB among 2,000.

## Not done / known gaps

- **A test that failed once.** `scan::rebased::a_commit_from_within_a_rebase_is_not_linked` failed in one mutant run at line 29. That is before any scan: a drain had linked a temporary commit of a rebase. I tried to bring it back:
  - 480 runs, 168 of them with 32 busy processes beside 12 copies: no failure.
  - 480 runs in which the disk filled up: 386 failures, nearly all because a copy could not be made, and one of them with the same signature.

  So a hook or drain that cannot write is a likely cause. I did not prove it, and I do not know whether the disk was full in the first case. The drain uses `history.rs`, which I changed, but that file does not decide which commits are temporary. I did not run the loop on the code before this pass.
- One hold decides up to 10,000 commits, and the facts of all sessions that can matter are in memory together.
- A Claude Code directory that is named after a symlink to a worktree is not looked for.
- If the listing of the captured sessions itself fails after another problem, the listing is lost and only the problem is said.

## Needs a decision

**A session that `register.exclude` covers now but that was recorded before.** When its transcript is unchanged or gone, the scan can still link it to a new commit. The drain does the same, so the two agree. ARCHITECTURE 5.3 says that no link names an excluded session, so both deviate. The fix is one check in both, of the files that the stored facts name against the exclusion. It belongs in `drain/look.rs` and `look/facts.rs`, which decision 10 keeps for the paused branch, so I left it. I recommend doing it on that branch.

## For the architect

Wanted text, ARCHITECTURE 5.10:

- The bound: "The bound is about what the register does not have: a session that the ledger has is taken whatever the bound is, when its file is opened. A Codex thread goes on in the directory of the day on which it began, so the files that `state/captured/` names are looked at too, when they were changed since the bound."
- Which commits: "The reflog of a worktree whose directory was deleted is read as long as Git has it. A reflog that Git cannot read is said, and the status is 2; a branch without a commit is no such case."
- Which commits, "no markers": a commit whose event still waits is decided with the markers of the event. A session that such a marker names takes part in the decision also when nothing is recorded of it, and gets no link then.
- What it prints: the two sentences of the hint, and that what was captured before a failure is printed with it.

Also `table.rs`: the help of `scan` has one new sentence, "Of a session that is recorded already it takes what is new, whenever that began."

## Out-of-scope observations

- The text of `sessions` for an empty register and the help of `resume` name only `import`; they could name `scan`.
- A drain links a session that was purged already when a marker names it (`env`). The model allows it.
- The test program is 210 MB, and every test of `install` copies it. Many such tests at once fill a small disk, and the failures then look like faults of the product.

## Is a third pass worth it?

Not a whole one. The faults of this pass were at the edges (failures, amends, a full queue, markers of sessions that nobody knows); the order of the protocol held. I would spend the effort on two small things: a decision on `register.exclude`, and a look at F9 and F6 by somebody else, because F9 is the least obvious change here and F6 is shared with the drain.
