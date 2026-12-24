# M5-3-blame: `blame`
Milestone: M5    Agent: implementer    Depends on: M5-2-log-named

## Goal
`git register blame <file>` shows for each line the commit that Git blames and that commit's sessions, in text and `--json`.

## Requirements
- REQ-QUERY-003: `git register blame <file>` shows, per line, the commit and its sessions.
- REQ-STORE-004: nothing of the code repository is written (no index refresh, no object).
- REQ-QUERY-006, REQ-NFR-008.

## Design
ARCHITECTURE §5.7 `blame`, §7.1 (the one exception to the plumbing list), §7.3 (partial clones), FORMATS §8 `blame`, DECISIONS D52 point 6.

Fixed:
1. Arguments: `[<rev>]`, `-L <start>,<end>` (repeatable, passed to Git as given after a check that it is digits, a comma, digits), `--json`, `[--] <file>`. Anything else is refused with status 2; no other option of `git blame` is passed through.
2. The Git call is `blame --porcelain` in the worktree, added to the host's list of allowed commands with exactly the options this packet uses. The user's `blame.*` settings apply (that is the point); settings that only change Git's human output do not matter to the porcelain form. Colour, pager and the terminal are off. The call must not write: test what `git blame` does to the index's stat information on both Gits, and if it refreshes the index, find the way that does not (`GIT_OPTIONAL_LOCKS=0` is the first thing to try) and say what you found.
3. The porcelain output is untrusted input (§7.2): parsed by a pure function in `crates/core` or `crates/render` with limits (a header line of at most 4 KiB; a file of at most the answer limit of the host), never a panic. A parse failure is status 2 naming Git's version.
4. The sessions of each blamed commit come from the same code as `show` (linked and named). Each commit is looked up once.
5. Text: one line per line of the file: the commit's digits (or the words for "not committed"), the sessions column of `log`, the line number, the text with tabs kept and everything else escaped as §7.5 says. `--json` as FORMATS §8, without the file's text.
6. A partial clone: as `sessions -- <path>` does today (`crates/cli/src/code.rs`): refused with the same sentence where Git could fetch, and with a Git that can be told not to, a missing blob is status 2 with what is missing.

## Files
May create or change: `crates/cli/src/blame.rs`, `crates/cli/src/blame/**`, `crates/core/src/blame.rs` (the parser), `crates/core/src/lib.rs`, `crates/host/src/code_commands.rs`, `crates/cli/src/code.rs`, `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/render/src/**`, tests of these crates, `tests/e2e/tests/blame.rs`, `docs/plan/reports/M5-3-blame.md`.

## Acceptance
1. e2e, both Gits: a file whose lines come from three commits (one linked, one named-only, one plain) plus an uncommitted line: text and `--json` compared whole; `-L 2,3`; `<rev>`; a renamed file (`originalPath`); a file in a subdirectory called from that subdirectory; a bare repository with and without `<rev>`.
2. e2e: a `blame.ignoreRevsFile` setting changes the answer as it changes `git blame`'s.
3. e2e: the footprint test covers `blame`, including the index file byte for byte.
4. A property test of the parser: any bytes, no panic; and every output of real `git blame --porcelain` over the suite's fixtures parses.
5. A line with an escape sequence and a tab: the tab is kept, the escape is shown as `\u{1b}`.
6. `scripts/gate fast` and the e2e package pass.

## Out of scope
`why` (REQ-QUERY-004). Options of `git blame` beyond the two named.
