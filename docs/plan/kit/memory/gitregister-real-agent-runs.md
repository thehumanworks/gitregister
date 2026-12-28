---
name: gitregister-real-agent-runs
description: "The user approved real Claude Code and Codex session runs in a scratch repository on this machine for gitregister's capture check"
metadata:
  node_type: memory
  type: project
  originSessionId: 98af8b21-13e7-471e-80ce-1043731aaa8a
  modified: 2026-12-24T17:13:21.548Z
---

On 2026-12-24 the user answered "Yes of course, whatever keeps the project moving" to: "Want me to run one real Claude Code session and one real Codex session in a scratch repository on this machine, using your logins?"

**Why:** the capture milestone (M3) only closes after a real agent run; stand-in agents cannot show what the real hooks send.

**How to apply:** real `claude -p` and `codex exec` runs in a scratch repository under `.work/` are approved for this check, with short harmless prompts. My reading (not the user's words): a repeat of the same check after a fix is covered. Not covered: live tests against GitHub or GitLab repositories, creating tokens or accounts, changing the user's real `~/.claude`, `~/.codex` or `~/.gitconfig` files. See [[gitregister-remote-push]] and [[gitregister-roles]].
