# M3-2-adapter-claude: reading a Claude Code session file

Milestone: M3    Agent: implementer    Depends on: M3-0-parent (the header's `parent`), M2-4-adapter-generic (the reader's shape), M2-4-import.

## Goal

`claude-code-jsonl` as a second format of `crates/adapters`: recognised by its first lines, read entry by entry into the same `Entry` values as the generic format, so that facts, the AgentSession view, the pages and `import` work on a real Claude Code session with no other change. A sub-agent's file is read as a session of its own that names its parent (DECISIONS D32).

## Requirements

- REQ-CAPTURE-001 (the part that is the reader's; the hooks are a later packet), REQ-CAPTURE-006, REQ-CAPTURE-010.
- FORMATS §5 (the tolerant reader, limits, "each adapter documents the fields it reads and has fixtures per agent version"), §3.3 (provider identifiers; `parent`), ARCHITECTURE §5.2 (what an edit and a shell call must give the link decision), §6 (nothing here redacts; the reader sees redacted bytes when capture calls it).

## What the files look like (Claude Code 2.1.353 to 2.1.356, read by key names and counts only)

The architect looked at real files with `scripts/dev/transcript-shape.py` and a counting script; no value was printed. You may run that script yourself on `~/.claude/projects` to see more shapes. Do not open, print or copy a real transcript in any other way, and write no real content into a fixture, a test or the report: transcripts are private (AGENTS.md).

- One JSON object per line. `type` is one of many: `user`, `assistant`, `system`, `attachment`, and about twenty kinds of bookkeeping (`file-history-snapshot`, `mode`, `ai-title`, `queue-operation`, `api-request`, …). Only `user` and `assistant` lines carry the conversation.
- `user` and `assistant` lines have `sessionId`, `uuid`, `parentUuid`, `timestamp` (RFC 3339 with milliseconds), `cwd`, `version`, `entrypoint` (`cli`, `claude-desktop`), `gitBranch`, `isSidechain`, and `message`.
- `message.role`, `message.content`. An assistant line holds exactly one content item in every line seen: `text`, `thinking` or `tool_use` (`id`, `name`, `input`); one reply of the model is several lines that repeat the same `message.id` and `message.usage` (`input_tokens`, `output_tokens`, `cache_creation_input_tokens`, `cache_read_input_tokens`). `message.model` names the model; synthetic lines use a name in angle brackets.
- A user line's content is a string (what the person typed, or text the program wrapped in tags), or a list: `text` items, or `tool_result` items (`tool_use_id`, `content` as a string or a list of `text` items, `is_error`). Lines with `isMeta: true` and with `isCompactSummary: true` were not typed by the person. A line with a `tool_result` also has `toolUseResult` (an object or a string): for Bash `stdout`, `stderr`, `interrupted`, and often `bashEditDiff` with `changedFiles`, `createdFiles`, `deletedFiles` (absolute paths in every case seen); for file tools `filePath`.
- Tool inputs: `Bash` has `command` and often `description`; `Edit`, `Write` and `MultiEdit` have `file_path` (absolute in every case seen); `NotebookEdit` has `notebook_path`.
- The file of a main session is `<sessionId>.jsonl`, and every line's `sessionId` is that name. A sub-agent's file is `<session directory>/subagents/agent-<agentId>.jsonl`; its conversation lines have `isSidechain: true`, `agentId`, and a `sessionId` that is usually, not always, the directory's name; a few files have a name that is not their `agentId`. So the reader takes both IDs from the lines, never from a path (it gets no path).

## Design

- `Format::ClaudeCodeJsonl`, name `claude-code-jsonl`. `detect`: not the generic format, and within the first lines (you choose the bound and state it; bookkeeping lines can come first) a JSON object with string `sessionId`, string `uuid` and `type` `user` or `assistant`. A file with no such line is not this format.
- **Header.** Session: the `sessionId` of the first conversation line. When that line has `isSidechain: true` and a string `agentId`, the file is a sub-agent's: native ID `<sessionId>.<agentId>`, parent `<sessionId>`. An ID that does not fit the grammar of FORMATS §2 refuses the file with the existing header error. Provider: kind `claude-code`, agent `claude-code`, client from `entrypoint`, version from `version`, model from the last assistant line whose `message.model` survives the identifier rule of FORMATS §3.3 (the bracketed synthetic name does not). `cwd`: of the first conversation line.
- **Entries**, in file order:
  - *prompt*: a `user` line that is not `isMeta` and not `isCompactSummary`, whose content is a string or has `text` items (joined with a newline). Text is shown as it is; the reader interprets no tag inside it.
  - *response*: an `assistant` line with a `text` item. Tokens: once per `message.id`, on the first line of that reply that becomes an entry: `input_tokens + output_tokens + cache_creation_input_tokens` (what the model processed anew; `cache_read_input_tokens` is the same text read again, and would count a long session many times over). Say in the report what happens to the tokens of a reply that has only `thinking`.
  - *tool*: an `assistant` line with a `tool_use` item. `id` its ID, `at` the line's time, name and args from the item, summary from `input.description` when it is a string. The result is the `tool_result` with that `tool_use_id` in a later `user` line: `end` is that line's time, `result` its content as text, status `failure` when `is_error` is true, `cancelled` when `toolUseResult.interrupted` is true, else `success`; no result in the file is `pending`. `shell` is true for `Bash` (the command is `input.command`), `cwd` the assistant line's `cwd`. `files`, only when the call has a result that is not an error: `input.file_path` for `Edit`, `Write`, `MultiEdit`, `input.notebook_path` for `NotebookEdit`, and for `Bash` the three lists of `bashEditDiff` in the result line. A relative path stays as it is (it will match nothing; say so in the code).
  - `thinking` items, bookkeeping lines, and in a main file any line with `isSidechain: true` are stored and not shown: they count as other lines.
- **Pairing without holding the file.** The generic reader holds one line at a time. Here a tool entry needs a later line. Keep the reader's promise in spirit: memory grows with the number of tool calls (an index from tool-use ID to where its result is), never with the size of contents, and the bound is `Limits`' count of calls; past it, calls are `pending` and counted. Two passes over the bytes are fine; a clone still continues from the same place. State the cost in the doc comment.
- Everything is tolerant: a line of the wrong shape is an other line, never an error; a missing field is `None`; a tool result without a call is an other line; two results for one call: the first counts.
- The module's doc comment is the list of fields read, in the form of a table that the architect will copy into FORMATS §5.3.

## Tests

- Fixtures under `crates/adapters/tests/fixtures/claude-code/2.1.35x/`, written by hand from the shapes above with invented content: a main session (prompt, thinking, text, Bash with result and `bashEditDiff`, Edit, Write, a failed Edit, an interrupted Bash, a call without a result, a meta line, a compact summary, bookkeeping lines before the first conversation line, a line that is not JSON, a synthetic model line); a sub-agent file; one with CRLF line ends. Expected entries, facts and the AgentSession view beside each, as the generic fixtures have them.
- Table tests for each rule above, and for detection (generic header first; no conversation line; conversation line beyond your bound).
- Properties, in the style of `crates/adapters/tests/properties.rs`: any bytes give a result and no panic; shuffled bookkeeping lines change no entry; the entries of a file and of the same file with every `thinking` line removed are equal; a clone continues equally; the number of entries plus other lines is the number of lines.
- One test through `import` in `crates/cli/tests/cli/import.rs`: the main fixture is captured as `claude-code:<id>`, the sub-agent fixture as `claude-code:<id>.<agent>` with the parent in its stored entry, without `--provider`.
- **A run over real files, counts only.** A test binary or example that is not part of the gate reads every `*.jsonl` under a directory given as argument and prints only: files, files recognised, lines, entries per kind, tool calls with and without a result, calls with files, other lines per `type` value (these are names of the format), the largest index size, time and peak memory for the largest file. Run it on `~/.claude/projects` and put the table in the report. A file that is not recognised, a panic, or a `type` you did not expect is a finding. Print no path below `projects`, no text, no ID.
- Mutation testing of the new module leaves nothing, or each survivor is listed with its reason.

## Files

May create or change: `crates/adapters/src/claude.rs` (or a folder), `crates/adapters/src/{format,lib,facts,error}.rs` as far as the second format needs, `crates/adapters/tests/**`, `crates/adapters/examples/**` for the counting run, one test in `crates/cli/tests/cli/import.rs`, and a match arm wherever `Format` is matched exhaustively.
Must not change: the generic format's behaviour, `docs/**`, `scripts/**`.

## Acceptance

1. `scripts/gate fast` prints `RESULT: PASS`.
2. The counting run recognises every conversation file under `~/.claude/projects` and pairs every result with a call, or the report says which shapes it met and did not understand (by key names only).
3. A 30 MiB file is read (entries and facts) in under 1 second, and peak memory beyond the file's bytes stays under 16 MiB; measured and reported.
4. Under "Needs a decision": each place where the shapes above did not decide.

## Out of scope

Hooks, finding files on disk, older Claude Code versions (no files to look at: say what you would expect to break), the Codex reader.
