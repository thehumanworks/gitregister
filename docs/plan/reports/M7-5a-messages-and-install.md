PACKET: M7-5a-messages-and-install
STATUS: done
REQS: REQ-NFR-006, REQ-INST-001, REQ-INST-004, REQ-INST-005, REQ-CAPTURE-008, REQ-PRIV-004, REQ-QUERY-002, REQ-STORE-001

This file has two sections: step 2 (points 2 to 8 of the packet) and below it the report of step 1 (point 1), which is committed as `94e0a7a`.

# Step 2: points 2 to 8

## What changed

- **Item 67** (`crates/cli/src/install/git_hooks/setting.rs`). After `init` has set the two keys of a hook it reads the section back, with locks and without, and sets the command again when the event is there without it. It does this for each hook and not once at the end, as the model `Store` has it. That costs one more `git config` for each hook that it changes.
- **Item 47**: no code. The window cannot be closed cheaply. The sentence for ARCHITECTURE §5.9 is under "Needs a decision".
- **Item 19** (`crates/cli/src/log.rs`, `log/page.rs`). `log` and `log HEAD` on a branch without a commit print "There is no commit on this branch yet, so there is nothing to list." and end with status 0. With `--json` the list is empty and the document has the same members as always. Any other range stays an error with status 2, and "There is no commit on this branch yet." follows its sentence.
- **Item 7**: no code. `pause` and `resume` already behave as asked, since packet M3-11. A test was missing and is there now.
- **Item 9** (`crates/cli/src/uninstall.rs`). When `uninstall` took hooks out of the repository's own directory and `core.hooksPath` names another one, one line says where Git looks today. It ends with "gitregister has none there", "those of gitregister there were removed too", or "not all of gitregister were removed there, as said above".
- **Item 38** (`crates/cli/src/share.rs`, `place.rs`, `init.rs`). `share <remote> ledger` over the pieces of a deleted register gives the sentence of `init`. The function that finds the pieces moved from `init.rs` to `place.rs` for that, unchanged.
- **Item 22** (new file `crates/cli/src/log/column.rs`, used by `log/page.rs` and `blame/page.rs`). The column of the sessions and the two lines that explain its signs are in one place.

## What I was asked to look at

- **Item 9, lines in both places.** `uninstall` takes the lines out of the repository's own directory. It leaves those in the directory of `core.hooksPath` and says so for each, and `--shared-hooks` removes them too. That was so before; only the line about where Git looks is new.
- **Item 38, `doctor`.** Over the pieces `doctor` says that the store "is not a Git repository" and names as the fix: move the directory to another place, then run `gitregister init`. That is a third advice beside the one of `init` and `share`. It works and loses nothing, but the pieces stay. I did not change it.

## Evidence

- gate: `scripts/gate fast`: `RESULT: PASS`.
- end-to-end tests, these targets in full after the gate: log 12, blame 16, why 25, commands 27, queries 32, hooks 26, commit_during_uninstall 2, repositories 13, apart 2, footprint 9 passed, and none failed. The other end-to-end targets were not run.
- tests that failed with the code from before and pass now:
  - item 67: `install::serial::no_step_of_init_leaves_an_event_alone_beside_an_uninstall`, for the model's `Store.AnEventKeyIsNotLeftAlone`. An `uninstall` comes before each call that `init` makes, without locks. With locks the sections are removed by Git, as by somebody who knows of no lock.
  - item 19: the end-to-end test `the_log_of_a_branch_without_a_commit`, with both Gits and both object formats
  - item 9: `install::shared::uninstall_says_where_git_looks_for_hooks_now`
  - item 38: `init::what_is_left_of_a_deleted_register_is_in_the_way_of_share_too`, also with pieces that come while `share` is at work
