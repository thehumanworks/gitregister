# M3-6c-install-review: what the review of the installer found

Milestone: M3    Agent: implementer (the one of M3-6 part b)    Depends on: M3-6-install part b

## Goal

The second-model review of M3-6 part b (`docs/plan/reviews/M3-install-commit-links.md`, verdict BLOCK) found ways in which installing or removing hooks can stop somebody's commits, remove another repository's hooks, or leave a file that cannot be restored. After this packet each finding below has a test that failed before and passes now. Findings 3 to 9 and 13 are the drain's (packet M3-5d, another agent).

## Requirements

REQ-INST-001, REQ-INST-002, REQ-INST-003, REQ-INST-004, REQ-STORE-004, REQ-CAPTURE-008, REQ-PRIV-004, REQ-NFR-004, REQ-NFR-007.

## Work (the numbers are the review's; read each finding there first)

1. **Hook changes are serialized** (ARCHITECTURE 5.9, DECISIONS D44). `init` and `uninstall` change Git hooks, by any of the three ways, while they hold the register's `lock` (`uninstall` when the register's directory is there; it creates nothing to get one). A test with two processes at the interleaving of the review (the command is written, `uninstall` runs, the event is written), made deterministic with the points the crash tests use: afterwards either both keys are there or neither, and `git commit` works. `doctor` names an event key without its command and prints the one Git command that removes it; a test.
2. **`uninstall --shared-hooks`** (D44). Lines in a hooks directory that is not the repository's own (`core.hooksPath`, in any scope, by its resolved name) are removed only with the option; without it `uninstall` says where they are, leaves them, removes the rest, and its status is 0. A test with two repositories that have a register each and one shared directory: a plain `uninstall` in one leaves the other capturing (make a commit there and see its event). `--dry-run` of `init` and the `--json` of `init` are unchanged.
10. **A section is ours by its command.** `hook.gitregister-<name>` with a command that no version of `init` writes is somebody's: `init` does not replace it (the configuration way is then not available for that hook: say so and take the next way or stop, as 5.9 orders the ways) and `uninstall` leaves it. Keys that somebody added to a section of ours stay: the two keys are unset and the section is kept. Tests for a section that was there before and for a key added after.
11. **A hook file stays readable.** A script that the lines would make larger than what `init` and `uninstall` read (1 MiB) is not changed: the one line to add by hand is printed, as for a hook that is no shell script. Tests at the largest file that is accepted and at the first that is not.
12. **No settings file inside a worktree** (ARCHITECTURE 5.9 "Agent hooks", changed today). An agent's directory whose settings file lies inside a worktree of this repository by its resolved name is left alone by `init` and `uninstall`, with the manual instructions. A test with `CODEX_HOME` and one with `CLAUDE_CONFIG_DIR` pointing into the repository, and one through a symbolic link.
14. **`private` and `allow` with records they cannot read.** When the ledger holds records of a newer format and the session is not found among the readable ones, the answer is not "no such session": status 2, the words say that a newer gitregister wrote records this one cannot read, and the sharing state is not changed. A test.
15. **A comment is no hook.** The check for a hook that somebody wired by hand recognises the command, not two words anywhere in the file: `# TODO: gitregister hook post-commit` in a script is not an installed hook, for `init --hooks files` and for `doctor`. A test with exactly that script.
16. **The counter of the query test counts the query.** In `crates/core/src/query/tests.rs` the visit counter wraps what `commit_sessions` reads, so that a scan per pair inside it would fail the test; show that it fails with such a scan put in by hand.
17. **The hook as installed, measured** [question 4]. The 20 ms of REQ-NFR-004 were measured for `gitregister hook <name>` alone. Measure the installed text in each of the three ways, in `sh`: `git commit` of one file with and without the hooks (200 runs, 95th percentile, release build, the load of the machine said), and `post-rewrite` with 1,000 pairs. Report the numbers; if the shell wrapper costs more than 5 ms say where it goes.

## Files

May create or change: `crates/cli/src/install.rs`, `install/**`, `init.rs`, `uninstall.rs`, `private.rs`, `named.rs`, `doctor/**`, `table.rs`, `help.rs`, `words.rs` (the option), `crates/core/src/install/**`, `crates/core/src/query/tests.rs` (point 16 only), `crates/host/**` only for what point 1 needs, tests of these crates, `crates/cli/tests/speed/**` (point 17).
Must not change: `docs/**`, `crates/cli/src/drain/**`, `crates/cli/src/pause.rs` (the drain's agent has it for the review's finding 6), the hook texts' meaning for a commit (status always 0, nothing printed).

## Acceptance

1. Each point has its test; say for three of them how you saw the test fail before the fix.
2. `uninstall` after `init` still gives every file and the local configuration back byte for byte in each of the three ways (the existing tests, unchanged).
3. Tried by hand with the release build in a scratch repository and a scratch `HOME`: point 2's two repositories, and point 10's foreign key. Paste the commands and what they printed.
4. `scripts/gate fast` passes; the e2e suite passes; mutation check on the changed lines.

## Out of scope

The drain, `pause` and `resume` (M3-5d), rewrites and `scan` (M3-7), agents other than Claude Code and Codex.
