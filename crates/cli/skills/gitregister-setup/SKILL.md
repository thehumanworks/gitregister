---
name: gitregister-setup
description: Use when setting up gitregister capture, checking Git and agent hooks, or diagnosing missing sessions and commit links.
---

# Check capture and preview setup

Run these commands in the target repository. Substitute `gitregister` for
`git register` if you have only the standalone binary. Installing a skill
leaves capture settings alone.

## Diagnose first

1. Run `git register status --json`. Exit 0 with a null `store` means this
   repository has no register. On error, report the problem before attempting
   setup. For an existing store, check `capture.isPaused`, `waiting` and
   `lastFailure`. A commit may still be waiting for its session.
2. Run `git register doctor`. Read the checks for the repository and the
   affected agent. Exit 1 means a check failed. Warnings alone return 0.
   Report the relevant finding and suggested fix. Leave an intentional pause
   in place.

## Preview the smallest change

Run `git register init --dry-run` to see which files would change. By default,
setup creates a private store inside Git's directory, installs Git hooks and
configures hooks for agents it finds. Agent settings apply across repositories.
To limit the preview, add `--agent codex` or `--agent claude-code`. Use
`--no-agents` to leave all agent settings alone.

Explain the scope before applying changes. Capture can store prompts, tool
calls and responses. Redaction can miss secrets. Setup alone sends nothing to
a remote. Keep diagnostics private and omit transcript text.

If the user requested these changes, repeat the preview command without
`--dry-run`. Otherwise stop at the preview. Check each result because
setup can succeed in part.
Codex users must review new hooks with `/hooks`. Run `git register doctor`
and `git register status` again. Report which hooks are configured, what still
needs attention and whether capture has actually been observed.
