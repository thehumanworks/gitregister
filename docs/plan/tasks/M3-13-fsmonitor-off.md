# M3-13-fsmonitor-off: no Git call of gitregister starts the user's file-system monitor
Milestone: M3    Agent: implementer    Depends on: M3-7a-rewrites, M2-5c-host-reads

## Goal
After this packet no Git command that gitregister runs (in a hook, the drain, a query or a transport command) runs the program that `core.fsmonitor` names or starts Git's file-system daemon. Today the drain's `diff-tree` does both, inside the user's commits.

## Requirements
- REQ-STORE-004: nothing of the code repository is written (the daemon makes `.git/fsmonitor--daemon` and a socket or a cookie directory).
- REQ-CAPTURE-008, REQ-NFR-003: the tool runs inside other people's commits: it starts no program of theirs that Git would not start for the command they ran, and stays fast.

## Design
ARCHITECTURE §7.1, the bullet "`core.fsmonitor=false` in every Git command". Found on 2026-12-25 by the implementer of M5-4 with Git 2.34.8 and 2.56.1: `crates/cli/src/drain/history.rs` calls `diff-tree --stdin --always --root --diff-merges=first-parent …`; with `core.fsmonitor=<program>` both Gits run the program, with `core.fsmonitor=true` Git 2.56.1 starts the daemon (2.34.8 only warns). `rev-list`, `cat-file --batch-check` and `patch-id` did neither. `show`, `log` and `blame` drain first, so they do it too when events wait.

Fixed:
1. One place: `crates/host/src/environment.rs`, where every Git command gets its environment. `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_<n>`, `GIT_CONFIG_VALUE_<n>` (Git 2.31 and later) carry `core.fsmonitor=false`. The user's own variables of that kind are removed first, as today. No command form changes; forms that already name `-c core.fsmonitor=false` keep it.
2. It holds for every kind of command the host builds: code repository, store, transport. Find out whether a command of the store or of the transport would have loaded an index at all; say what you found.
3. A child that Git starts (a hook of the user's in a transport command, a credential helper, a clean filter, ssh) inherits these variables. Find out with both Gits whether that changes anything for it that matters (a `git` that the user's hook runs would see `core.fsmonitor=false`: say in the report whether that is so and for which commands of ours a user's program can run at all). If it is so and matters, stop and tell the architect before building around it.

The implementer's choice: how the tests see that no program ran and no daemon started.

## Files
May create or change: `crates/host/src/environment.rs`, tests of `crates/host` and `crates/cli` (the drain's and the hooks' tests), `tests/e2e/tests/**` for the footprint test, `docs/plan/reports/M3-13-fsmonitor-off.md`.
Must not change: `crates/host/src/code_commands.rs` (two other packets change it now), any command form.

## Acceptance
1. A test with real Git, both Gits: a repository with `core.fsmonitor=<a program that leaves a mark>`, an agent session and a commit; after `git commit` (the hooks and the drain ran) and after `show`, `log`, `sessions`, `status`, `doctor`, `verify` with waiting events: no mark. Seen failing before the change for the drain.
2. The same with `core.fsmonitor=true`: no `fsmonitor--daemon` directory in the Git directory and no daemon process for that repository afterwards. The test stops any daemon it may have started in its own repository (`git fsmonitor--daemon stop` there) also when it fails. Three old daemons of `/opt/homebrew/bin/git` run on this machine: not ours, leave them.
3. A host test over every kind of command the host builds (real and fake host): the environment has the three variables, and a `GIT_CONFIG_COUNT` of the caller with other keys does not reach Git.
4. The time of the hooks does not grow: the existing bounds hold.
5. `scripts/gate fast` and the e2e package pass.

## Out of scope
The `blame` and `resolve` forms (M5-3, M5-4). A time limit for Git calls (M7-5 item 16).
