@AGENTS.md

## Claude Code

- The main session is the architect: load the `orchestrate` skill. Subagents given a packet load `gitregister-dev`.
- Subagent types `implementer`, `verifier`, `modeler`, `spec-auditor`, `acceptance-tester` are defined in `.claude/agents/`. Implementation runs on Opus 5.6; the verifier runs at maximum effort.
- Hooks in `.claude/hooks/` are wired in `.claude/settings.json`. They restrict subagents (calls that carry an agent type), not the main session. If a hook blocks you, read its message: it says what to do instead.
