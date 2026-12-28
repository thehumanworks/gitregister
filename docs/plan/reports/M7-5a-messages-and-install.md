PACKET: M7-5a-messages-and-install
STATUS: partial
REQS: REQ-NFR-006, REQ-INST-005

This is the report of step 1: point 1 of the packet, items 2 and 23 of the hardening list. The other points (items 7, 9, 19, 22, 38, 47 and 67) have not been started.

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

- Points 2 to 8 of the packet.
- `shown_url` reads `https://ada:12/w@host.test/x` as the host `ada` with the port 12 and a path, which is what the text says, and so it is shown whole. It is a login only if the password begins with digits and has a `/` that is not encoded. When the part before the `/` is not all digits, only `https://ada` is shown.

## Needs a decision

None for this step.

## Out-of-scope observations

- `shown_url` in `crates/core` shows `https:///ada:pw@host.test/x`, with one `/` too many, whole. The messages about typed arguments are safe, because `without_login` handles it, but the other callers (the URLs of a remote in `share` and `sync`) are not covered by that. I read this in the code and did not try it with a configured remote.
- Text that is no login can now be shown shorter: a file name such as `file:///a:b/c` in an error is shown as `file:///a`, because `b` is no port.
