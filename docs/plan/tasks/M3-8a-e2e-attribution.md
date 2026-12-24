# M3-8a-e2e-attribution: the attribution and hook rows, end to end

Milestone: M3    Agent: acceptance-tester    Depends on: M3-5c-drain-commits, M3-6-install (both on `dev`)

## Goal

Black-box tests of the automatic flow, written from the specification alone: after `git register init` in a scratch repository, simulated agent sessions and ordinary Git commands lead to the links that ARCHITECTURE 5.2 states, with no gitregister command in between except the query that reads the result. The attribution and hook rows of the scenario matrix (ARCHITECTURE 9.1) each have at least one test.

## Requirements

REQ-CAPTURE-001, REQ-CAPTURE-002, REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-LINK-005, REQ-LINK-007, REQ-LINK-008, REQ-INST-001, REQ-INST-002, REQ-INST-004, REQ-PRIV-004, REQ-NFR-003 (read each in `docs/spec/PRODUCT.md` and name it in the tests that cover it).

## How a session is simulated (all from the specification; do not read `crates/`)

- A scratch `HOME` with `.claude/` and `.codex/` directories, so that `init` installs the agents' hooks there (ARCHITECTURE 5.9). Never the real home: unset `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `CLAUDECODE`, `CLAUDE_CODE_SESSION_ID`, `CODEX_THREAD_ID` in every child process unless the test sets them on purpose.
- A transcript file in the agent's folder, written by the test in the native format (FORMATS 5.3 for Claude Code, 5.4 for Codex), with times around the real time of the commits the test makes, because the link decision compares them (ARCHITECTURE 5.2).
- The agent's hook calls: read the command that `init` wrote for each hook event from the agent's settings file and run it with `sh -c`, giving it on standard input the JSON that the agent would give (`docs/research/agent-hooks.md`).
- A commit "by the agent": `git commit` with the agent's marker variables in its environment (DECISIONS D33), made between the start and the end of a shell tool call that the transcript states. A commit "by a person": the same without them.
- The result is read with `git register show <commit> --json` and `sessions --json` (FORMATS 8). The drain that the hooks start runs in the background: wait for a result with a bounded retry, never with a fixed sleep alone. `status --json` says what still waits.

## Scenarios (one test or more each)

Attribution:
1. Agent commit: marker naming the session, shell call around the commit with the commit ID in its output → `agent`, evidence `env:claude-code` and `tool-commit`. The same for Codex.
2. Marker but no shell call in the transcript (the agent's hooks are not installed at all: `init --no-agents`; the session is found through the marker, D33) → `agent`, `env:<provider>`.
3. Human commit while a session is open that did not touch the committed files and runs no command → no link (REQ-LINK-007).
4. Human commit while a session runs a long shell command that is not a Git command → no link.
5. Human commit of a file the session edited, after the session ended → `assisted`, `files:1`; two of three files → `files:2`.
6. A file the session edited, committed once by hand (`assisted`), then changed and committed again by hand without the session touching it → the second commit has no link (the previous commit of the path is after the edit).
7. The same relative path in two linked worktrees: the session edited it in worktree A, a person commits the same path in worktree B → no link.
8. Two sessions at once in one worktree, each commits with its own marker → each commit is linked to its own session only.
9. Two sessions at once, markers without names (unset the ID variable, keep `CLAUDECODE=1`), only one has the shell call around the commit → that one.
10. Partial commit (`git add -p`-like: stage one of two edited files with `git add <one>`) → `files:1`, and the later commit of the other file is linked too.
11. A sub-agent's file (FORMATS 5.3, `subagents/`) edited the file; the commit is by hand → the link names the session REQ-CAPTURE-010 says.
12. Capture is redacted: a transcript with a secret of DETECTORS.md in a prompt; `transcript` of the captured session does not contain it, and no file under `.git/register` does (search the bytes, loose objects unpacked with `git cat-file`).

Hooks (each for the three ways of ARCHITECTURE 5.9: `files`, `config`, `lines`, where the way applies):
13. Existing `post-commit`, `prepare-commit-msg`, `post-rewrite` and `pre-push` scripts still run, with their arguments and standard input (record them to a file and compare with a run without gitregister), and their exit status still decides (`pre-push` exit 1 refuses the push; a failing `prepare-commit-msg` stops the commit) .
14. A `core.hooksPath` directory with scripts: the same.
15. The binary is removed after `init`: commit, amend, rebase and push all succeed, print nothing new, and take no longer than without the hooks by more than a generous bound.
16. `uninstall` gives back every hook file and the configuration byte for byte; `uninstall --agents` gives back the agents' settings files byte for byte.
17. `pause`: commits and session events while paused leave nothing new in `sessions` after `resume` unless a later event of that session arrives (state what the specification says and test that).
18. A commit in a repository without `init` but with the agents' hooks installed in the home (another repository installed them): nothing is created in its `.git`.
19. Footprint after all of the above: `git status --porcelain` empty, no ref outside `refs/register` of the store changed by gitregister, `git log --all` in the code repository shows no register commit.

## Files

May create or change: `tests/e2e/tests/attribution.rs`, `tests/e2e/tests/hooks.rs`, `tests/e2e/src/**` (helpers; keep what existing tests use).
Must not change: anything else. Do not read `crates/`.

## Acceptance

1. Each scenario has a test that names its requirement. A scenario where the binary does something else than the specification says stays as a failing test only if you are sure of the reading: then list it under "Findings" in the report with the command, what the specification says (section and sentence) and what happened. Do not bend the test to the binary. Where the specification is silent or unclear, say so and test nothing.
2. The tests pass three times in a row apart from the findings, also while the machine is busy.
3. `scripts/gate fast` passes (the e2e tests are not part of it; say the e2e result separately).

## Out of scope

Rewrites (after M3-7a), `scan`, sharing; a real Claude Code or Codex run (M3-8b, needs the owner).
