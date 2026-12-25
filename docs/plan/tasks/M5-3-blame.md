# M5-3-blame: `blame`
Milestone: M5    Agent: implementer    Depends on: M5-2-log-named

## Goal
`git register blame <file>` shows for each line the commit that Git blames and that commit's sessions, in text and `--json`.

## Requirements
- REQ-QUERY-003: `git register blame <file>` shows, per line, the commit and its sessions.
- REQ-STORE-004: nothing of the code repository is written (no index refresh, no object).
- REQ-QUERY-006, REQ-NFR-008.

## Design
ARCHITECTURE §5.7 `blame`, §7.1 (the one exception to the plumbing list), §7.3 (partial clones), FORMATS §8 `blame`, DECISIONS D52 point 6 and D54 point 8.

Fixed:
1. Arguments: `[<rev>]`, `-L <start>,<end>` (repeatable, passed to Git as given after a check that it is digits, a comma, digits), `--json`, `[--] <file>`. Anything else is refused with status 2; no other option of `git blame` is passed through.
2. The Git call is `blame --porcelain --no-textconv` in the worktree, added to the host's list of allowed commands with exactly the options this packet uses. The user's `blame.*` settings apply (that is the point); settings that only change Git's human output do not matter to the porcelain form. Colour, pager and the terminal are off. The call must not write. The architect's trial (`.work/_architect/trials/blame.sh` in the main tree, both Gits) showed: without `--no-textconv` a conversion with `cachetextconv` writes two objects and `refs/notes/textconv/<driver>` when a revision is blamed; with it nothing is written; the index file's time did not change in any case; a clean filter runs once for a blame of the working tree and not with a revision. Your tests repeat that trial as tests (acceptance 3) and compare the index byte for byte, which the trial did not.
3. The porcelain output is untrusted input (§7.2): parsed by a pure function in `crates/core` or `crates/render` with limits (the whole answer at most the answer limit of the host; no limit of its own on a header line, since `summary`, `author` and the like carry a subject or a name of any length, and the lines the parser does not need are passed over whatever they hold), never a panic. A parse failure is status 2 naming Git's version.
4. The sessions of each blamed commit come from the same code as `show` (linked and named). Each commit is looked up once.
5. Text: one line per line of the file: the commit's digits (or the words for "not committed"), the sessions column of `log`, the line number, the text with tabs kept and everything else escaped as §7.5 says. `--json` as FORMATS §8, without the file's text.
6. A partial clone: as `sessions -- <path>` does today (`crates/cli/src/code.rs`): refused with the same sentence where Git could fetch, and with a Git that can be told not to, a missing blob is status 2 with what is missing.

## Files
May create or change: `crates/cli/src/blame.rs`, `crates/cli/src/blame/**`, `crates/core/src/blame.rs` (the parser), `crates/core/src/lib.rs`, `crates/host/src/code_commands.rs`, `crates/cli/src/code.rs`, `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/render/src/**`, tests of these crates, `tests/e2e/tests/blame.rs`, `docs/plan/reports/M5-3-blame.md`.

## Acceptance
1. e2e, both Gits: a file whose lines come from three commits (one linked, one named-only, one plain) plus an uncommitted line: text and `--json` compared whole; `-L 2,3`; `<rev>`; a renamed file (`originalPath`); a file in a subdirectory called from that subdirectory; a bare repository with and without `<rev>`.
2. e2e: a `blame.ignoreRevsFile` setting changes the answer as it changes `git blame`'s.
3. e2e, both Gits: the footprint test covers `blame`, including the index file byte for byte, the objects and every ref: with a text conversion that has a cache configured for the file (nothing under `refs/notes/`, no new object, the conversion program not started: it leaves a mark when it runs); with a clean filter and a revision (the filter is not started); with a clean filter and no revision (started, nothing written by Git). In a partial clone with a missing blob no fetch is attempted (the suite's way of seeing a fetch).
3a. e2e: a commit whose subject has 20,000 characters is among the blamed ones and the answer is right.
4. A property test of the parser: any bytes, no panic; and every output of real `git blame --porcelain` over the suite's fixtures parses.
5. A line with an escape sequence and a tab: the tab is kept, the escape is shown as `\u{1b}`.
6. `scripts/gate fast` and the e2e package pass.

## Out of scope
`why` (REQ-QUERY-004). Options of `git blame` beyond the two named.

Added on 2026-12-25 (second audit of M3-12): Git opens the file that `mailmap.file` names, and waits for ever when it is a pipe; `git log` did so even with a format that prints no name. Find out with both Gits whether `blame --porcelain` reads it, and if so switch it off for that command (`-c mailmap.file= -c mailmap.blob= -c log.mailmap=false`, or what works), with a test that sets `mailmap.file` to a FIFO and has a bound on its time.

Added on 2026-12-25 (the implementer's question before building; decided by the architect, in ARCHITECTURE §5.7 and §7.1 and FORMATS §8): the exact form of the Git call with `core.fsmonitor=false`, `mailmap.file=`, `mailmap.blob=` and the commit's whole ID in place of `<rev>`; `rev` in the document is that ID and `path` is from the top of the repository; `historyIsCut` for a shallow clone, with a last line in the text; after a failed blame in a partial clone, one `rev-list --objects --missing=print <commit ID> -- <path>` to say what is missing. A pipe named `.mailmap`, `core.attributesFile` or `blame.ignoreRevsFile` is a known limit. Tests for each: the daemon is not started and no `fsmonitor--daemon` directory appears with `core.fsmonitor=true` (Git 2.56) and a program named there is not run (both Gits); the FIFO in `mailmap.file` with a bound; a shallow clone with and without a boundary among the blamed commits; the host refuses every other form of `blame` and of that `rev-list`.

## Round 2 (2026-12-25, audit of M5-3: FIX, one MAJOR)

Tests first, both Gits. The rules are in ARCHITECTURE §5.7 ("Three things differ from the user's `git blame`") and FORMATS §8 (`blame`).

1. MAJOR, memory (REQ-NFR-008): `crates/core/src/blame.rs:119` copies the original path into every hunk. Hold each distinct path once. `--json`: `originalPath` is absent when it equals `path`; the values together have at most 16 MiB, beyond that status 2 with a sentence naming the limit and `git blame`, decided before the document is built. The audit's case as a test: a first commit whose one file has a name of 100,000 bytes and 4,000 lines, a second that renames it to `f` and puts a new line after each old one; `blame f` then holds little more than Git's answer (a test that measures it in a way that fails on today's code: a count of copied bytes or of allocations through a seam of your choice, not a guess from timing), and `blame --json f` is refused with the limit's sentence. A property in core: for any answer, the bytes held for paths are at most the bytes of the distinct paths.
2. MINOR 4: when Git cannot blame, our sentence no longer guesses a cause; it is followed by the first line of Git's words, escaped and cut at 300 bytes. Cases to test: `-L 0,3`, `-L 3,0`, a file of fewer lines, a path Git does not track, a directory, a bad `blame.ignoreRevsFile`, a missing blob in a partial clone.
3. MINOR 3: the help says that settings count as the configuration files give them and that replaced objects are not followed.
4. Out of this round: `refs/replace` itself (M7-5 item 21), `blame -- --output=x` (M7-5 item 20).
