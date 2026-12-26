# How Claude Code and Codex tell a tool about a session

Compiled 2026-12-23 for the capture milestone (M3). It answers three questions: which hooks the two programs offer, what a hook is given, and what a commit made by one of their shell commands carries in its environment.

How much each part rests on:

| Part | Source | Confidence |
| --- | --- | --- |
| Claude Code hooks, settings, transcript paths | The documentation pages [hooks][cc-hooks], [settings][cc-settings], [sessions][cc-sessions], [environment variables][cc-env], read through a tool that summarises pages | Medium: field names should be checked against a real hook call before they are relied on (packet M3-4 does that with a recorded input) |
| Claude Code environment in a shell command | Observed in this project's own sessions (names of variables only): `CLAUDECODE`, `CLAUDE_CODE_SESSION_ID` (36 characters, the shape of a UUID), `CLAUDE_CODE_CHILD_SESSION`, `CLAUDE_CODE_ENTRYPOINT` | High for version 2.1.35x |
| Codex hooks and configuration | The documentation pages [hooks][cx-hooks], [configuration][cx-config], [environment variables][cx-env], read the same way | Medium |
| Codex environment in a shell command | Observed in a real run on 2026-12-24 (names only, Codex 0.180.0-alpha.5.1): `CODEX_THREAD_ID`, `CODEX_SESSION_ID`, `CODEX_TOOL_CALL_ID`, `CODEX_VERSION`, `CODEX_CI`, `CODEX_SANDBOX_NETWORK_DISABLED`, `CODEX_APPLY_PATCH_PRESERVE_LINE_ENDINGS`. The documentation lists none of them. The commit of that run was linked to its session by `CODEX_THREAD_ID` | High for this version; see "A real run" below |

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

**Environment of a shell command the model runs.** Not documented. A command's environment has `CODEX_THREAD_ID` (seen in a real run, below), so a commit names its thread as a Claude Code commit names its session.

**Transcripts.** `$CODEX_HOME/sessions/<year>/<month>/<day>/rollout-<time>-<thread id>.jsonl` (seen on this machine; not documented). The thread ID is in the file's name.

## What this means for the design

1. **A marker can name its session, not only its program.** With `CLAUDE_CODE_SESSION_ID` (and `CODEX_THREAD_ID`, confirmed on 2026-12-24) the commit hook knows which session committed. Two sessions of one program in one worktree no longer make the marker useless (DECISIONS D33).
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

## A real run (2026-12-24)

The owner approved one real Claude Code session and one real Codex session in a scratch repository on this machine. The binary was `dev` at `8eb18bc` with packet M4-2d (`nix build`), Git 2.56.1, macOS. The repository lay outside this project, `init` ran with a scratch home directory (so the agent hooks went into files there and not into the owner's), and the agents ran with a clean environment and the owner's login. Prompts were harmless (make a file, commit it).

| Run | What happened | What it shows |
| --- | --- | --- |
| Claude Code 2.1.356, `claude -p`, the scratch `settings.json` given with `--settings`; the session writes a file and commits | One session recorded, with its transcript (434 KiB), model, client `sdk-cli`, version, four steps. The commit has an `agent` link with the evidence `env:claude-code`, `files:1` and `tool-commit`, from two observations | The hooks that `init` writes are accepted by the real program. The marker, the file evidence and the time evidence all hold for a real transcript |
| Claude Code, a second session that writes a file and does not commit | Recorded with no link, three steps, nothing left in the queue | The agent hooks alone record a session: no commit was there to find it |
| Codex 0.180.0-alpha.5.1, `codex exec`, sandbox `workspace-write` with `.git` added to `writable_roots`, no agent hooks (Codex runs them only after the owner reviews them in `/hooks`); the session commits a file | One session recorded with its transcript and model. The commit has an `agent` link with `env:codex` and `tool-commit` | A Codex commit finds its session without agent hooks (D33, D42): `CODEX_THREAD_ID` is in the environment of a command and names the session under which the transcript lies. With `.git` among the writable roots the commit and the register's writes work inside the sandbox |

After the three sessions `doctor` had no failure and `verify` passed in structure, history and content.

What this run did not look at: Codex's agent hooks (not reviewed, so never run); a sub-agent; a session that is resumed, compacted or runs for hours; an amend or a rebase by an agent; a commit by Codex in a sandbox where `.git` is read-only (Codex's default for `workspace-write`: the commit itself fails there, so there is nothing to record); the IDE and desktop clients; Linux. The Codex session made its file with a shell command, so nothing is known yet about `files:<n>` for a file that Codex writes with its patch tool.

One thing to know when repeating it: on this machine `codex exec` needs `-c daybreak=false`, as `scripts/codex` already passes.

## Sharing against a real GitLab project (2026-12-26)

One run, approved by the owner, with made-up data only (the demo repository `tinycache`, two invented sessions and a sub-session, an invented token in a tool result). A private scratch project was created on gitlab.com with `glab api`, used over https with Git 2.56.1 and the credential helper of `glab`, and removed afterwards (GitLab first only scheduled the removal; a second request with `permanently_remove` removed it, and the project then answered 404). The binary was dev's (`5540efd` product code).

What happened, each command with status 0 unless said:
- `git push` of `main`; `share <remote> all`; `private <session>` for one session; `sync --dry-run` listed 4 links and 3 session records and 2 transcripts (24.1 KiB, 4 redactions) to send, 2 records held back as unpublished (the commit before an amend, which is not on the remote) and 1 record and 1 session held back as private.
- `sync` sent exactly that. `git ls-remote` showed `refs/heads/main`, `refs/register/ledger` and two `refs/register/sessions/...` refs: GitLab takes refs under `refs/register/`. No ref of the private session. A second `sync` said unchanged.
- A second clone made with `git clone` from GitLab, then `init --no-agents` and `sync origin`: "arrived: 4 links, 3 session records"; `log`, `show` and `sessions` showed the same links, evidence and sub-session as the first clone; `transcript` of a shared session was status 2 "not here" (fetching on demand is M4-5a); the private session was "never captured here"; `verify` passed.

What this does not cover: ssh; GitHub; a protected or push-ruled project; a project that others push to at the same time; a merge request; big transcripts; a second run. The transcripts' objects were sent but nobody read them back from GitLab, because no command fetches them yet.
