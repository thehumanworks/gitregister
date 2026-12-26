# M3-17-commit-during-hooks-move: audit

Date: 2026-12-26. Change: scratch commit `1a58786` over `f6586db` in `.work/m317` (`.work/_architect/m317.patch`). Auditor: the agent that audited M3-14. Verdict: **FIX**, 0 BLOCK, 1 MAJOR, 6 MINOR. macOS, Git 2.56.1 and 2.34.8, compared with a build of `f6586db`.

## What holds (the auditor's trials)

- Failure paths: a `config.lock` before each of the 8 configuration writes (for that call only, and left there), a `.git` that cannot be written, no room on the disk, a configuration behind a link to a read-only directory: status 1, every hook that did not move has its file with its bits, the message names the lock or the write, and a second run finishes the move. 90 kills at random moments, then `init`, the move or `uninstall`: all finished, no commit failed.
- Somebody else's content: lines before and after ours, files without bits from the start, a linked hooks directory, a linked hook, a hard link, `core.hooksPath` (absolute, relative), a worktree, a bare repository: foreign bytes and bits unchanged. The `chmod +x` hint is safe to paste for a path with quotes and `$(…)`.
- Noted twice: commits, amends, a rebase and a squash with files and configuration both in place give the same links, observations, `log`, `sessions` and trailers as one installation. Only `status` can count a `pre-push` event twice during the wait.
- An `init` that deletes nothing takes 0.05 to 0.12 s. The M3-14 tests and the auditor's M3-14 breaks hold.
- Failed commits, 30 runs each, load 15 to 52: 1 of 30 (Git 2.56.1, new files; `prepare-commit-msg': Permission denied`), 0 of 30 in the three other cases.
- 13 of 14 breaks caught; no existing expectation weaker.

## Findings and what was decided

1. **MAJOR: a commit that began before the move can lose its event.** A Git 2.56 that read its configuration before `post-commit` was written there knows only the file; when the file has lost its bits by then, no hook runs, and the commit has no link (4 of 156, 1 of 219, 11 of 120 with new files, 3 of 180 with files that ran before; 10 of 86 before the change; 0 of 337 with one more wait in the auditor's trial). Certain for a commit that waits in an editor or in the user's own hook during the move, and for a long `rebase -x`. Decided: for `post-commit` and `post-rewrite` the move waits a second between writing the configuration and taking the bits (the command then takes about two seconds, once); a test holds a commit that started before the move and reaches its hook within that second. 5.9 names what remains (a commit that takes longer than the wait from its start to its hook) and that `scan` finds such a commit (M3-7b).
2. MINOR, specification: with a slow hook of the user's own in the configuration (a `pre-push` that runs tests), a commit or push that overlaps the move fails for certain (`cannot exec …: No such file or directory`), because Git finds our file, runs the user's hook for longer than the wait, and then starts a file that is gone. Decided: 5.9 names it in its own words.
3. MINOR: `byHand` was used for the `chmod +x` hint, against FORMATS 8 (it is the one line to add to a hook file). Decided: a key of its own, `command` (FORMATS 8, written).
4. MINOR: the message about a file whose bits came back during the wait names plain `init`, which undoes a move to the configuration. Decided: it names the command that was run, with its options for the way of the hooks.
5. MINOR: the new `doctor` warning says "the hooks are in effect in <config>" when only some are. Decided: the words follow what is there.
6. MINOR: `doctor` says `ok` when the hooks are in the configuration and a file with our lines and somebody's own has no bits, so Git does not run that person's line. Decided: `doctor` warns and gives the `chmod +x` command.
7. MINOR: no test covers the quoting of the path in the hint. Decided: a test with a path that has a quote, a space and `$(…)`.

Notes: after the move a Git 2.34.8 runs no hook (150 of 189 and 267 of 327 commits without a link), as `init` says beforehand. With a `hooks` directory that cannot be written all four hooks end installed twice, status 1, and `doctor` says so. A global `enabled = false` for one of our hooks is not noticed by `doctor` (M7-5).

## Not verified by the audit

`scripts/gate`, the complete end-to-end package, Linux, a really full disk, a quiet machine, `init --hooks files` under commits, the lock (packet M3-19).

## Round 2 (2026-12-26, in `30e9d13`, joined with M3-19 onto dev with M3-9)

**ACCEPT. 0 BLOCK, 0 MAJOR, 3 MINOR (new).** All seven findings are closed. macOS only; "round 1" is the program of `1a58786`.

- The lost event: with commits in a loop over the whole move (Git 2.56.1, load 16 to 77), round 1 lost 3 links of 2,512 commits in 90 runs, round 2 none of 1,281 in 90 runs; a commit that began before the move and needs 0.6 s kept its link in 6 of 6 tries. Round 1 was refused the lock in 20 of 45 random-start runs, round 2 (with M3-19) never.
- Times, one run each: the move 2.43 s (1.29 s before); an `init` that changes nothing 0.11 to 0.12 s; the move back 0.20 s; `uninstall` 1.36 s. A move killed in the second wait and run again waits once, one killed in the first wait waits twice.
- Failed commits, one commit per move, both programs in random order: 3 of 710 with round 1 and 3 of 710 with round 2 (Git 2.56.1 and 2.34.8, random start and common start), all six `cannot exec '.git/hooks/prepare-commit-msg': Permission denied`: the known window of ARCHITECTURE 5.9, not wider. The implementer's 9 in 140 was not reproduced, and its explanation (the common start) was not confirmed either (0 of 220 for both programs).
- `command` in place of `byHand`, the message that names the option, `doctor`'s words for a move in part, the `warn` for a user's line that Git does not run (the fix `gitregister init --hooks config && chmod +x '<path>'` is right: with `chmod` alone `doctor` says "installed twice"), the printed line pasted into `/bin/sh` for paths with a space, both quotes, `$(…)`, backticks, `;`, `#`, a leading dash and a backslash: closed. Eight hand breaks of round 2's lines were all caught; 212 tests of `install`, `doctor`, `init` pass.

New findings and what was decided:

1. MINOR: when all four hook files have somebody's own lines, the move does not wait (`install/git_hooks.rs`, `is_known` counts only files that are ours alone), and a commit that began before the move and needs 0.6 s lost its link in 6 of 6 tries. Decided: the first wait happens also then (ARCHITECTURE 5.9); round 3.
2. MINOR, specification: a move ended in the first wait shows as "installed twice" for `post-commit` and `post-rewrite`, and 5.9 did not name the new `warn`. Written.
3. MINOR, wording: the fix is always `gitregister init …` without `--no-agents`. M7-5 item 54.

Not verified by this look: `scripts/gate`, the end-to-end package, Linux, a quiet machine, a long `rebase -x` over the move, the lock (M3-19).

