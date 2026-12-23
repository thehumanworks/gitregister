# How Claude Code and Codex tell a tool about a session

Compiled 2026-12-23 for the capture milestone (M3). It answers three questions: which hooks the two programs offer, what a hook is given, and what a commit made by one of their shell commands carries in its environment.

How much each part rests on:

| Part | Source | Confidence |
| --- | --- | --- |
| Claude Code hooks, settings, transcript paths | The documentation pages [hooks][cc-hooks], [settings][cc-settings], [sessions][cc-sessions], [environment variables][cc-env], read through a tool that summarises pages | Medium: field names should be checked against a real hook call before they are relied on (packet M3-4 does that with a recorded input) |
| Claude Code environment in a shell command | Observed in this project's own sessions (names of variables only): `CLAUDECODE`, `CLAUDE_CODE_SESSION_ID` (36 characters, the shape of a UUID), `CLAUDE_CODE_CHILD_SESSION`, `CLAUDE_CODE_ENTRYPOINT` | High for version 2.1.35x |
| Codex hooks and configuration | The documentation pages [hooks][cx-hooks], [configuration][cx-config], [environment variables][cx-env], read the same way | Medium |
| Codex environment in a shell command | The names `CODEX_THREAD_ID` and `CODEX_TOOL_CALL_ID` occur in the Codex binary installed here. The documentation lists neither | Low: nobody has yet looked at the environment of a command that Codex ran. The end-to-end packet of M3 does |

## Claude Code

**Events that matter here.** `SessionStart` (a session begins or resumes; it cannot block; its matcher values are `startup`, `resume`, `clear`, `compact`, `fork`), `Stop` (the model finished a reply; this is every turn, not the end), `SubagentStop` (a sub-agent finished), `SessionEnd` (the session ends; it cannot block). There is no event for a pause.

**What a command hook is given**, as one JSON object on standard input: `session_id`, `transcript_path`, `cwd`, `hook_event_name`, and more that this project does not need. `SessionStart` adds `source`, `SessionEnd` adds `reason`. `SubagentStop` adds `agent_id`, `agent_type` and `agent_transcript_path`; its `transcript_path` is the parent session's file. The documentation says the transcript file "is written asynchronously and may lag the in-memory conversation".

**Configuration.** The key `hooks` of a settings file maps an event name to a list of groups, each with an optional `matcher` and a list `hooks` of handlers (`type: "command"`, `command`, optional `timeout` in seconds, optional `async`). Files: `~/.claude/settings.json` (user), `.claude/settings.json` (project, shared), `.claude/settings.local.json` (project, local), managed settings. Hooks from all files run; the same handler in two files runs once.

**What a hook's result means.** Exit 0 with nothing on standard output changes nothing. Text on standard output of a `SessionStart` hook is added to the model's context, so a hook of this project prints nothing. Exit 2 blocks `Stop` and `SubagentStop`. Any other status is a non-blocking error. A command hook has 600 seconds by default; the hooks of `SessionEnd` share 1.5 seconds.

**Environment of a shell command the model runs.** `CLAUDECODE=1` and `CLAUDE_CODE_SESSION_ID` are set in the commands of the Bash tool and in hook commands. A commit made by such a command therefore carries the ID of its session into Git's hooks.

**Transcripts.** `~/.claude/projects/<project>/<session-id>.jsonl`, where `<project>` is the working directory with every character that is not a letter or digit replaced by `-` (cut at 200 characters with a hash added). Sub-agents: `<project>/<session-id>/subagents/`. `CLAUDE_CONFIG_DIR` moves `~/.claude`. Transcripts are deleted after `cleanupPeriodDays` (30 by default), which is one more reason to capture early.

## Codex

**Events.** `SessionStart`, `Stop`, `SubagentStart`, `SubagentStop`, `SessionEnd` and others, in the same shape as Claude Code's.

**What a command hook is given**, on standard input: `session_id` (for a sub-agent, the parent's), `transcript_path` (a string or null), `cwd`, `hook_event_name`, `model`. `SubagentStop` adds `agent_id` and `agent_transcript_path`.

**Configuration.** `$CODEX_HOME/hooks.json` (`~/.codex` by default), `.codex/hooks.json` in a trusted project, or `[hooks]` tables in `config.toml`. The shape of `hooks.json` is that of Claude Code's `hooks` key.

**A hook does not run until the user has trusted it.** Hooks that an administrator did not install "must be reviewed and trusted" in the program (`/hooks`) before they run. A tool can write the configuration; it cannot make the hook active. This is the largest difference from Claude Code.

**What a hook's result means.** Exit 0 with no output changes nothing. Plain text on standard output is invalid for `Stop` and `SubagentStop` and becomes context for `SessionStart`: print nothing. `SessionEnd` has one second.

**The older `notify` setting** runs a program after each turn with one JSON argument (`type`, `thread-id`, `turn-id`, `cwd`, …). It has no transcript path and is not used here.

**Environment of a shell command the model runs.** Not documented. The binary contains `CODEX_THREAD_ID`; if a command's environment has it, a commit names its thread as a Claude Code commit names its session.

**Transcripts.** `$CODEX_HOME/sessions/<year>/<month>/<day>/rollout-<time>-<thread id>.jsonl` (seen on this machine; not documented). The thread ID is in the file's name.

## What this means for the design

1. **A marker can name its session, not only its program.** With `CLAUDE_CODE_SESSION_ID` (and `CODEX_THREAD_ID`, once confirmed) the commit hook knows which session committed. Two sessions of one program in one worktree no longer make the marker useless (DECISIONS D33).
2. **A commit can find its transcript without any agent hook.** The session ID and the working directory give the path of a Claude Code transcript; the thread ID is in the name of a Codex rollout file. So a commit that an agent made is captured even where the agent's hooks are not installed or not trusted.
3. **Codex capture cannot be made fully automatic by `init`.** `init` writes the hook configuration and says that the user must trust it once; `doctor` cannot see whether that happened, and says so. Until then Codex sessions arrive through point 2 and through `scan`.
4. **Hooks of this project print nothing and exit 0**, whatever happens, in both programs.

[cc-hooks]: https://code.claude.com/docs/en/hooks.md
[cc-settings]: https://code.claude.com/docs/en/settings.md
[cc-sessions]: https://code.claude.com/docs/en/sessions.md
[cc-env]: https://code.claude.com/docs/en/env-vars.md
[cx-hooks]: https://learn.chatgpt.com/docs/hooks
[cx-config]: https://learn.chatgpt.com/docs/config-file/config-reference
[cx-env]: https://learn.chatgpt.com/docs/config-file/environment-variables
