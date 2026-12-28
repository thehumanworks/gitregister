# M4-9: signatures count from a commit that the user names

`register.<remote>.signedFrom` names a commit of the ledger of a remote. `verify` asks for no signature on it and on the commits
before it, and says how many it left out. REQ-LEDGER-006, with REQ-LEDGER-003.

## What there is now

- **The rule** is `Published::judge` in `crates/core/src/verify/signatures.rs`. It gets the listed histories, the named commit of each
  remote and a function that asks Git about one commit. It first looks whether every named commit is in the ledger of its remote. Only
  then does it judge, so a value that cannot be used leaves nothing half judged. It gives the `check::RemoteLedger` that `check::signed`
  takes, with the new value `Signature::LeftOut` for a commit that this remote leaves out. So M5-5 gets the rule with the ledgers.
- **The host** (`Store::signatures`) lists the histories, the texts of the commits included, and answers the questions.
- **The key** is read by `config::SignedFrom`, once, and only when signatures are looked at. `setting_of` (`register.forge`) and this one
  share the reading of what Git prints (`values_of`).
- **The note** `state/verified` has the member `signedFrom` beside `signed`.
- **The line, the JSON and the advice** are as in points 7 and 8 of the packet, with one change by the architect: a remote whose
  `signedFrom` counts is never offered the command.

## A hole in point 6 of the packet, and how it is closed

Point 6 lets a check use `signed` when the noted array of commits is the one of now. That is not enough. Two remotes with the same commits
can both name the same commit. The array has it once. When one of the two settings is removed, the array is the same, and with the rule as
written the next plain `verify` would take the old commits as accepted for that remote and pass: the memory would outlive the setting.

So one thing is added, and the format is as the packet has it: a commit that any remote leaves out is never taken from the memory
(`git rev-list <signed> ^<signedFrom>`, no process more). It is left out again, or it is judged. The test is
`the_note_does_not_outlive_the_setting_of_one_of_two_remotes`. Without the `^<signedFrom>` it is the one test that fails.

## Tests

Written first. The ten tests of the command that existed then failed on the old code, each at the assertion about the new behaviour. The two
properties of the core failed against a stub that left nothing out.

| Acceptance | Tests |
|---|---|
| 1 | `core verify::signed_from`: `a_commit_is_left_out_exactly_when_every_remote_says_so` (6,000 worlds; the test finds the ancestors by joining ways, the code by following parents; it compares the questions to Git, all counts, the named remotes and the outcome), `without_the_setting_nothing_is_left_out` (2,000), `unsigned_commits_are_a_beginning_when_no_signature_came_before_them` (6,000), `a_question_that_fails_ends_the_check` |
| 2 | `cli verify::signed::from::the_printed_command_leaves_out_what_came_before_the_first_signature`; e2e `verify_leaves_out_what_was_published_before_the_team_signed` |
| 3 | `the_note_does_not_outlive_the_setting`, `…_of_one_of_two_remotes`, `a_note_without_the_member_counts_when_nothing_is_left_out`; `core verify::state::the_file_can_name_the_commits_up_to_which_nothing_was_asked` and the limit of 64 KiB in `more_signed_commits_than_the_file_takes_are_left_out` |
| 4 | `a_value_that_names_no_commit_of_the_ledger_leaves_the_question_open` (12 values and a key without a value), `only_the_repository_says_from_where_on`, `a_configuration_that_cannot_be_read_leaves_the_question_open`; the unit test `from_where_on_a_ledger_is_signed_is_set_in_the_repository` |
| 5 | `a_commit_is_left_out_when_every_remote_that_has_it_says_so`; host `what_is_left_out_is_not_asked_about` |
| 6 | The tests of the command that change histories, and the one of the host, run with both Gits, each with SHA-1 and SHA-256. The e2e test runs with both formats |
| The architect's answer on point 8 | `core verify::signed_from::an_unsigned_commit_that_the_named_one_does_not_leave_out_is_no_beginning` (also a side branch), the property about beginnings; `cli …::no_command_is_offered_once_a_commit_is_named` |
| Points 5 and 1 of the design | `a_gap_below_the_named_commit_is_a_failure`, `the_key_is_read_only_when_signatures_are_looked_at`, `git_is_not_asked_about_what_is_left_out` |
| `check` | `core check::signed_asks_nothing_of_a_commit_that_is_left_out` |

