# M5-2-log-named: `log`, and named sessions in `show`
Milestone: M5    Agent: implementer    Depends on: M5-1-reading-core

## Goal
`git register log` exists, and `show` and `log` list the sessions that a commit's message names and no link records. After this packet a user who cherry-picked an agent's commit sees in `show` that its message names a session and which command records it.

## Requirements
- REQ-QUERY-002: `git register log [<range>]` is `git log` with a sessions column and `--agent-only` / `--no-agent` filters.
- REQ-LINEAGE-002: queries fall back to the `Agent-Session` lines of a message, marked as such.
- REQ-QUERY-006: `--json` with the documented shape.
- REQ-NFR-008: text from Git is escaped for the terminal.

## Design
ARCHITECTURE §5.7 ("What a message says", `log`), FORMATS §8 ("Named sessions", `log`), §7.5 (output, exit status, closed pipe), DECISIONS D52 and D54 (points 9 to 11; where D54 differs from D52, D54 counts). The decisions are in core (M5-1); this packet reads messages and prints.

Fixed:
1. Messages are read with plumbing (§7.1), once per commit shown, in as few Git processes as the host allows (one batch per piece, not one process per commit). A commit whose object this clone lacks is not shown: the walk ends before it and the answer says that the range is cut (§5.7, §7.3). Reading a commit never makes Git fetch.
2. `log` takes `[<range>]` (default `HEAD`, the forms `show` takes), `-n <count>` and `--max-count=<count>`, `--agent-only`, `--no-agent` (the two exclude each other: status 2), `--json`. The 1,000-commit limit that `show` has for a range does not apply to `log`. The walk is the one §5.7 fixes: the range is turned into commit IDs once (`rev-parse`), every piece walks from those IDs by place (`rev-list --skip` and `--max-count` over the IDs is one way), pieces have 1,000 commits and then double up to 100,000, and a piece's commits are described 1,000 at a time. Put the walk where `stats`, `export` and `check` can use it (`crates/cli/src/code.rs`).
3. The text line: the commit's digits as `show` abbreviates them, the sessions column, the subject. The column has a fixed width for the screenful and states the number of linked sessions and their provider kinds (cut with a mark when they do not fit), a mark with the number of sessions that are only named, and `-` for none. Under the last line, when a mark for named sessions was printed, one line that says what it means and names `git register show <commit>`.
4. `show` (text and `--json`) gets `named` for each commit, with the words of FORMATS §8 and the `resolve` command; for a commit with neither sessions nor named ones, one hint line that `git register resolve <commit>` looks for equal patches. `sessions` with a range is unchanged (FORMATS §8 says so).
5. `--json` of `log` is one document on one line also when it is written in pieces; the examples in `crates/cli/tests/json/` get `log` and the new key of `show`.

Yours: the column's exact look; how the host reads messages.

## Files
May create or change: `crates/cli/src/log.rs`, `crates/cli/src/log/**`, `crates/cli/src/show.rs`, `crates/cli/src/show/**`, `crates/cli/src/code.rs`, `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/render/src/**` for the new lines, `crates/host/src/code_commands.rs` (only if a new option of a listed command is needed), `crates/cli/tests/**`, `tests/e2e/tests/log.rs`, `docs/plan/reports/M5-2-log-named.md`.
Must not change: core (report what is missing), `crates/cli/src/sessions.rs`.

## Acceptance
1. e2e, real Git, in `tests/e2e/tests/log.rs`: a history of linked, named-only and plain commits; `log`, `log -n 2`, `log --agent-only`, `log --no-agent`, `log A..B`, each compared whole in text and in `--json`; `hasMore` both ways.
2. e2e: a cherry-pick of a commit with the trailer (made without hooks) shows the session as named in `show` and `log`, not as a link; after `unlink` of that pair it is not shown.
3. e2e: `log | head -1` on a history of 3,000 commits ends with status 0 and does not walk the whole history (the test bounds the time generously and counts the Git processes or the pieces through the trace the suite already has; say how).
4. e2e: a subject with an escape sequence and one of 5,000 characters come out escaped and whole, as `show` prints them (neither command cuts a subject).
4a. e2e: the selection is stable. A test moves the branch between two pieces (a hook of the suite's trace, or a stand-in `git` that commits when it sees the second `rev-list`; say how): once forward by a new commit, once back by one, once with the left end of a range moved. The output equals that of the selection as it was when the command started. And for a history of 9,000 commits the number of `rev-list` walks is at most five.
5. The footprint test covers `log`.
6. `scripts/gate fast` passes; `nix develop -c cargo test -p e2e` passes for the package as it is on `dev` with your file (the acceptance tester's `reading.rs` is not in your copy and lands later).

## Out of scope
`blame`, `resolve`, `check`. Paths as arguments of `log`. A pager.
