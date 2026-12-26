# M3-10: a call that says which commit it made is no evidence for another
Milestone: M3    Agent: implementer    Depends on: M3-5d

## Goal
Today a person who commits in the same worktree in the second in which an agent's `git commit` call runs gets a link of kind `agent` with `tool-commit` to that session, because the call's command has the words. After this packet the output of the call decides when it names the commits that the call made.

## Requirements
- REQ-LINK-006: every output shows the evidence beside the kind, and the evidence says only what was seen.
- REQ-LINK-007: a commit is linked only on evidence.
- REQ-LINK-008: the link decision is one pure function, used at commit time, at session end and by the scan.

## Design
ARCHITECTURE 5.2, row `tool-commit` (fixed): a line of the output that Git prints for a new commit is `[`, then the branch or `detached HEAD`, then optional words in round brackets such as `(root-commit)`, a space, 7 to 64 hex digits, `]`. When the output of the call has at least one such line and none of them names this commit (the digits are a prefix of its ID), the call does not qualify by the words of its command. A call whose output has no such line (a rebase, an output that was cut, an open call) qualifies as before. The rule "held back while another open session stops before the commit" is unchanged.

Where: `crates/core/src/link/tool_commit.rs`. The reader of the lines is a pure function over the output's text; no regular expression crate. Lines can be long and many: one pass, no copy of the output.

## Files
May create or change: `crates/core/src/link/**`, `crates/core/tests/link/**` (or where the tests of the link decision are), `tests/e2e/tests/attribution.rs` (one test added, none changed), `docs/plan/reports/M3-10-tool-commit-output.md`
Also (added 2026-12-26, because the decision gets only the hex words of an output and `SessionFacts::read` rebuilds them for every caller): `crates/core/src/link/words.rs` carries one bit, set by `HexWords::of`, and `crates/core/src/drain/facts.rs` with `crates/core/tests/drain/facts.rs` carries it through the cache as the optional key `made` (FORMATS 6, row `facts`). And `decide` in `crates/core/src/drain/commits.rs` with its tests: the words of a command are set aside while any open session is behind, the maker included (ARCHITECTURE 5.2, Decided again), because a drain that a person's `post-commit` starts sees the agent's call still open.
Must not change: the rest of the drain, the adapters, the evidence grammar (FORMATS 3).

## Acceptance
1. Unit tests of the line reader: `[main 3f78685] x`, `[main (root-commit) 3f78685] x`, `[detached HEAD 3f78685] x`, `[feature/a-b 3f78685abc] x`, a branch name with a space is not possible but one with `]` inside the message is (`[main 3f78685] fix [x]`); no line: `[main] x`, `[main 3f7868] x` (6 digits), `[main 3f7868g] x`, a line that only has the form later in it.
2. Decision tests: (a) call with `git commit` in the command, output `[main <id of A>] x`, commits A and B in the call's second: A gets `tool-commit`, B does not; (b) the same output cut to nothing: both qualify as before; (c) `git commit -m a && git commit -m b` with two lines: both A and B qualify by the ID.
3. A property: adding a line for another commit to an output never adds `tool-commit` for this commit, and never removes it when the output names this commit.
4. One end-to-end test in `attribution.rs`: an agent's commit call and a person's commit (no marker in the environment) with the same commit time; the person's commit has no link of kind `agent`.
5. `scripts/gate fast`, `nix develop -c cargo test -p e2e`, mutation check of the changed lines.

## Out of scope
Other evidence; outputs of `git merge` and `git rebase`, which name no commit in this form.
