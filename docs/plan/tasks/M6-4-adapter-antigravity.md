# M6-4-adapter-antigravity: reading an Antigravity transcript

Milestone: M6    Agent: implementer    Depends on: M3-2-adapter-claude and M3-3-adapter-codex (accepted; their structure is the pattern: a module per format, pairing of calls and results, the properties).

## Goal

`antigravity-jsonl` as the fourth format of `crates/adapters`, read into the same `Entry` values as the others, so that `git register import <file> --provider antigravity` records a conversation of Antigravity (the program that replaced Gemini CLI) and the hooks of M6-5 can capture one.

## Requirements

- REQ-CAPTURE-004: Antigravity sessions are captured (the reader's part).
- REQ-CAPTURE-003: an unsupported file is refused with an explanation.
- REQ-CAPTURE-006: the session reads as an AgentSession v1 record.

## Design

Fixed: FORMATS §5.5, every row of its table, and DECISIONS D60 points 1 and 3. Read `docs/research/more-agents.md` (the part on Antigravity) first. Everything in M3-2 and M3-3 about tolerance (a line of another shape is an other line, never an error), about bounds (30 MiB under 1 second, 16 MiB beside the file) and about mutation testing holds here.

- `Format::AntigravityJsonl`, name `antigravity-jsonl`, provider `antigravity`. `detect` as FORMATS §5.5 says; it must not take a Claude Code, Codex or generic file, nor they one of these: a test with one file of each format against every detector.
- **The ID comes with the file.** Pure functions, in the module: `session_of_path(path) -> Option<native id>` (the folder three levels above the file, when the two between are `.system_generated` and `logs` and its name is a UUID), `client_of_path(path) -> Option<&str>` (`cli`, `ide`, `app`), and `full_beside(name) -> Option<name>` (`transcript.jsonl` gives `transcript_full.jsonl`; every other name gives none). How the ID that a hook gives reaches the reader is yours to fit to what Claude Code and Codex do today (their readers find the ID in the file); say in the report what you added to the common interface and why. An ID that is no valid native session ID (FORMATS §2) is a refusal.
- **Pairing.** Calls wait in a queue in the order they were made; each `GENERIC` line ends the oldest. This is read off one conversation (81 calls, 81 results) and is the weakest point of the format: say in the module's doc comment that it is an assumption, and make every departure harmless (a result without a waiting call is an other line; calls left over have the status `unknown`). Nothing may panic or lose an entry when the numbers do not match.
- Times have whole seconds. A call whose result has the same second starts and ends in that second; that is enough for `tool-commit` (start ≤ commit ≤ end).
- The working directory is not in the file. The reader takes it as a parameter (the hook's), as an absolute path or none. Without one, entries have no directory.
- The module's doc comment is the table of fields read, as FORMATS §5.5 has it. Where the code and that table differ, say so in the report; do not change the table (you cannot) and do not bend the code to a row you think is wrong.

## Privacy

Two real files exist on this machine under `~/.gemini`. You may look at them only through `scripts/dev/transcript-shape.py` or a script of your own that prints names of keys, types and counts and no value. Never open, print or copy them. Fixtures are written by hand, with invented text.

## Files

May create or change: `crates/adapters/src/antigravity.rs` or `crates/adapters/src/antigravity/**`, `crates/adapters/src/{lib,format}.rs` and the smallest change to the common interface that the ID and the directory need, `crates/adapters/tests/**`, fixtures under `crates/adapters/tests/fixtures/antigravity/`, the place in `crates/cli` where `import` names its formats and gives a file's path to the reader, `docs/plan/reports/M6-4-adapter-antigravity.md`.
Must not change: the other readers' behaviour (their tests stay as they are), `crates/core`, hooks, drain, the installer.

## Acceptance

1. `scripts/gate fast` passes.
2. Fixtures and tests for: a conversation with a prompt, a response with text, a response with two calls and their two results, a failed command (`error`), an edit of an absolute and of a relative path, a call without a result at the end of the file, a result without a call, a line whose `step_index` goes back, lines with `thinking` only, an `ERROR_MESSAGE`, a file with `truncated_fields` read beside its full one, tokens on a response and on a line with calls only.
3. A property: for any list of lines of the known types, the number of tool entries equals the number of `tool_calls` items on lines that count, and no entry is made from an other line.
4. An `import` test (in `crates/cli/tests`): a file laid out as `<tmp>/brain/<uuid>/.system_generated/logs/transcript.jsonl` is recorded as `antigravity:<uuid>` and reads back with `transcript --format json` in the AgentSession shape; the same file in another folder is refused with status 2 and a sentence that says where the ID comes from.
5. The counting run over the real files (shapes only): every line is one of the known types or an other line; report the counts and the time.
6. Mutation testing of the new module: no survivor outside `verification/mutants-accepted.txt` (name candidates in the report; you cannot edit that file).

## Out of scope

Hooks, the installer, the drain and `scan` (M6-5). Cursor, Grok Build and OpenCode (D60: no adapter). Sub-agents of Antigravity (none known).
