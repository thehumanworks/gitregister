# M3-7a-rewrites: amend and rebase carry the links

Milestone: M3    Agent: implementer    Depends on: M3-5d-drain-review (same agent, same copy)

## Goal

After `git commit --amend` or a rebase, the new commits show the sessions of the ones they replaced, with no command in between. Today the `post-rewrite` hook queues `rewrite` events and the drain leaves them alone (`status` counts them). After this packet the drain turns them into `rewritten` links and the queue is empty when a rebase has ended.

## Requirements

- REQ-LINEAGE-001: amend and rebase done locally copy links to the new commits, marked `rewritten` with the old commit as origin; a squash gives the new commit the links of all of them; an aborted rebase leaves nothing that is ever published.
- REQ-CAPTURE-008: fail open. REQ-NFR-004: processing afterwards stays under 1 s for a commit.

## Design

Fixed:

- ARCHITECTURE 5.4 (every row that names `post-rewrite`), 5.1 (events of a worktree in the middle of a rebase, cherry-pick sequence or `git am` wait; an event is deleted only when what it asked for is true of the store), FORMATS 3.1 (`rewritten`, evidence `rewrite:amend` or `rewrite:rebase`, `origin` required, different from `commit`), FORMATS 6 (the order: `session`, then `commit`, then `rewrite`; a batch is applied to a fixed point).
- The decision is pure and in `core` (`crates/core/src/drain/`, a module of its own beside `commits`): given the pairs of the batch in name order and, for every old commit, the links that count for it in the ledger (every kind, also `rewritten` and `manual`; not a withdrawn pair), it returns the link records to add. Each link of an old commit becomes one `rewritten` link of the new commit for the same session, `origin` = the old commit, `at` = the time of the event. Chains inside the batch (A became B, B became C) are followed to the fixed point: C gets the links of A with origin B, as if the events had come one by one. A pair whose old and new commit are equal, or whose new commit is not there or no longer reachable when the event is handled, adds nothing and the event is done (REQ-LINEAGE-001, the aborted rebase).
- A link that the new commit already has for that session with that kind and origin is not written again (the ledger's rule for an observation that adds nothing). A pair that was withdrawn for the old commit (`unlink`) is not copied: the new commit starts without it.
- The `commit` events of the new commits are decided before the `rewrite` events of the same batch, as FORMATS 6 orders; a new commit can therefore have both an `agent` link of its own (an agent ran the rebase) and `rewritten` links.
- A `rewrite` event whose old commit has links in a ledger entry that this version cannot read is handled for what can be read; a ledger of a newer format stops the drain as M3-5c has it.
- `show` needs no change to print a `rewritten` link, but its words must be right: check what `show` prints for one and put a test on it.

Yours to choose: the types, how the ledger is asked for the links of many old commits in one read (a rebase of 1,000 commits must not start 1,000 Git processes: say the number of Git commands for 1 and for 1,000 pairs), where the bound lies on the pairs of one round and what happens to the rest (they wait for the next round; nothing is dropped).

## Files

May create or change: `crates/core/src/drain/**`, `crates/core/tests/drain/**`, `crates/cli/src/drain.rs`, `crates/cli/src/drain/**`, `crates/cli/src/status.rs`, `status/**` (only if a count changes its meaning), `crates/cli/src/view.rs` (words for `rewritten`, only if wrong), `crates/host/**` only for a batched read that is missing, tests of these crates, `tests/e2e/tests/capture.rs` is not yours.
Must not change: `docs/**`, FORMATS, the hooks (`crates/cli/src/hook/**`), `crates/core/src/link/**`.

## Acceptance

1. Core tests, table-driven, one per row of ARCHITECTURE 5.4 that names `post-rewrite`: amend; rebase of three; reorder; reword; squash of three into one (the new commit has the links of all three, each with its own origin); fixup; a split (the old commit maps to the last new commit; the others are decided as `commit` events); a chain in one batch in both name orders; a pair repeated in two events; a withdrawn pair; an old commit with no links; 1,000 pairs.
2. Cli tests with real Git, hooks installed by `init` in a scratch repository with a scratch `HOME`: a session commits (linked `agent`), the commit is amended, and `show HEAD` names the session as `rewritten` with the old commit, with no command in between; the same after `git rebase --force-rebase HEAD~3` for each of three linked commits; after `git rebase --abort` in the middle of a conflict the queue is empty and the ledger has gained nothing; `status` shows 0 events once a rebase has ended.
3. A property test: the result for a batch does not depend on the order of its events when the chain is whole inside it.
4. The speed test of M3-5c still passes; say the time of a drain after a rebase of 100 commits.
5. `scripts/gate fast` passes; mutation check on the changed lines.

## Out of scope

`scan` (M3-7b, another agent: it calls your pure function for amend pairs read from the reflog, so make it public and say its name in the report). Trailer and patch-ID fallbacks, `resolve` (M5). `merge --squash`, forge merges.
