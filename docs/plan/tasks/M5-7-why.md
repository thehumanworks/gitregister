# M5-7-why: `why <file>:<line>`
Milestone: M5    Agent: implementer    Depends on: M5-3-blame

## Goal
`git register why [<rev>] <file>:<line>` answers which session wrote a line with `exact`, `candidate` or `unavailable`, and for `exact` shows the tool call and the prompt in force.

## Requirements
- REQ-QUERY-004: the session, the prompt in force and the tool call that wrote the line; marked exact, candidate or unavailable, never more certain than the evidence.
- REQ-CAPTURE-010: a sub-agent's session is never shown as if it stood alone.
- REQ-QUERY-006, REQ-NFR-008.

## Design
ARCHITECTURE §5.7 `why` (the four steps and the table are the contract), FORMATS §5.1 (`tool.args`, `files`), FORMATS §8 `why`, DECISIONS D53 points 1 to 4.

Fixed:
1. The matcher is a pure function in `crates/core/src/written.rs`: from the lines of a stored transcript (as the crate's reader gives them), a path and a block of lines, the writing calls in the order of the transcript. Arguments are untrusted JSON of any depth within the reader's limits: no recursion without a bound, no panic, time linear in the size of the transcript times the block. The same function serves `export` (M5-8), which passes runs of added lines.
2. The block rule (12 bytes that are not blanks, two neighbours each side, same commit and adjacent in that commit) is one more pure function with the constant named once.
3. The sessions looked at: linked ones and the ones they started, three levels, only when the ledger is read whole; in the order of their start, the last match wins.
4. The command blames exactly as `blame` does (M5-3's code, `-L n,n` plus the neighbours it needs: one Git call).
5. Text: the answer word first, on a line of its own; then what the table says is shown. The prompt is cut as `show` cuts the first prompt. Everything from a transcript goes through the terminal escape of §7.5.
6. Status 0 for the three answers; 2 for a line beyond the end of the file, a file that does not exist, and the errors of §7.5.

## Model
none: `why` reads. It takes the ledger, stored transcripts and one answer of Git and writes nothing, takes no lock and talks to no remote; there are no steps of several programs that must agree. What it promises is carried by the matcher's unit and property tests.

## Files
May create or change: `crates/core/src/written.rs`, `crates/core/src/lib.rs`, `crates/cli/src/why.rs`, `crates/cli/src/why/**`, `crates/cli/src/blame.rs` and `crates/cli/src/blame/**` (only to share), `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, `crates/cli/src/lib.rs`, `crates/render/src/**`, tests of these crates, `tests/e2e/tests/why.rs`, `tests/e2e/tests/footprint.rs` (only the list of commands), `docs/plan/reports/M5-7-why.md`.

## Acceptance
1. Core tests of the matcher: a write of the whole file; an edit whose new text holds the line; a patch argument with `+` lines; the same text in a call that wrote another file (no match); the text split over two arguments (no match); CRLF in the argument; an argument nested 60 levels deep; a block of five lines of which four stand in the call (no match). A property test: any transcript bytes that the reader accepts, no panic.
2. e2e with imported generic transcripts (no real agent): each row of the table of §5.7 and each reason of FORMATS §8, text and `--json` compared whole.
3. e2e: `}` alone is `candidate` with `line too short` when its neighbours are another commit's, and `exact` when the neighbours from the same commit make the block long enough and the call holds them.
4. e2e: a line written by a sub-agent's session is `exact` and names that session and its parent.
5. e2e: a line whose text was redacted in the transcript is `candidate`.
6. The footprint test covers `why`. `scripts/gate fast` and the e2e package pass; the mutation line for `written.rs` is in the report.

## Round 2 (2026-12-27, after the report)
1. DECISIONS D74, ARCHITECTURE §5.7 step 3: the four keys of text that a call takes away. `Call::wrote` does not search such a string, and a call that has the block whole in one is no writing call for it; the search then goes on to earlier calls. Tests first: the report's trial case (a replaced line that a person put back: `candidate`, `no tool call matches`), an edit that repeats unchanged lines of an earlier call (the earlier call is named), `old_string` inside an array of edits, a key in another spelling (`oldString`, `OLD_STR`), a tool with other names (still `exact`, the limit that §5.7 states). The second implementation of the property test learns the rule too.
2. FORMATS §8: `parent?` in `session` and in each of `sessions`; `name?` in `tool`.
3. `transcript --fetch` stays in the text: M4-5a lands before a release.
4. `why` in the list of commands of `tests/e2e/tests/footprint.rs` (the file is in the list now).

## Out of scope
Fetching a transcript (`why` names the command). `export`.