- item 7: `pause::a_register_that_goes_meanwhile_is_not_made_again` removes the register before each call of both commands. It is not a test that failed first: its first form passed with the code from before. I then made it reach the later calls and did not run that form with the old code, but the code that it tests did not change in this packet.
- item 22: the tests of `log` and `blame` pass and none was changed.
- mutation check, each line broken alone and then put back:
  - `setting.rs`, the command not set again: the test of item 67 fails.
  - `log.rs`, every range taken for the default one, or a damaged branch taken for one without a commit: the test of item 19 fails.
  - `uninstall.rs`, the line also said when nothing went, or the wrong ending chosen: the test of item 9 fails.
  - `share.rs`, pieces that come after the look not named: the test of item 38 fails.
  - `place.rs`, the answer kept when the register is gone: the test of item 7 fails.
  - `log/column.rs`, the sign for named sessions not taken in: `the_log_of_a_history` and four tests of `blame` fail.
- trial by hand with the built binary for items 2, 9, 19 and 38: the sentences are as described above.

## Not done / known gaps

- **Item 19, the other commands.** `show`, `link`, `resolve` and `sessions` with a name still say only that `HEAD` names no commit. Their sentences are `no_commit` and `cannot_list` in `code.rs`, which this packet must not change. `is_unborn` in `log.rs` is the question that they would need to ask.
- **Item 9, the other direction.** When `init --shared-hooks` wrote into the directory of `core.hooksPath` and the setting was then changed or removed, `uninstall` does not find those lines, because nothing records where they are.
- **Item 67, a section with keys of a person** (for example `enabled`). There `uninstall` removes the keys one at a time and not the whole section. Without locks it can look before `init` sets the event and remove the command after `init` has read the section back, and then the event is alone. The model has only the removal of the whole section. I found this by reading and did not try it.

## Needs a decision

1. **Item 47: the sentence for ARCHITECTURE §5.9.** I recommend: "Known limit: a line that somebody adds to a hook file between the last look of `init` or `uninstall` at the file and its deletion, which is the next call, is lost with the file."
   Renaming the file first would not be cheap. A kill after the rename leaves the person's lines under a second name, so `init`, `uninstall`, `repair` and `doctor` would all have to look for that name and say it, and the last two are outside this packet. Somebody who has the file open can still write to it after the look.
2. **Item 67: the section with keys of a person** (above). I recommend naming it in §5.9 as a limit too, because it needs a file system without locks, both commands at once and a key that a person added.

## Out-of-scope observations

- `doctor` could give the advice of `init` and `share` for the pieces of a deleted register.
- §5.9 still says that `uninstall` between the two writes of an `init` would leave an event without a command; with item 67 that holds only for an `init` that is killed there, and for the case in point 2.

# Step 1: point 1

This is the report of step 1: point 1 of the packet, items 2 and 23 of the hardening list. The other points are in the section above.

## What changed

- `crates/cli/src/words.rs`: a new function `without_login` finds every URL in an argument, wherever it begins, and shows it as `shown_url` does. `repeated` calls it before it cuts, so every message that goes through `repeated` is covered.
- `crates/cli/src/parse.rs`: an `=` that stands behind a `://` no longer ends the name of an option. Before, `--https://ada:12=pw@host.test/` was split at the `=`, and the message then held only the start of the password, which does not look like one.
- `crates/cli/src/source.rs`, `advice.rs`, `lib.rs`, `import/read.rs`, `blame/git.rs`: the messages that repeated something typed without `repeated` (listed below).
- `crates/cli/tests/cli/typed.rs` (new, named in `main.rs`), `crates/cli/src/words.rs` (tests) and `tests/e2e/tests/commands.rs`: the tests.

## Messages that did not go through `repeated`

These printed a login and are changed:

1. `import <file>` and `redact --check <file>`, in `source.rs`: the file is not there, is not a regular file, is too large, changed while it was read, has a time that cannot be recorded, or cannot be read.
2. `-C <dir>`, in `advice.rs`: the directory cannot be entered. The same place words every other failure of the machine that names a path.
3. `redact <file>` without `--check`, in `lib.rs`: the message repeats the file in the command that it recommends.
4. `import --provider <name>`, in `import/read.rs`: the name is not the one in the file.
5. `blame` and `why`, in `blame/git.rs`: the message passes on Git's own words, and Git names the file as `https:/ada:pw@host.test/x`, with one `/` less, so it is no URL any more. When the file that was typed holds a login, Git's words are left out and the message says how to ask Git. The packet did not name this one.

