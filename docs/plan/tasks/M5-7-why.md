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

## Round 3 (2026-12-27, after the audit: `docs/plan/reviews/M5-7-audit.md`, BLOCK)
The work continues in `.work/accept-m57b`: today's `dev` with rounds 1 and 2 as one scratch commit on top. Round 3 is what differs from that commit.
1. The join left `crates/cli/tests/cli/table.rs` with a length of 28 for 29 entries (the architect's merge; `forge` and `why` each added one). Correct it first: the `cli` test target does not compile without it.
2. DECISIONS D79, ARCHITECTURE §5.7 step 3: the five rules. Tests first, and each of the audit's cases F2 to F5 as an end-to-end test that fails today (its scripts are in `.work/_scratch/audit-m57/`): a deleted file's content in a Codex patch (both cases of F2); a call that wrote `docs/README.md` and the root's `README.md` of a person (and the same path where the commit has only one of the two: still `exact`; and a worktree that is gone); a patch of two files of which the other got the line; a call after the commit; a call with the status `failure`. The matcher stays pure: it gives the calls that would be writing calls with the paths to ask about, the command asks Git once for all of them (a command of the list of §7.1; say which), and a pure function decides with the answer. The committer time comes from what `blame` already reads. The second implementation of the property test learns the rules too, and takes its files from the generated call, not always the matching one.
3. A started session whose own pair with the commit a person withdrew is not looked at; test.
4. `exact` with a session that could not be read: the line of the text and `mayBeIncomplete` (FORMATS §8); test with a second linked session that was never captured.
5. The tool's name is cut at 64 bytes and its summary as the prompt is, in the text and in the document, with `tool.bytesLeftOut` (FORMATS §8); `tool.at` in whole seconds; test with a name and a summary of 3 MB each.
6. `git register help why` gets the sentence of §5.7 about what can still read `exact` wrongly.
7. If a file outside the list is needed (the host's rules for commands, for the question about the commit's files), ask before writing it.

## Round 4 (2026-12-27, after the re-audit: `docs/plan/reviews/M5-7-audit-round3.md`, BLOCK for N1; DECISIONS D84)
1. **N1, memory.** One `Written` for a call, shared among its paths (or only the entry's number kept); a test with a long ID and several hundred files that fails with the clone (measure the peak as `footprint` does, or count what is kept).
2. **N2, rule 1 by two trees** (D84, §5.7): the ends are asked in the blamed commit's tree and in the tree of the commit that the blame started from (one call when they are the same); an end one of whose directories is a submodule (mode 160000) or a symbolic link (120000) in the tree counts as a file, for which the directories of the ends are part of the question. Tests with real Git for the auditor's four cases (`pr3.sh` in `.work/_scratch/audit-m57`): the submodule, the link and the file committed one commit later now read `candidate`; the other case of the letters stays as it is and is a limit. The sentence of the limits in §5.7 is the help's sentence.
3. **N3.** The entry's ID is cut in the text like the name and the summary (the entry's number is beside it); in `--json` it stays whole (FORMATS §8).
4. **N5.** Two tests: "the latest calls are asked for first" (red with the order turned round), and a string below two nested members that both name a possible file.
5. **N6**, only if it is small: an end that begins with `-` is asked behind `--`; one that begins with `:` only if the call can be made so that Git takes it literally in both Gits. Otherwise leave both and say so.
6. Not here: the time for many sessions (N4; M7-5 item 93).
The report on top of the old one, with the break table for the new rule and tests; `scripts/gate fast` green.
