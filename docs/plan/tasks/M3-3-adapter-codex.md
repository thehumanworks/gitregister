# M3-3-adapter-codex: reading a Codex rollout file

Milestone: M3    Agent: implementer    Depends on: M3-2-adapter-claude (its structure is the pattern: a module per format, the pairing index, the counting run).

## Goal

`codex-jsonl` as the third format of `crates/adapters`, read into the same `Entry` values, with a sub-agent's rollout as a session of its own that names its parent (DECISIONS D32).

## Requirements

- REQ-CAPTURE-002 (the reader's part), REQ-CAPTURE-006, REQ-CAPTURE-010.
- The same sections of the specification as M3-2. Read that packet and its accepted code first; everything there about tolerance, privacy of real transcripts, fixtures written by hand, properties, the counting run and mutation testing holds here and is not repeated.

## What the files look like (Codex 0.179 and 0.180 alphas, originators `codex-tui`, `codex_exec`, `Codex Desktop`; read by key names and counts only)

You may run `scripts/dev/transcript-shape.py` on `~/.codex/sessions` for more shapes. No other look at real files.

- `~/.codex/sessions/<yyyy>/<mm>/<dd>/rollout-<time>-<thread id>.jsonl`. One JSON object per line with `timestamp` (RFC 3339), `type`, `payload`, and `ordinal`.
- Line types: `session_meta` (first line in most files; a few files have more than one, the later ones with another `id`: history carried over from the thread it was forked from), `turn_context` (`cwd`, `model`, `turn_id`), `response_item`, `event_msg`, `token_usage_record`, `world_state`, `compacted`, `inter_agent_communication_metadata`.
- `session_meta.payload`: `id` (the thread ID, the one in the file name), `session_id`, `timestamp`, `cwd`, `originator`, `cli_version`, `model_provider`, `source` (a string such as `exec` or `vscode`, or for a sub-agent an object `{"subagent": {"thread_spawn": {"parent_thread_id", "depth", "agent_path", "agent_nickname", "agent_role"}}}` or `{"subagent": {"other": <string>}}`), and for sub-agents also `parent_thread_id` at the top of the payload; `forked_from_id` on forks; `git` (`branch`, `commit_hash`, `repository_url`).
- The conversation is stated twice. `response_item` lines are what went to and came from the model: `message` (`role` `user`, `assistant` or `developer`; `content` items `input_text`, `output_text`), `reasoning`, `function_call` (`name`, `arguments` as a JSON string, `call_id`), `function_call_output`, `custom_tool_call` (`name` is `exec` in every case seen, `input` is program text, `call_id`), `custom_tool_call_output` (`output` a string or a list of `input_text` items). `event_msg` lines are what happened: `task_started`, `task_complete`, `turn_aborted`, `token_count`, `agent_message`, and `item_completed` with `payload.item` of `type` `UserMessage` (`content` items `text`), `AgentMessage` (`content` items `Text`, `phase` `commentary` or `final_answer`), `Reasoning`, `CommandExecution` (`command` as a list of strings, `cwd`, `duration` `{secs, nanos}`, `exit_code`, `aggregated_output`, `status` `completed` or `failed`, `parsed_cmd`), `FileChange` (`changes`: an object from absolute path to `{type, content}` or `{type, unified_diff, move_path}`; `status`), `McpToolCall` (`server`, `tool`, `arguments`, `result`), and others (`ImageView`, `SubAgentActivity`, `CollabAgentToolCall`, `ContextCompaction`, `Extension`). `payload.started_at_ms` and `completed_at_ms` give the times of an item.

## Design

- `Format::CodexJsonl`, name `codex-jsonl`. `detect`: the first JSON object line has `type` `session_meta` and a `payload` with string `id`.
- **Header**: session `codex:<payload.id>` of the first `session_meta` (later ones belong to carried-over history). Parent: `payload.parent_thread_id` when it is a string, else `source.subagent.thread_spawn.parent_thread_id`; a fork (`forked_from_id`) is not a sub-session and has no parent. Provider: kind `codex`, agent `codex`, client from `originator`, version from `cli_version`, model from the last `turn_context.model` that survives the identifier rule. `cwd` from the `session_meta`.
- **Entries from what happened, not from what was sent.** Use the `event_msg` `item_completed` items: `UserMessage` is a prompt, `AgentMessage` a response, `CommandExecution` a tool entry with `shell` true (command: the list joined by spaces, each element that has a space or a quote in single quotes the way a shell would need it; result `aggregated_output`; status from `status` and `exit_code`; `cwd`; `at` and `end` from `started_at_ms` and `completed_at_ms`, or from the line's time and `duration` when they are absent), `FileChange` a tool entry named `apply_patch` whose `files` are the keys of `changes` plus each `move_path`, only when its status is not `failed`; `McpToolCall` a tool entry named `<server>.<tool>`. Other items, `response_item` lines and everything else are other lines. A file with no `item_completed` line at all (an older or a different writer) falls back to `response_item` messages of role `user` and `assistant` and to `function_call`/`custom_tool_call` pairs by `call_id`, with no `files` and `shell` false; say in the report whether any real file needed that.
- **Carried-over history.** In a fork or a sub-agent, lines before `subagent_history_start_ordinal` (when the first `session_meta` has it) or before the last later `session_meta` repeat another thread's conversation. They are other lines: their edits and commands are that thread's evidence, not this one's. State the rule you could verify from shapes and what stays uncertain.
- Tokens: the last `token_count` event's totals are cumulative for the thread; put the session's total on the last response entry. Say which fields you summed.
- The module's doc comment is the table of fields read, for FORMATS §5.4.

## Tests, files, acceptance

As M3-2, with `crates/adapters/src/codex.rs`, fixtures under `crates/adapters/tests/fixtures/codex/0.179/` (a main thread with a command, a patch that adds, changes and moves files, a failed command, an aborted turn, an MCP call; a sub-agent thread; a fork with carried-over history; a file without `item_completed`), the counting run over `~/.codex/sessions` (about 3,700 files: report time for all of them), and one `import` test for a main thread and one for a sub-agent thread. The same three acceptance points, the same bounds (30 MiB under 1 second, 16 MiB beside the file).

## Out of scope

Hooks and Codex's notify mechanism, finding rollout files on disk, the `codex exec --json` stream (another format), older Codex versions.
