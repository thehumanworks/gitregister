# More agents: Antigravity, Cursor and OpenCode (2026-12-24)

What is known about the three agents that REQ-CAPTURE-004 named, and where each fact comes from. Looks at this machine were by names of keys, types and counts only; no conversation was opened.

| Fact | Source | Confidence |
|---|---|---|
| Gemini CLI was replaced by Antigravity CLI on 2026-06-18 | A notice on [gm-writing] and on [gm-config]; `~/.gemini` on this machine holds `antigravity`, `antigravity-cli` and `antigravity-ide` and no `tmp/` folder of chats | High |
| Antigravity's hooks: files, events, input, output | The program's own guide, installed with it: `~/.gemini/antigravity-cli/builtin/skills/agy-customizations/docs/hooks.md` and `json_configs.md` | High for what is written, nothing was run |
| Antigravity's transcript lines | Two files of one conversation on this machine, 173 lines each | Medium: one conversation, one version |
| Cursor's documentation now lies at docs.grok.com and describes Grok Build | [gb-hooks], [gb-third], [gb-tui] | High |
| Cursor's transcript lines | One user's description of one file in a forum thread [cu-forum] | Low: no file on this machine, nothing official |
| OpenCode keeps sessions in SQLite | [oc-trouble]; `~/.local/share/opencode` here holds `opencode.db` and no `storage/` | High |

## Antigravity

**Hooks.** A file `hooks.json` in a customization root: `.agents/` in a project (every `.agents/` between the working directory and the root of the project), `~/.gemini/config/` for the user. The top level is an object from a hook's name to its configuration: `enabled` (optional), and one key for each event. Events: `SessionStart`, `PreToolUse`, `PostToolUse`, `PreInvocation`, `PostInvocation`, `Stop`. `PreToolUse` and `PostToolUse` hold groups with a `matcher` and a list `hooks`; the other four hold the handlers directly. A handler: `type` (`command`, the default and the only one), `command` (run by `sh -c`, `~` expanded), `timeout` in seconds (30). The working directory is the directory of `hooks.json`, not the project. Hooks run one after another and the agent waits for them.

**What a hook is given**, as JSON on standard input, keys in camel case: `conversationId`, `workspacePaths` (a list), `transcriptPath`, `artifactDirectoryPath`, `modelName` (may be `auto`). `Stop` adds `executionNum`, `terminationReason` (`NO_TOOL_CALL` for a turn that ended normally, `USER_CANCELED`, `ERROR`, and six more), `error`, `fullyIdle`. A hook answers with a JSON object on standard output; for `Stop` any `decision` other than `continue` lets the agent stop. What a hook that prints nothing causes is not stated.

**Transcripts.** Seen at `~/.gemini/antigravity/brain/<conversation id>/.system_generated/logs/transcript.jsonl` and `transcript_full.jsonl` beside it. The guide's example of `transcriptPath` shows another place (`<workspace>/.gemini/antigravity/transcript.jsonl`) and says the folder's name depends on the program (`antigravity-cli`, `antigravity`, `antigravity-ide`): the place is taken from the hook, never built. Each line has `step_index` (0, 1, 2, ... in order), `type`, `source`, `status` (`DONE`, `ERROR`) and `created_at` (whole seconds, `Z`). By `type`:

| `type` (`source`) | Other keys | Count in the file seen |
|---|---|---|
| `USER_INPUT` (`USER_EXPLICIT`) | `content` | 8 |
| `PLANNER_RESPONSE` (`MODEL`) | any of `content`, `thinking`, `tool_calls` (a list of `name` and `args`); `input_tokens`, `output_tokens`, `cache_read_tokens` | 83, with 81 tool calls |
| `GENERIC` (`MODEL`) | `content`, sometimes `error` | 81 |
| `ERROR_MESSAGE` (`SYSTEM`) | `error` | 1 |

Tool names seen: `run_command` (`args.CommandLine`), `read_file` (`args.Path`), `edit_file` (`args.Path`, `Target`, `Replacement`, `StartLine`, `EndLine`). The number of `GENERIC` lines equals the number of tool calls, and they follow the response that made the calls: they are read as the results. The file without `_full` has `truncated_fields` on some lines (`content`, `tool_calls`); the full one has none. No line states the conversation's ID, the working directory or the model.

**Not known.** Whether a command the agent runs has a variable that marks it. Whether sub-agents have transcripts of their own. Whether cached tokens are part of `input_tokens`.

## Cursor, now Grok Build

**Two programs, two hook systems.** The Agents Window (the editor) reads `hooks.json` with `version: 1` from `~/.cursor/`, `<project>/.cursor/` and places of an administrator; events in camel case (`sessionStart`, `stop`, `subagentStop`, `sessionEnd` and seventeen more); input with `conversation_id`, `generation_id`, `cursor_version`, `workspace_roots`, `transcript_path` (null when transcripts are off); a user's hook runs in `~/.cursor/`. The terminal program `grok` reads `~/.grok/hooks/*.json`, has events in Pascal case and input with `hookEventName`, `sessionId`, `cwd`, `workspaceRoot`; its pages say nothing about transcripts.

**Both run Claude Code's hooks.** The Agents Window loads the hooks of `~/.claude/settings.json`, `.claude/settings.json` and `.claude/settings.local.json` unless the user turns "Third-Party Imports" off (on by default), and maps `SessionStart`, `Stop`, `SubagentStop`, `SessionEnd` and four more to its own events [gb-third]. `grok` does the same under `[compat.claude] hooks` (on by default). So a hook that `git register init` wrote for Claude Code is also run by these programs, with their input. Hook commands of the Agents Window have `CURSOR_VERSION` and `CURSOR_PROJECT_DIR` in their environment, those of `grok` have `GROK_HOOK_EVENT` and `GROK_SESSION_ID`.

**Transcripts.** `~/.cursor/projects/<encoded directory>/agent-transcripts/<conversation id>/<conversation id>.jsonl`, by one user's account [cu-forum]: lines with `role` and `message.content`, whose items are `text` and `tool_use` (`name`, `input`). No results of tools, no time on any line, no ID of a call, no model. This machine has no such file.

**Consequence.** Without times a transcript gives neither `tool-commit` nor `files` (ARCHITECTURE §5.3 needs the time of a call or an edit), so a commit could be linked only through a marker in the committing process, and none is documented.

## OpenCode

Sessions lie in `~/.local/share/opencode/opencode.db` (SQLite; `OPENCODE_DB` moves it). Descriptions from early 2026 name the tables `session`, `message` and `part`; the database on this machine has `session_v2`, `session_message` and `session_part` instead, beside twenty more. The files under `storage/` that older versions wrote are not there. The pages read name no command that prints a session ([oc-cli] has `opencode debug paths db` and `opencode session list --format json` by a third party's account).

**Consequence.** gitregister has no third-party code and cannot read SQLite, and the layout of the tables changed within a year.

[gm-writing]: https://geminicli.com/docs/hooks/writing-hooks
[gm-config]: https://geminicli.com/docs/reference/configuration/
[gb-hooks]: https://docs.grok.com/build/agents-window/hooks.md
[gb-third]: https://docs.grok.com/build/agents-window/reference/third-party-hooks
[gb-tui]: https://docs.grok.com/build/features/hooks
[cu-forum]: https://forum.cursor.com/t/richer-agent-transcripts-lifecycle-data-for-observability-langfuse-stop-hooks/166592
[oc-trouble]: https://opencode.ai/docs/troubleshooting/
[oc-cli]: https://opencode.ai/docs/cli/
