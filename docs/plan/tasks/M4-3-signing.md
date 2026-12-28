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

## After the lead's reading and trial (2026-12-28)

Tried by hand with Git 2.56.1 and 2.34.8 and an SSH key; where this section and "Design" differ, this section counts.

1. **Git 2.34.8 can write an unsigned commit and end with 0** when `gpg.ssh.program` ends with 0 and writes no signature (2.56.1 ends with 1). So the status alone says nothing: the commit that comes back is read, and it is taken only when it has a `gpgsig` header, the tree, the parent, the author, the committer and the message that were asked for, and no other header.
2. **`i18n.commitEncoding` of the user puts a header `encoding` into the commit.** The command begins with `-c i18n.commitEncoding=UTF-8`, which ends that with both Gits. It is part of the exact form.
3. **A failure is the key's only when it is.** `commit-tree` also fails when the tree or the parent is gone from the store (status 128, "is not a valid object"): another command of this clone can have removed them, because nothing leads to them. Then nothing is remembered as `unsigned`: when what the commit is made of is not there any more, the run starts again, as after a remote that moved. An unknown `gpg.format` is a failure of Git's configuration with status 128: that is `not signed`, with Git's words.
4. **The traces of Git** go to standard error, which is shown and stored: the command loses them as a transport command does.
5. **A value of `register.sign` or `commit.gpgsign` that is no boolean** counts as "required cannot be told": nothing is published and the key is named. It is never read as "no".
6. **`verify` needs a memory of its own for signatures.** `verified` moves whatever the signatures say (§5.8), so with "since `verified`" a plain `verify` before `--require-signed`, or a second run after a failure, would pass over unsigned commits and say *pass*. The file `state/verified` gets an optional member `signed`: the ledger commits of remotes, an array sorted by name without doubles, whose whole history a check of signatures accepted. A check without `--full` looks at the history of each remote's ledger copy without what these commits reach (one that the store no longer has counts as absent). It is written by a check of signatures without a failure, with the ledger commits that it began from; a full check of signatures that fails drops it; a plain one that fails leaves it, so the failure is said again until it is cured; a check that did not look at signatures keeps it as it is. It goes with the file when a full check removes the file. An empty one is not written. The line says "since the last check" only for what this member covers. (Proposed to the architect for FORMATS §6 and ARCHITECTURE §5.8.)
7. **Signing does not wait with the lock in its hand.** A key agent can wait for a person for as long as it likes, also in the background. How the signed commit then comes into the store is what the model below decides; part 2 of the work waits for it.
8. **When `verify` refuses a signature,** the usual cause with SSH is that no allowed-signers file is configured. The answer says how to see Git's own reason (a command that a person can run and that works), and prints neither Git's words nor a key's owner.

**Parts.** Part 1: the two pure decisions in `core`, the commands in `host` (the exact forms, the environment, the reading of the commit that came back), all of `verify`, with their tests. Part 2: step 6 of `sync`, after the model. The purge (M4-4a) changes `publish_ledger` too and lands first or after: keep what changes there to a few lines around one call, and read `git show origin/wip/pause-1228-m4-4a-purge:crates/cli/src/sync/publish.rs` and `pushed.rs` (`make`, `made`, `or_moved`), whose way of telling "what this try stands on is gone" is the one to use after the join.

## After the model of signing (2026-12-28, accepted by the architect as D99)

`docs/plan/reports/MODEL-signing.md` and `verification/models/sharing/Signing.tla` say why. Where this section and an older one differ, this one counts. **This is part 2.** The words of D47 "with the store as the object directory" are over: Git signs in a directory of the run's own.

1. The key is asked without `lock` and before the last look. The order is: tree, signature, last look, push, take.
2. In the hold of `lock` in which it makes the tree, the run makes a directory of its own under the register's directory, with a name that no other run has. It keeps a lock of the operating system on a file in it until it ends, and puts the tree and the parent there (`git pack-objects` with the two IDs; nothing else is needed).
3. (For the automatic sync, which `M4-5b` builds: not in this packet.)
4. `git commit-tree -S` runs without `lock`, with that directory as its only object directory and no alternate.
5. The commit that comes back is read. It is taken only when it has a signature and is otherwise what was asked for (part 1 has this decision: `ToSign::judge`).
6. Anything else is `not signed`: `unsigned` is remembered and the run ends for this remote, also when the ledger moved meanwhile (so `or_moved` is not used here). The one exception is a directory that is gone or takes no file any more: then nothing is remembered and the run starts again.
7. In a hold of `lock` of its own, the run writes the commit into the store (`git hash-object -t commit -w --stdin`, with the same `core.fsync` as the other writers; it has the same ID), and its directory goes. When the lock is not free in its 10 seconds the signature is lost: the person is told that a new `sync` asks again. Nothing is remembered as `unsigned` for it.
8. The last look comes after that. Besides what it compares now, it asks whether commits are to be signed.
9. A run that starts again (at most five tries, as now) and comes to the same tree on the same parent uses the signed commit that it has. Otherwise it asks the key again. So the time of the signed commit is that of its signing, and is no part of the comparison.
10. A writer that takes leftovers away takes each such directory whose lock it gets (on a file system without locks: each that is older than an hour).

