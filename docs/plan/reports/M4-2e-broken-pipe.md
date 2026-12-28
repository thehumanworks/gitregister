PACKET: M4-2e-broken-pipe
STATUS: done
REQS: REQ-SYNC-009, REQ-NFR-009, REQ-INST-005

The working copy is `/home/user/gitregister/.work/m42e`.

## What changed

- `crates/host/src/process.rs`: in `converse`, an end by SIGPIPE is an `Ended` with the status 141 and with what was written to standard error. Every other signal is `HostError::Killed` as before.
- `crates/host/tests/host/process.rs`: the test `a_program_that_lost_its_reader_has_failed_and_was_not_killed`.

One thing follows from this: after a SIGPIPE the host now waits until standard error is closed, as it does after every ordinary end. A helper that Git leaves behind can write its words after Git has ended, and they are the answer to "why". A helper that never closes it would keep gitregister waiting, as it already does when Git ends with 128.

## Who tells statuses apart

I read every use of a status that comes from `converse` in `process.rs`.

| Where | What 141 becomes |
|---|---|
| `transport`: `look_with`, `fetch` (both runs), `ask`, `prepare`, `is_partial_clone` | Failed. A look is `Unreachable` with Git's words. `NoAnswer::of` reads the words only |
| `transport`: `push` | The status is not read; the report lines and the look after it decide |
| `git config` (0, 1, other): `config.rs`, `sync/settings.rs`, `forge.rs`, `setting.rs`, `hook/message.rs`, `transport` | `GitFailed`, never "no such key" |
| `store_io` (`ask`, refs, `gc`, `fast-import`, `update-ref`), `store.rs` (`init`), `named.rs`, `code.rs` (`answer`, `range`), `blame`, `sync/published.rs`, `drain.rs` (`gc --auto`) | Failed, or "nothing was done" for a transaction |
| `discover.rs`, `read_answer` (0, 128, other) | `GitFailed`, or the cause that Git's words name |
| `discover.rs`, `read_answer_for_hook` (0, 128, other) | With too few lines `GitFailed`. With all lines it is not a failure: the place is read as one whose worktree cannot be recorded, as for any status but 0 and 128 |
| `install/git_hooks.rs`, `probe` (128 is "yes") | Not a failure: "this Git runs no hooks from the configuration", as for any status but 0 and 128 |
| Callers for which any failure is an answer: `check.rs` (`has_all`), `check_history`, `earlier`, `resolve/{compare,ask}.rs`, `blame/git.rs` (`head`, `missing`), `code/told.rs`, `why/tree.rs`, `drain/{history,reflog,standing}.rs`, `doctor/facts.rs`, `install.rs` (`is_on_path`) | The same as for 128 |

So 141 is on the side of "failed" wherever there is one. In the last three rows a SIGPIPE stopped the command with `Killed` before, and now has the meaning of any other failure there. I know of no way to get it there: those commands write to this process, which reads to the end, and talk to no other program. No test shows that.

## `reader.rs` and `forge.rs`

Both are unchanged, and no test shows a SIGPIPE there. This is from reading the code.

- `reader.rs`: `cat-file` talks to nobody but this process. Its errors go to `/dev/null`, the store has no remote to fetch from (the configuration of the user and the system is off), and this process drops the pipe only after a failure that it already reports. A status would also be worse than `Killed` there: `each` in `store_io/objects.rs` takes a failed status after a partial answer for a damaged object.
- `forge.rs`: this process closes the output early only past the bound, and then the answer is `OutputTooLarge` before the status is looked at. `glab`, `gh` and `curl` do their own network work. A SIGPIPE from a program that one of them starts is not ruled out; its errors are not kept there, so only the message would differ.

## Evidence

- Red first: `Killed { program: "/bin/sh", signal: 13 }` from the new test before the change.
- Acceptance 1: the new test. SIGPIPE gives 141 with the line, also with output before it, with input that nobody reads, with words that come 0.2 seconds later from a program left behind, and with no words. SIGTERM, SIGINT and SIGKILL give `Killed`.
- Acceptance 2: `a_remote_that_gives_no_answer_says_why`, the built test binary from `crates/host` in the dev shell. Before the change 5 of 60 runs failed, each with `Killed { program: "git", signal: 13 }`; after it 200 of 200 passed. The expectations of the test are unchanged.
- Acceptance 3: `scripts/gate fast`: `RESULT: PASS`, all eleven checks ok.
- Mutation checks, each caught by the new test: every signal below 16 becomes a status (SIGTERM gave 143); 128 in the place of 141; the words dropped for 141.
- Trial with the built binary in a `mktemp -d` repository: a stand-in Git that ends itself with SIGPIPE at `ls-remote` gives `unreachable`, `Git: fatal: the helper went away` and `The remote gave no answer. Try ...`; with SIGTERM `"git" was ended by signal 15. Run the command again.` With a real Git and a helper that ends at once, 40 runs of `sync` gave the same output. I did not record how many of those had a SIGPIPE.

## Not done / known gaps

Tried on Linux only. macOS has the same number for SIGPIPE, but nothing was run there.

## Needs a decision

none

## Out-of-scope observations

- The comments on `HostError::Killed` ("A signal ended the program", `error.rs`) and on `Output` ("a program that ended by itself", `host.rs`) are now a little too general. Both files are outside the packet.
