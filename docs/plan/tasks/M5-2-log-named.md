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
ARCHITECTURE §5.7 ("What a message says", `log`), FORMATS §8 ("Named sessions", `log`), §7.5 (output, exit status, closed pipe), DECISIONS D52. The decisions are in core (M5-1); this packet reads messages and prints.

Fixed:
1. Messages are read with plumbing (§7.1), once per commit shown, in as few Git processes as the host allows (one batch per piece, not one process per commit). In a partial clone commits are always there, so nothing can be fetched.
2. `log` takes `[<range>]` (default `HEAD`, the forms `show` takes), `-n <count>` and `--max-count=<count>`, `--agent-only`, `--no-agent` (the two exclude each other: status 2), `--json`. It writes in pieces of 1,000 commits. The 10,000-commit limit that `show` has for a range does not apply to `log`.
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
4. e2e: a subject with an escape sequence and one with a line of 5,000 characters come out escaped and cut as `show` does.
5. The footprint test covers `log`.
6. `scripts/gate fast` passes; `nix develop -c cargo test -p e2e` passes.

## Out of scope
`blame`, `resolve`, `check`. Paths as arguments of `log`. A pager.
