# M3-12-found-session-is-news: a captured session is news for every commit that waits for it
Milestone: M3    Agent: implementer    Depends on: M3-7a-rewrites

## Goal
A commit that waits for the transcript of a session is decided as soon as that transcript was captured past it, whoever caused the capture. Today a commit whose marker names a session that the register does not know yet can stay without its link for a day.

## Requirements
- REQ-LINK-001: a commit made by an agent session is linked to it without any command.
- REQ-CAPTURE-008: nothing is lost and nothing blocks; a drain that is killed at any point is continued by the next.
- REQ-NFR-004: a waiting commit costs nothing between two decisions.

## The defect
Found by the implementer of M3-7a (report `docs/plan/reports/M3-7a-rewrites.md`, "Out-of-scope observations"), on `dev` since M3-5d. Commits whose markers name a session that the register does not know yet wait for its transcript (ARCHITECTURE §5.2: the session that a marker named and whose agent told nothing). When the drain of a later commit finds and captures that transcript before the `stop` event arrives, the earlier waiting commits are not told, and the `stop` then brings no news (the capture is unchanged). They stay without a link until the transcript changes or their day is over. Seen in 4 of 4 runs with three quick commits and a `stop` right after them, and in an in-memory test.

## Design
ARCHITECTURE §5.1 (step 3: `tried` notes which waiting commits a capture was news for, before `captured` says the session is unchanged) and §5.2 (the wait, "until there is news"). The rule to make true: *a new snapshot of a session is news for every waiting commit that names that session or for whose worktree it is open, in the round that made the snapshot and, when that round could not decide them all, in the next.* How the capture was caused (a `session` event, a search for a named session, another commit's drain) does not matter.

Fixed:
- The fix is in `core` (the round's decision of what is news), not a special case in the shell.
- First the test that shows the defect on `dev`, in memory (core) and with real Git and the hooks of `init` (cli): three commits in a row by one session whose start was not told, then `stop`; all three have their link after the drain that follows, and no event is left.
- Check the neighbour that the report did not test: a session whose start hook ran. Say what you found, with a test either way.
- Killed between the capture and the decision of the waiting commits: the next drain decides them (the order of step 3 of §5.1 is what protects this; the test kills at each write).
- Nothing new is asked of Git or the file system for a commit that waits and has no news.

First, a point left from M3-7a round 2 (2026-12-24, ARCHITECTURE §5.4, the row on squashes; worded three times with the implementer, this is the last): a temporary commit is not decided. A temporary commit is one that nothing reaches, that no `rebase` pair of the batch names as old, and from which an `amend` pair of the batch leads to a commit that a `rebase` pair of the batch leads to, or to another temporary commit. Tests, with f1 and the others waiting for their transcripts where it matters: an agent (marker in the environment) squashes two, three, four and five commits in a rebase, and the new commit has exactly the real origins; the same squashes by a person are unchanged; a commit that a person amended into the first commit of the squash is decided; an amend by an agent of a commit that waits, with no rebase pair, is decided; what Git reports for squashes of two to five commits is itself a test with both Gits of the dev shell.

## Files
May create or change: `crates/core/src/drain/**`, `crates/core/tests/drain/**`, `crates/cli/src/drain.rs`, `crates/cli/src/drain/**`, `crates/cli/tests/cli/drain/**`, `crates/cli/tests/cli/install/**`, `tests/e2e/tests/attribution.rs` (one scenario), `docs/plan/reports/M3-12-found-session-is-news.md`.
Must not change: what a link's evidence is (§5.2's table), the formats of the state files.

## Acceptance
1. The two tests of "Design" fail on the copy as you get it and pass after the fix.
2. The tests of M3-7a that hold the queue until the session has ended, to stay clear of this defect, no longer need to: remove that hold where it was only for this, and say which tests.
3. The property tests of the drain (order of events, kill at each step) still pass, and the measurement of a drain with 1,000 waiting commits and no news shows no new Git process and no new read (say the numbers before and after).
4. `scripts/gate fast` and the e2e package pass; the mutation line for the changed core files is in the report.

## Round 5 (2026-12-25, fourth audit: FIX for one finding that is now a named limit)

The rule held in 130,000 queues in parts, 260,000 simulated histories and 240 runs with real Git: nothing lost against `dev` for what is in the queue when a commit is decided. The audit's MAJOR 1 (a settled temporary commit that somebody goes back to) is a known limit in ARCHITECTURE §5.4; its MAJOR 2 (an amend at once) is packet M3-15. This round changes tests, comments and the report only; no product behaviour.

1. Four hand-made breaks pass every core drain test. Add a test for each that fails with the break: `needed` without the check for a withdrawn session; `origins` that walks on through a withdrawn temporary commit; `copy` that takes a commit on a branch as unseen; `needed` that ignores what earlier rounds passed on.
2. `crates/core/tests/drain/bound.rs`: the comment says what the generator covers and what it does not (a queue that is whole before the first drain; no events between drains, no temporary commit that is reached later, one provider, failures of M and N only, at most 3 pairs in an event, one worktree). If one of these is cheap to add to the generator, add it and say which.
3. The report: "Git asked once per temporary commit" is wrong where the squash holds a file that the session edited (two processes for each such commit, `crates/cli/src/drain/history.rs:71`; 115 for 50 commits, `dev` 114). Correct the sentence and give the numbers.

## Out of scope
The 60 seconds of a rewrite event (D55). `scan`.

Added on 2026-12-25 (round 2, after the audit): the rule for a temporary commit is the one of ARCHITECTURE §5.4 as it stands now (the reflog of `HEAD`), not the wording above. For it this packet may also change `crates/host/src/code_commands.rs` and its tests: the one form of `git log -g` that §7.1 allows, and no other.