An eleventh rule (an automatic sync steps back while another run of the clone waits for the key of that remote) goes to `M4-5b`, where the `pushed` marker is built.

**What of part 1 changes.** `Store::sign`, its exact commands, `Environment::for_signing` and `with_store_objects` were made for signing into the store. Rework them; leave nothing behind that nobody uses. `why_not` asks about the directory of the run and no more about the store. `ARCHITECTURE §7.1` has a closed list of commands: each new command has one exact form there.

**How little.** `publish_ledger` gets a few lines around one call, because the purge (M4-4a) changes the same function and comes to `main` before or after this. The visit of a purge signs too, with the same call, when the two are joined: make it callable with a commit that is made and a parent, not with a selection.

**Property tests.** `verification/models/README.md` names the tests in its rows for `Signing`, in `crates/cli/tests/cli/sync/signing.rs`. `every_order_beside_a_waiting_key_keeps_the_promises` is the one that carries the model: a signing program of the test runs the other commands itself before it signs, so each order can be repeated. The two rows about the automatic sync stay for `M4-5b`.

**What the person reads.** A sync by hand that waits for a key says nothing about it today, and Git's own question goes to the terminal or to the agent. Look at it with the built binary: when a person would sit before a silent program, say in the report what you would show; do not add output that no requirement has.

## Model

`verification/models/sharing/Signing.tla` (new, before part 2): one `sync` that signs, a person's or an automatic one, beside the other commands of the clone. What the order of steps in `Sharing` already holds (D78 and the section above) is not modelled again.

## Files

May create or change: `crates/core/src/sync/sign.rs` (new) and its tests, `crates/host/src/code_commands.rs`, `crates/host/src/environment.rs` (the variables kept for signing; small and local), `crates/host/src/store_io/**` or `transport/**` only for the one function that makes the commit (say where and why), `crates/cli/src/sync/**` (step 6 only), `crates/cli/src/verify.rs`, `verify/**`, `crates/cli/tests/cli/{sync,verify}/**`, `tests/e2e/tests/verify_repair.rs` (the test `verify_can_require_signatures`, which was taken out with M2-6, comes back), `crates/host/src/fake.rs`, `crates/core/src/verify/**` and its tests, `crates/cli/src/table.rs` (the option `--require-signed`), `crates/cli/src/status/**` only if a remembered `unsigned` is not shown there yet.
Part 2 may change besides: `crates/host/src/store_io/leftovers.rs` and what counts leftovers for `doctor` and `repair`, `crates/host/src/discover.rs` (the path), the tests of these.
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

## Added on 2026-12-28 (the architect's answers after the first pass)

1. **A line while a key waits.** When the user's Git has not ended two seconds after it was asked for a signature, `sync` writes one line to standard error: `gitregister: <remote>: waiting for your key to sign the ledger commit`. Once for each signature that is asked for; with `--json` too, because it is standard error; only for a command that a person typed (a purge that signs counts as one, an automatic sync does not). The line comes while Git still waits, not afterwards. The report has the sentences for ARCHITECTURE §5.5 and §7.5.
2. **A `register.sign` or `commit.gpgsign` that is no boolean** stays `not signed`, status 2, not remembered. `doctor` names it: the key, and the file that has it when Git says so (`git config --show-origin`), because an automatic sync would otherwise fail unseen each time. One line, one test. Never the value of another key, and no other configuration.
3. **`sync --restore`** goes on pushing the commit that was accepted last. When signing is required and that commit has no signature, the output says so (text and `--json`).
4. **`would_send`** (`crates/cli/src/sync/gate.rs`, came with M5-10a from `main`) says whether `sync` would send anything as far as that shows without asking a remote. A setting that is no boolean lets `sync` send nothing, so it has to say no there too.
