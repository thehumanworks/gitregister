# M4-3-signing: the published commit is signed, and `verify` checks it

Milestone: M4    Agent: implementer    Depends on: M4-2c-sync

## Goal

When the user's Git signs commits, or `register.sign` says so, every ledger commit that `sync` publishes carries a signature made by the user's own Git setup, and `verify` says for each published commit whether Git accepts its signature. A commit that cannot be signed is not published.

## Requirements

- REQ-LEDGER-004: ledger commits that gitregister publishes to a remote are signed when `register.sign` is true or the user's Git configuration signs commits, using Git's own signing (GPG, SSH or X.509). Hooks never sign.
- REQ-LEDGER-003: `verify` reports four results separately, each as pass, fail or not checked with the reason; this packet makes the fourth, **signatures** (ARCHITECTURE §5.8), with `--require-signed`.
- REQ-STORE-004 (nothing is written to the code repository), REQ-PRIV-005 (no person in a ledger commit), REQ-NFR-006, REQ-NFR-008 must hold.

## Design

Fixed: ARCHITECTURE §5.5 "Signing", §5.8 (the `signatures` row), §7.1; FORMATS §3 "The commit", §6 `remote-error` (kind `unsigned`), §8 `sync` (`not signed`); DECISIONS D47. The architect tried the commands of D47 by hand on Git 2.34.8 and 2.56.1 with an SSH key (`.work/_architect/trials/sign.sh` in the main tree): the signed commit lands in the store, nothing in the code repository, and `verify-commit` accepts it with an allowed-signers file and refuses it without.

- **Is signing required** is a pure function of three values read from the code repository's configuration (`register.sign`, `commit.gpgsign`, each absent, true or false): `register.sign` decides when it is set. It lives in `core`.
- **Which key** is a pure function too (`user.signingkey`, `gpg.format`, `user.name`, `user.email`) with the three cases of §5.5; a format that gitregister does not know is treated like OpenPGP (Git decides whether it can sign).
- **Signing** is one new exact command of the code repository in `crates/host/src/code_commands.rs`: `commit-tree -S<key> -p <parent> <tree>` (or without a parent for the first publish), message `publish` on standard input, author and committer as every ledger commit, the store as object directory and no alternate. Nothing else of `commit-tree` is allowed. It runs with the user's configuration and environment for signing (`GPG_TTY`, `SSH_AUTH_SOCK` and what a signing program needs are kept; say exactly which variables you keep and why). `GIT_TERMINAL_PROMPT=0` in the background as for every command.
- **`sync` step 6** asks for a signed commit at the one place M4-2c left for it. Failure (status not 0, or a commit without a `gpgsig` header: check it) → nothing pushed to that remote, `published: "not signed"`, the `error` file with kind `unsigned` and Git's words (cut, escaped; a key's name or path is outside text like any other), status 2, next remote. The unsigned commit object is not left as a ref.
- **`verify`**: the `signatures` result as §5.8 says. The commits are found with one `rev-list` (every commit in the history of each remote's ledger that is not reachable from `verified`, the first publication, which has no parent, included: DECISIONS D54 point 1); each is checked by `verify-commit --raw` as one more exact command of the code repository, with the store as object directory. The result line counts accepted, unsigned and refused commits, and names up to ten of the failing ones by commit ID and remote. Nothing of the signature program's output is printed except through the escaping of §7.5, and never a principal or key owner. `--require-signed` turns the check on for one run. In `--json` the result has `checked`, `accepted`, `unsigned`, `refused`, `commits` (the failing ones).
- A hook, the drain and anything started by one never call the signing command: a test over the recording host for `hook`, `drain` and `sync --after-push` when it exists (M4-5 adds its own).
- Yours to choose: names, module layout, the wording of the lines.

D57 (after this packet was written): the automatic sync signs as `sync` does and stops after one failure (the `error` file); the hooks and the drain never sign. A purge or scrub whose commit cannot be signed ends that remote as `not signed` (M4-4a, M4-4b use what this packet builds).

## After the model of sharing (2026-12-27, DECISIONS D78)
1. Sign before the last look, never between that look and the push: a key agent can wait a minute for a touch, and what the user decides meanwhile has to count.
2. A run that starts again signs again, because the parent changed: up to five times. The second push of a refused ref uses the same commit.
3. Nothing selected: no commit, no signature. A signature that fails ends the remote before step 7, or a transcript could go without its entry (`Sharing.ATranscriptHasItsEntry`).
4. The commit with which `--restore` joins a replaced ledger with what was accepted last is signed as a `publish` commit is (D78 point 2; the join itself is built with `M4-7`).

## Files

May create or change: `crates/core/src/sync/sign.rs` (new) and its tests, `crates/host/src/code_commands.rs`, `crates/host/src/environment.rs` (the variables kept for signing; small and local), `crates/host/src/store_io/**` or `transport/**` only for the one function that makes the commit (say where and why), `crates/cli/src/sync/**` (step 6 only), `crates/cli/src/verify.rs`, `verify/**`, `crates/cli/tests/cli/{sync,verify}/**`, `tests/e2e/tests/verify_repair.rs` (the test `verify_can_require_signatures`, which was taken out with M2-6, comes back), `crates/host/src/fake.rs`.
Must not change: formats, `docs/**` other than your report, the commits of the drain and of `link`, session commits.

## Acceptance

Tests use an SSH key made by `ssh-keygen` (in the dev shell and in the package build) in a scratch directory with a scratch `HOME`; never a key of the machine's user, never the user's agent.

1. `register.sign` unset, `commit.gpgsign` true → the published commit has a signature that `git verify-commit` accepts with the test's allowed-signers file; author and committer are `gitregister <gitregister@localhost>`; the code repository has no new object.
2. The table of "is signing required" (nine cases) and of "which key" as unit tests; `register.sign=false` with `commit.gpgsign=true` publishes unsigned.
3. Signing fails (a key file that does not exist; a signing program that exits 1; one that prints a commit without a signature): nothing on the remote, `not signed`, kind `unsigned`, status 2; a second remote in the same run is still tried. The automatic-sync question "is there a remembered error" answers yes.
4. No `user.signingkey` with OpenPGP format: the command line names `user.name <user.email>` as the key (checked on the recorded command; no real GPG needed). With SSH format and no key: `-S` without a value.
5. `verify` with signing required: all published commits signed → `signatures` passes and says how many; one unsigned commit in a remote's ledger (published by a second clone without signing) → fails, names that commit and the remote, status 1; a signature of a key that the allowed-signers file does not hold → fails as refused. Without requirement: the line says *not checked*. `--require-signed` alone turns it on. A plain `verify` after a passing one checks only the new published commits (count the `verify-commit` calls).
6. A merge commit and a local `records` commit are never checked and never signed.
7. Both Gits (2.34.8 has SSH signing; the host tests run on it with `GITREGISTER_TEST_OLD_GIT`).
8. `scripts/gate fast` passes; mutation check on the changed lines; a hand trial with the built binary (two clones, a bare remote, an SSH key) whose output is in the report.

## Out of scope

A list of trusted keys kept by gitregister, signing of session commits or local ledger commits, refusing unsigned ledgers at `fetch` (D47 point 6), GPG and X.509 in tests (the command is the same; the documentation of M7 says what was tried).
