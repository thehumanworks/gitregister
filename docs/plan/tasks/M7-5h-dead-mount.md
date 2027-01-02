# M7-5h-dead-mount: a path that never answers holds up no drain
Milestone: M7    Agent: implementer    Depends on: M7-5d (on main)

## Goal
Item 142 of `docs/plan/tasks/M7-5-hardening.md`: a transcript that names a file on a dead mount no longer hangs the drain, and the lock is free again. In passing, items 140 and the first half of 143.

## Requirements
REQ-CAPTURE-008, REQ-NFR-004 (a hook fails open and is fast), REQ-PRIV-004 (what is excluded or outside: what is not known to be inside counts as outside, and an exclusion is never lost because a path did not answer).

## Design
1. Find every place where a path that comes from a transcript or an agent's input is looked at on disk (`crates/cli/src/real_paths.rs` and whoever uses it: drain, import, scan, blame, worktrees; also `metadata`, `read_link`, `canonicalize` elsewhere). Say in the report which of them runs in the background or holds the lock.
2. std has no time limit for a look at a file. A thread that is blocked in the kernel can keep the whole process, and with it the lock, from ending, so test that before you rely on threads. A child process that does the looks and can be left behind is one way; a cheaper one is welcome. No third-party crates, no `unsafe`.
3. The limit is for the whole of one drain or command, not per path: a transcript can name thousands of paths on one dead mount. After the first one that does not answer, nothing below that place is asked again.
4. What a path that did not answer counts as: the same as today's "cannot be resolved", and on the safe side for privacy: it is compared by its name as written, it is outside, and `register.exclude` holds for it as written. Say what that changes and prove that nothing excluded is stored because of it.
5. The common case (every path answers) must not get measurably slower: measure a drain before and after with a transcript of many edited files, release build, and put the numbers in the report.
6. A real test of a mount that never answers: M7-5d used a small FUSE server (`.work/_scratch/m75d/`); for the suite a test seam that stands in for the slow look is enough.
7. **140:** the end-to-end sandbox gives Git an empty file inside the sandbox instead of `/dev/null` as global and system configuration (`tests/e2e/src/sandbox.rs`).
8. **143, first half:** `forge::capture_within` (`crates/host/src/forge.rs`) waits without a limit after its kill and leaves what the child started; it is to use what `capture_each` does.

## Model
none unless the design needs a step that the queue's protocol does not have: then stop and report.

## Files
May change: `crates/cli/src/real_paths.rs`, `crates/host/src/{process,real,forge,host,fake}.rs` and their tests, `crates/cli/src/machine.rs`, the callers of `RealPaths` only as far as the signature asks (`drain*`, `import*`, `scan*`, `blame/path.rs`, `worktrees.rs`, `install/agents.rs`; other work changes some of these files now, so keep such edits small), `tests/e2e/src/sandbox.rs`, tests.
Must not change: `crates/cli/src/{sync,purge,sessions,doctor,repair}*`, formats, the models.

## Acceptance
A test that fails first for each point; `scripts/gate fast`; the end-to-end targets that drain (capture, attribution, hooks, drain_ends, concurrency) and forge; sentences for ARCHITECTURE in the report `docs/plan/reports/M7-5h-dead-mount.md`.
