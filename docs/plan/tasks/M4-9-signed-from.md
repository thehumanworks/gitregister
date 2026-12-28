# M4-9-signed-from: signatures count from a commit that the user names
Milestone: M4    Agent: implementer    Depends on: M4-3-signing. Before: M5-5-check

## Goal
A team that switches signing on for a remote with unsigned ledger commits gets a green `verify --require-signed` again, by saying up to which commit no signature is asked for. A published commit cannot be signed afterwards, so today that check stays red for good.

## Requirements
- REQ-LEDGER-006 (new; the architect puts it into PRODUCT.md after REQ-LEDGER-005 when M4-3 lands):

  > - **REQ-LEDGER-006** (MUST) A user can say from where on the ledger of a remote has to be signed: `register.<remote>.signedFrom` names a commit of that ledger, and `verify` then asks for no signature on that commit and on those before it, and says how many it left out. Only the repository's own configuration can say so. A value that names no commit of that ledger leaves the signatures not checked, with status 2. Nothing in a ledger can set it, and it changes nothing about what is signed when gitregister publishes.

- REQ-LEDGER-003 (the four results of `verify`), REQ-LEDGER-004. Principle 8 of ARCHITECTURE §1: fail closed in checks.

## Design
1. **The key.** `register.<remote>.signedFrom` is the whole ID of a commit, 40 or 64 lowercase hexadecimal digits as the store has them. It is read only when signatures are looked at (`--require-signed`, or signing required). Only the scopes `local` and `worktree` count, as for `register.<remote>.forge` (`crates/cli/src/config.rs`, `setting_of`: use the same way of reading, do not write a second one). A value from the user's or the system's configuration, or from the command line, is as if it were not there: the check is then stricter, never laxer. The last one that counts wins.
2. **What it leaves out.** For the ledger of that remote: this commit and all its ancestors. Every other commit in the history needs a good signature, also one that a merge brought in beside the line. Git is not asked about a commit that is left out, not even when it has a signature.
3. **For each remote by itself.** A commit that two remotes have is left out only when every remote whose ledger has it leaves it out. Otherwise it is judged, and a failure names the remotes that did not leave it out.
4. **A value that cannot be used**: no whole ID, no object, another kind of object, or a commit that is not in the history of that remote's ledger (it was written anew, or the value is of another remote). Then the result `signatures` is *not checked*, the status is 2, and the message names the key and the remote and says what to do. No ledger is judged then: one rule, as for a setting that is no boolean. A remote without a ledger here (never fetched) has nothing to compare with, so its value is not looked at, and the result is as today.
5. **The history has to be whole all the same.** A history that cannot be listed whole stays a failure, also when the gap is below the named commit.
6. **The memory of the last check** (`signed` in `state/verified`, FORMATS §6) says "the signatures of these and all before them were accepted". With commits left out that is not true, and it must not outlive the setting: whoever removes or moves `signedFrom` must see the old commits judged at the next plain `verify`. So a check that left something out writes beside `signed` which commits it left out from (`signedFrom`, an array sorted by name without doubles), and a check uses `signed` only when that array is the one of now (absent stands for empty). Otherwise it judges anew. The limit of 64 KiB holds for both together. `check` (M5-5) never uses the memory.
7. **What `verify` says.** The line has `; 12 left out by signedFrom` at its end, and the JSON has `leftOut` (a number) in `signatures`; both only when a `signedFrom` counts, also when it is 0 then. Without the setting every byte is as today.
8. **The advice.** Today: "A published commit cannot be signed afterwards, so this check goes on naming it. The next one that 'sync' signs covers all records before it." When the unsigned commits of a remote are the beginning of its ledger, it goes on with the command, for each such remote: `git config --local register.<remote>.signedFrom <the newest unsigned commit>`, and says what it means: "if these are from before your team signed". The remote's name is quoted for a shell as in `command` of `crates/cli/src/verify/signatures.rs`, and what cannot be written on one line is left out.
   **It is not offered** when a commit before the newest unsigned one has a signature, whether Git accepts it or not. An unsigned commit on top of signed ones is what the check is there to find: somebody who can push has published without a key. An advice to leave it out would teach people to wave it through. The text then says that a commit without a signature came after signed ones, and to ask who published it.
9. **Where the rule is.** In the core, on the listed histories (`crates/core/src/verify/signatures.rs`), and the host leaves out the questions to Git (`crates/host/src/store_io/signatures.rs`), so that `check --policy signed` (M5-5) gets it with the ledgers and has no second copy of it.
10. `sync` does not read the key: what it publishes is signed as before. `status`, `doctor` and the forge comment say nothing of it.

## Model
none: it reads. The protocol `Signing` is about what is published, and that does not change.

## Files
May create or change: `crates/core/src/verify/**`, `crates/core/src/check.rs` (only what a ledger's history says), `crates/host/src/store_io/signatures.rs`, `crates/cli/src/verify.rs` and `crates/cli/src/verify/**`, `crates/cli/src/config.rs`, `crates/cli/src/table.rs` (the help of `verify` names the key), their tests, `tests/e2e/tests/verify_repair.rs`, `docs/plan/reports/M4-9-signed-from.md`.
Must not change: `crates/cli/src/sync/**`, `crates/host/src/store_io/sign.rs`, `verification/**`.

## Acceptance
1. Tests that failed first, by name. A property over generated histories (lines and merges, up to three remotes that share commits, any commit as `signedFrom` for each): a commit is left out exactly when rule 2 and rule 3 say so, computed in the test another way; and with no `signedFrom` the result is the one of today.
2. Three unsigned commits, then two signed: red without the setting and the advice names the third; with the command as printed, run in a shell, green, `3 left out`. One more unsigned commit on top: red again, and no command is offered.
3. The memory: green with the setting; the setting removed: the next plain `verify` is red. The setting moved to an older commit: the commits between are judged. A `verified` from M4-3 without the new member is still used when nothing is left out.
4. Each value that cannot be used (rule 4): status 2, the message, nothing judged, `state/verified` as it was. The same value in the user's configuration: without effect.
5. Two remotes with the same commits and the setting for one: the commits fail for the other one, by its name.
6. With SHA-256, and with both Gits.
7. A trial by hand with the built binary, two clones and a bare remote, with keys that the trial makes.
8. `scripts/gate fast` and the e2e target `verify_repair`.
9. The exact sentences for ARCHITECTURE §4.5 (the table of keys), §5.8 (the row `signatures` and "What a check without `--full` covers"), FORMATS §6 (`verified`) and §8 (`verify`), and one for §5.7 (`check`, policy `signed`).

## Out of scope
An end of the time of signing; more than one such commit for a remote; a date or a list of keys in the place of a commit; a command that sets the key; `check` itself (M5-5).

## After M4-7: a ledger with a joined history (2026-12-28, the architect's decision)
`--restore` can now join a new start that nobody signed with the signed ledger of before (two parents). `verify` then offers `signedFrom` for the unsigned commit, which would wave through a history that was started anew without a key.
**Rule.** The command is offered for a remote only when every signed commit of its history follows the commit that the command would name (has it as an ancestor), so that nothing signed stands beside or before what is left out. This is rule 8 made exact for a history that is not a line. Otherwise the text says what it says today when the command is not offered: who published it is the question (word it so that it is true for a commit beside the signed ones too, not only "after").
Tests first: the joined case with real Git and keys of the test's own directory (the shape that `crates/cli/tests/cli/sync/signing/joined.rs` makes); a property over generated histories with merges in the core, computed another way in the test. Nothing else changes: what `verify` passes and fails is as before, and so is `signedFrom` itself.
