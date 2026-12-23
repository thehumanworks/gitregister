# M2-3c-scope-places: places that say nothing about the scope
Milestone: M2    Agent: implementer    Depends on: M2-3b-cli-fixes

## Goal
DECISIONS D37 and ARCHITECTURE 5.3 step 3: a directory or a written file under the agent's own directory or under a temporary directory of the system counts neither as inside nor as outside the repository. After this packet `import` (and with it every later capture) decides the scope that way, and the decision is backed by counts over real transcripts.

## Requirements
- REQ-PRIV-004: a session that worked outside the repository is not shared until a person allows it.
- REQ-CAPTURE-003: what is captured states its scope.

## Design
- The adapter names the agent's own directory as a pure function of what the host hands in (home directory, the environment values that move it: `CLAUDE_CONFIG_DIR`, `CODEX_HOME`). The functions that say where a session's files lie already take these; reuse them.
- The temporary directories: `/tmp`, `/var/tmp`, the value of `TMPDIR` when it is an absolute path. The host hands them in; core decides.
- Core gets the set of such places beside the worktrees and leaves a place under one of them out of the comparison. Names are compared as written and as resolved, through the one `RealPaths` of the import. A place is under such a directory only by whole path components.
- A temporary directory that any worktree of the repository lies under (by either name) is left out of the set: a repository that lives in `/tmp` treats `/tmp` like any other place. The end-to-end tests live in such directories, so they see the old behaviour.
- A session whose every directory is such a place has no directory inside a worktree and is `mixed`.
- `register.exclude` is not touched by this: an excluded path under a temporary directory still excludes.

## Counting
An example program in `crates/adapters/examples/` (as `codex_counts.rs`) or a script under your copy's `.work` that reads the real transcripts under `~/.claude/projects` and `~/.codex/sessions` through the adapters and prints numbers only: how many main sessions have a directory; of those, how many write (or have a directory) outside the first directory they name, by class of place (the agent's own directory, a temporary directory, elsewhere); how many are `mixed` by the old rule and by the new one. It prints no path, no name and no text, and nothing of a transcript is copied or shown. The first directory stands in for the worktree, which nobody knows for an old session; say so beside the numbers.

## Files
May create or change: `crates/core/src/capture/**`, `crates/cli/src/import/**`, `crates/cli/src/import.rs`, `crates/cli/src/real_paths.rs`, `crates/adapters/src/**` (only the function that names the agent's directory), `crates/host/src/**` (only what hands in `TMPDIR`), their tests, `crates/adapters/examples/**`.
Must not change: `tests/e2e/**`, the specification.

## Acceptance
1. Tests that fail first: a session that wrote a plan file under the agent's directory is `repo`; one that wrote under `/tmp` (as written and through `/private/tmp`) is `repo`; one that wrote in a sibling repository is `mixed`; one that wrote a file in the home directory outside the agent's directory is `mixed`; a session with directories only under a temporary directory is `mixed`; `TMPDIR` that is relative or empty is ignored; a directory named `/tmpx` is not under `/tmp`; a repository under `/tmp` with a second repository beside it that the session wrote in is `mixed`.
2. `cargo test -p e2e --test capture --test footprint --test repositories --test concurrency --test commands` passes against the built binary; in particular `an_edit_outside_the_repository_makes_a_session_mixed` still passes.
3. `scripts/gate fast` passes; mutation check on the changed core functions.
4. The report gives the counts.

## Out of scope
Sharing itself (M4). Any other exception.
