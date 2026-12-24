# M3-6d: a call by hand is a hook's way everywhere
Milestone: M3    Agent: implementer    Depends on: M3-6c

## Goal
After this packet `init` never puts a second way beside a call that a person added to a hook, also in the repository's own hooks directory, and a text that a shell hook only prints is no longer taken for a call. Today a plain `init` beside a hand call in `.git/hooks` gives two events for every commit, and `echo gitregister hook post-commit` counts as an installed hook that notes nothing.

## Requirements
- REQ-INST-001: `init` installs the hooks so that every event is noted once.
- REQ-INST-003: `doctor` says what is wrong and names a command that puts it right.
- REQ-CAPTURE-008: nothing of this may block or slow a commit.

## Design
ARCHITECTURE 5.9, the last sentences of point 3 (fixed):

1. `core::install::git::call::calls`: in a shell script (first line `#!` names `sh`, `bash`, `dash`, `zsh` or `ksh`, directly or through `env`; the test for it exists for point 3) the words of an `echo` or `printf` command are no call. A command begins at the start of a line and after `;`, `&&`, `||`, `|`, `(`, `{`, `then`, `do`, `else`. `sh -c 'gitregister hook post-commit'`, `exec gitregister hook post-commit` and `VAR=1 gitregister hook post-commit` stay calls. A script of another language is read as today; the doc comment keeps that limit. How the function learns that the file is a shell script is your choice.
2. `init`, for each hook by itself: when the hook in the repository's own hooks directory holds a call by hand, `init` leaves it ("it calls gitregister already, in a line that was added by hand"), puts neither lines nor a configuration section beside it, and removes this repository's own section for that hook if there is one. This is the rule that `kept.rs` applies to a directory that `core.hooksPath` names; make it one rule, not two copies.
3. `doctor`: with a hand call and a section for the same hook it says "installed twice" and names `gitregister init`, which after point 2 puts it right. With a printed text only, the hook is not installed and `doctor` says so.
4. `uninstall` does not touch a call by hand (as today); it says where it is.

## Files
May create or change: `crates/core/src/install/git/**`, `crates/core/tests/install/**`, `crates/cli/src/install/**`, `crates/cli/src/init.rs`, `crates/cli/src/doctor/hooks.rs`, `crates/cli/src/uninstall.rs`, `crates/cli/tests/cli/install/**`, `crates/cli/tests/cli/doctor.rs`, `docs/plan/reports/M3-6d-hand-calls.md`
Must not change: the drain, `tests/e2e/**`, the hook texts that `init` writes (the speed tests depend on them).

## Acceptance
1. Tests in `crates/core/tests/install/call.rs`: `echo gitregister hook post-commit`, `printf '%s\n' "gitregister hook post-commit"`, `true && echo "run: gitregister hook post-commit"` are no calls in a shell script; `exec gitregister hook post-commit`, `sh -c 'gitregister hook post-commit'`, `FOO=1 /usr/local/bin/gitregister hook post-commit`, `if gitregister hook post-commit; then :; fi` and `echo done; gitregister hook post-commit` are calls. The same `echo` line in a script with `#!/usr/bin/env python3` is still a call.
2. A test: a repository whose own `post-commit` hook holds a hand call; plain `init --no-agents` (configuration way); one commit queues exactly one `committed` event; the configuration has sections for the other three hooks and none for `post-commit`. Seen to fail before the change (two events).
3. A test: the same with a section for `post-commit` already there (made by an earlier `init`): `doctor` says "installed twice" and exits 1; `init` removes the section; `doctor` is clean; one commit, one event.
4. A test: a shell `post-commit` hook that only prints the words: `init` installs that hook the normal way, `doctor` is clean, one commit, one event.
5. `scripts/gate fast` passes; `nix develop -c cargo test -p e2e` passes; mutation check of the changed lines with the numbers in the report.
6. Hand trial with the release build in a scratch repository (scratch `HOME`, Claude Code's variables unset), output in the report.

## Out of scope
The drain; agents' settings files; hook managers' own configuration files (husky, lefthook): only the hook files they produce are read.