Three tests of M4-3 have more lines now, because point 8 adds lines to the text: `an_unsigned_commit_fails_until_it_is_gone`,
`a_signature_program_that_is_missing_is_no_verdict`, `ten_commits_are_named_and_the_rest_is_counted`. The closed list of the store's
commands (`crates/host/tests/store/commands.rs`) has one more: `rev-list <id> ^<id>`.

## Broken on purpose

By hand, one at a time, each put back:

| Line | Tests that failed |
|---|---|
| Host: `args.extend(from…)` in `reached` taken out | `the_note_does_not_outlive_the_setting_of_one_of_two_remotes` |
| CLI: `earlier.signed_from == named` always true | `the_note_does_not_outlive_the_setting` and two more |
| CLI: after a failure the note gets the `signedFrom` of now | `the_note_does_not_outlive_the_setting` and one more |
| `config`: a value from any scope counts | `only_the_repository_says_from_where_on` |
| Core: the command is offered on top of signed commits | `the_printed_command_…` and two more |
| Core: a remote that has named a commit is offered the command (added with the architect's answer) | `an_unsigned_commit_that_the_named_one_does_not_leave_out_is_no_beginning` and the property about beginnings |

With `scripts/qa/mutants.sh --in-diff` on the changes in `crates/core/src`, with the test targets `verify` and `check`: 48 mutants, 37
caught, 11 that do not compile, none missed. That was before
the change that the architect asked for; the run was not repeated after it.

## Trial by hand

With the binary of `cargo build`, one of the start commit beside it, two clones, a bare remote, and an SSH key made there. HOME,
XDG_CONFIG_HOME and GIT_CONFIG_GLOBAL were in the scratch directory. One clone published three commits unsigned and two signed with
`sync`; the other one fetched and checked.

- **Without the setting**, old against new: `verify`, `verify --json`, `verify --full`, and `--require-signed` with `--json`, with
  `--full --json` and alone. Status, stderr and `state/verified` were the same bytes in all six, and stdout in five. In the sixth the only
  difference was the line with the command.
- Red with the command, the command run in `sh`, green with `3 left out by signedFrom`, green from the memory, red after `--unset`.
- The old binary calls the new note unreadable, does a full check and is red. It never takes the memory without its limit.
- The value in the user's configuration and in `GIT_CONFIG_COUNT`: without effect. A commit of the code: status 2 and the message.
- An unsigned commit published on top of signed ones: red, no command, and the sentence that asks who published it.

## Checks on the final code

- `scripts/gate fast`: `RESULT: PASS`, run under `setpriv` as the container asks for. The old race of `install::rewritten` did not show.
- `cargo test -p e2e --test verify_repair`: 18 passed, 0 failed.

Not checked: macOS, OpenPGP and X.509, `nix build`, the other e2e targets, `scripts/gate full`. The time of a plain `verify` over a long
ledger that is left out was not measured: the texts of the commits that are left out are read at every check (one `cat-file` for all),
because the memory does not hold them.

## An accident

The first version of the new e2e test ran `git config --global`. In the e2e sandbox `GIT_CONFIG_GLOBAL` is `/dev/null`, and Git, as root,
renamed its lock file over the container's `/dev/null`, which was then an empty regular file. It was found by looking right after the run
and put back at once (`mknod -m 666`, character device 1:3, moved into place). For that short time a program that wrote to `/dev/null`
wrote to a file; the file was empty when it was looked at. The test now gives the program a file of its own as the user's configuration.
Nothing in the harness stops the next test from doing the same.

## Checked by the lead

On this branch with `origin/main` at `e38e19c` merged in (M7-5, groups 2 and 3): `nix build` passed, and the trial below was made with that build. Then `origin/main` at `671e346` (M7-7) was merged in, without a conflict, and on that tree:

- `scripts/gate fast`: `RESULT: PASS`.
- The whole e2e suite: 488 passed, 0 failed.

- A trial by hand with the Nix-built binary, in a scratch directory with its own HOME and key: unsigned commit, then signed one; `verify --require-signed --full` fails and prints the command; after running it the check passes with `1 left out by signedFrom`; a short ID gives status 2 and names the key; the key in the user's configuration does not count; an unsigned commit on top of signed ones fails and gets no command.
- Read by the lead: the whole change against the packet. One fault found and fixed: the command was still offered after `signedFrom` was set.

## For the architect

### Sentences for the specification

**ARCHITECTURE §4.5**, the table of keys, a row after `register.sign`:

> | `register.<remote>.signedFrom` | none | The whole ID of a commit of that remote's ledger: `verify` asks for no signature on it and on those before it (§5.8; REQ-LEDGER-006). It counts only from the repository's own configuration (`local`, `worktree`), and the last such value holds. `sync` does not read it |

**ARCHITECTURE §4.5**, the list of `state/`, in place of the line `verified`:

> `verified                    the ledger commit up to which history has been verified, the ledger commits of remotes whose signatures were accepted, and the commits that signedFrom left out then (§5.8)`

**ARCHITECTURE §5.7**, the row `signed`, at the end of the cell "Holds when":

> A commit that `register.<remote>.signedFrom` leaves out in the ledger of a remote (§5.8) is not looked at for that remote and not counted in `checked`; for another remote that has it and does not leave it out it is judged. A value that names no commit of the ledger leaves the policy not checked.

**ARCHITECTURE §5.8**, the row `signatures`, at the end of the cell that says what is looked at:

> Left out are, for a remote with `register.<remote>.signedFrom`, the commit that it names and all its ancestors, with a signature or without one. A commit that several remotes have is left out only when each of them leaves it out; otherwise it is judged, and a failure names the remotes that do not.

The same row, at the end of the last cell:

> A history that cannot be listed whole is a failure also when the gap is below the named commit. It is *not checked*, with status 2 and with the key and the remote in the message, when a `signedFrom` that counts is not the whole ID of a commit in the ledger of its remote; no ledger is judged then. The value for a remote without a ledger here is not looked at. The text has a command that sets the key only for a remote whose `signedFrom` does not count for the check (it is not set, or only in a scope that does not count), and only when its unsigned commits are the beginning of its ledger: it names the newest of them. Otherwise it names one commit and says to ask who published it: when an unsigned commit came after a signed one, whether Git accepts that one or not, it says so; else, when `signedFrom` counts, it says that the commit is neither the one that `signedFrom` names nor one before it, which is true of a side branch too.

**ARCHITECTURE §5.8**, "What a check without `--full` covers", at the end:

> With `signedFrom` the memory `signed` says less: that the signatures up to there were accepted but for what was left out. So the commits that were named are noted beside it, and a check uses `signed` only when the same ones are named now. Also then a commit that any remote leaves out is never taken from the memory: two remotes can name the same commit, and when one of them no longer does, the note looks the same.

**FORMATS §6**, the row `verified`, after "An empty array is not written.":

> `signedFrom` (optional, only beside `signed`): the commits that `register.<remote>.signedFrom` named for the remotes with a ledger here when `signed` was written; an array sorted by name without doubles, absent when there was none. `signed` then says nothing of these commits and those before them, and it counts only for a check for which the same commits are named. The two are written, kept and dropped together. When `signedFrom` is damaged, no signature is accepted yet, and the limit of 64 KiB holds for both together.

**FORMATS §8**, `verify`, the member `signatures`: `leftOut?` after `acceptedEarlier` in the list of members, and after the sentence about
`acceptedEarlier`:

> `leftOut` is how many commits need no signature because of `register.<remote>.signedFrom`; they are in none of the other counts. It is there only when the key counts for a remote with a ledger here, also when it is 0.

### Questions, answered by the architect

1. **A ledger that is left out whole** stays `pass`, with `0 published commits checked now … 6 left out by signedFrom`.
2. **The advice after the key was set.** The command is offered only for a remote whose `signedFrom` does not count for this check. For one
   that has it, an unsigned commit that is not left out is named with the advice to ask who published it. Built (`Unsigned::NotLeftOut`).
3. **The quotes** around the key in the printed command stay.

### Proposed hardening

The e2e sandbox sets `GIT_CONFIG_GLOBAL` to `/dev/null` (`tests/e2e/src/sandbox.rs`). A test that runs `git config --global` as root
replaces the machine's `/dev/null` with a regular file (see "An accident"). I propose an empty file inside the sandbox in its place. Every
test then reads the same as now, and such a write stays in the sandbox. `GIT_CONFIG_SYSTEM` has the same value, so `git config --system`
should do the same (not tried). Not changed in this packet.