These repeat something typed and need no change, because what they repeat has been checked before and cannot hold a `/`, or cannot hold a `:`:

- A session key or the first digits of a session ID (`named.rs`, `private.rs`, `transcript.rs`, `transcript/missing.rs`, `show/page.rs`, `why/page.rs`). Neither part of a key can have a `/`.
- The name of a remote that was accepted (`share.rs`, `sync/`, `fetch.rs`). It cannot have a `/`.
- The range in the command that `resolve` recommends (`resolve/page.rs`). It is repeated only when it has none but plain characters, and `:` is not one of them.
- The names of options and commands of the table (`parse.rs`), which are fixed words.

## What is shown of a login without `://`

`ada:pw@host:path` is shown as it was typed, as the packet fixes it. The same form is a valid revision with a path (`main:notes@x`), a file name or a mistyped session key, so nothing tells a login from these. Git itself does not take a password in this form: it reads `ada` as the host. The exceptions are the remote of `fetch` and of `forge --remote` and the level of `share`, which called `shown_url` before and still do. `https:/ada:pw@host.test/x`, with one `/`, is also shown as it was typed.

## Evidence

- gate: `RESULT: PASS`, run once on the final code
- end-to-end tests: `cargo test -p e2e` for the targets `commands` (27), `blame` (16), `why` (25) and `queries` (32) passes. The other targets were not run.
- tests added, each of which failed before the change:
  - `words::tests::a_repeated_argument_has_no_login_of_a_url` and `a_login_is_not_cut_apart`
  - `typed::no_error_repeats_the_login_of_a_url` (every command of the table, with a URL in each place and as the value of each option, with and without `--json`), `an_error_repeats_the_rest_of_a_url`, `gits_words_about_a_url_are_not_passed_on`, `import_does_not_repeat_the_login_of_a_url`
  - the lines about `-C` in the end-to-end test `a_directory_can_be_given`
- `words::tests::what_has_no_url_is_repeated_as_it_is` passed before and passes now. It holds what must not change.
- mutation check, each line broken alone and then put back:
  - `repeated` without `without_login`: all four `typed` tests and two `words` tests fail.
  - without the removal of a `/` too many, with a URL in a query shown, with the `..` of a range not looked for, or with `ends_with("ssh")` made `== "ssh"`: `a_repeated_argument_has_no_login_of_a_url` fails.
  - `parse.rs` without `!is_of_url(*at)`: `an_error_repeats_the_rest_of_a_url` fails.
  - `blame/git.rs` with Git's words always passed on: `gits_words_about_a_url_are_not_passed_on` and `no_error_repeats_the_login_of_a_url` fail.
  - `advice.rs` without the change of the path: only the end-to-end test `a_directory_can_be_given` fails, because the tests of the crate do not go through `-C`.
- trial by hand with the built binary: a script made 5,268 calls with three forms of a login in the arguments of the commands. `serve` got only calls that it refuses, and `hook` and `drain` were left to the test `no_error_repeats_the_login_of_a_url`. The binary from before printed a part of the login in 651 of the calls, the new one in none.

## Not done / known gaps

- `shown_url` reads `https://ada:12/w@host.test/x` as the host `ada` with the port 12 and a path, which is what the text says, and so it is shown whole. It is a login only if the password begins with digits and has a `/` that is not encoded. When the part before the `/` is not all digits, only `https://ada` is shown.

## Needs a decision

None for this step.

## Out-of-scope observations

- `shown_url` in `crates/core` shows `https:///ada:pw@host.test/x`, with one `/` too many, whole. The messages about typed arguments are safe, because `without_login` handles it, but the other callers (the URLs of a remote in `share` and `sync`) are not covered by that. I read this in the code and did not try it with a configured remote.
- Text that is no login can now be shown shorter: a file name such as `file:///a:b/c` in an error is shown as `file:///a`, because `b` is no port.
