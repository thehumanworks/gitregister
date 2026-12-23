# M2-5e-query-review: what the second review of the query commands left open

Milestone: M2    Agent: implementer    Depends on: M2-5d-query-fixes (accepted, `12487de`)

## Goal

The review `docs/plan/reviews/M2-5d-M3-5b.md` found the fixes of M2-5d right except for four things. This small packet closes them.

## Requirements

REQ-QUERY-005, REQ-QUERY-006, REQ-LINK-007 (each kind says what its evidence establishes and no more), REQ-LINK-009.

## Work

1. **Digits and a ledger that is too large** (finding 1; ARCHITECTURE 7.5, first sentences of "How a command names a session"). `Name::among_captured` accepts a start of an ID that is unique among the captured sessions, while a session known only from a link can have the same start: `unlink HEAD a0bed6f9` can then withdraw the wrong session. As the specification now says: with a ledger over its limits, a session is named by its key or by the full ID of a captured or purged session; shorter digits are refused with status 2, by every command, and the message says why and names the key. The fixture of `tests/cli/partial.rs` has two keys with the same first eight digits (`codex:143489`, `codex:203769`): capture one, link the other, go over the limit, and check `unlink`, `link` and `transcript` with the eight digits (refused, nothing written) and with the full ID and the key (work).
2. **`transcript --json` and links of a newer format** (FORMATS 8, `transcript`). `access.redacted` has `"links"` whenever the list of links is not known to be whole: also when a link or a withdrawal of a newer format was passed over. The text form says which case it is. Tests for both cases and for the ordinary one (`redacted` empty).
3. **The words for `tool-commit`** (finding 12; `view.rs`). The detector accepts a command that only names a committing Git command (`echo git commit`; `crates/core/src/link/tool_commit.rs` says so). The words must say what was seen and no more: that a shell command of the session which names a Git command that commits was running when the commit was made, or that its output has the commit's ID. One line, fits the table; update the tests that hold the old words.
4. **Withdrawals of a commit, once** (the review's note on `core::query`): the answer state of each withdrawal is computed with one pass over the commit's withdrawals and links, not one scan for each pair. A test with 2,000 pairs on one commit that fails by time or by a counted number of steps on today's code (prefer a count through the function's own structure over a clock).

## Files

May create or change: `crates/cli/src/{named,link,unlink,transcript,view}.rs`, `crates/core/src/query.rs` and `query/**`, `crates/render/**` if the words live there, tests of these crates, `tests/e2e/tests/queries.rs` (additions only).
Must not change: `crates/cli/src/drain/**`, `show.rs`, `sessions.rs` beyond what point 1 needs, `docs/**`.

## Acceptance

1. The tests named above exist and fail on the tree before the change.
2. `scripts/gate fast` and the e2e suite pass; mutation check on the changed lines.
3. No new option, key or command.

## Out of scope

Findings 4 and 5 of the first review (packet M2-5c). The drain (M3-5d).
