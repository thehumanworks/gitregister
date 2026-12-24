PACKET: M4-2d-transport-review
STATUS: done
REQS: REQ-SYNC-009, REQ-STORE-004, REQ-LEDGER-005, REQ-STORE-007 (the packet says REQ-NFR-006, see "Needs a decision" 6). Also named by tests: REQ-SYNC-005, REQ-SYNC-006, REQ-SYNC-007, REQ-NFR-008, REQ-NFR-009, REQ-PRIV-001, REQ-CAPTURE-008.

All six taken findings are confirmed and fixed (five on Git 2.56.1 and 2.34.8, the lock of point 5 on 2.34.8, the only one that fetches during a push), and the rejected one has its test. Both Gits use the first lease that fits, so point 1 is built as D51 has it and needs no fallback. One more way to publish a commit of the user turned up while I checked finding 2; it is fixed too (below, "Found on the way").

The working copy is `/Users/tomas/experiments/gitregister/.work/m42d`.

## The seven findings

| Finding | Confirmed | What I ran |
|---|---|---|
| 1. A push goes to a name that only ends like the ref | yes, both Gits | A script with real remotes: ledger and session, each of the five other names, update and deletion, with the lease of the ref alone, with the five others before it, and with them after it. Alone or after: the other name was written or deleted every time (for `refs/heads/` the code repository changed too). Before: kept every time, `[rejected] (stale info)`, code repository unchanged |
| 2. A commit that only the code repository has is pushed | yes, both Gits | The push of the code repository's `HEAD` as a session was `Taken` |
| 3. `Whole` for a file, a tree, a tag | yes, both Gits | `rev-list --objects --quiet` ends with 0 for all of them; `fetch` said `Whole` for the tag first |
| 4. The lock does not reach `index-pack` (rejected in D51) | the fact yes, a loss no | See "Point 7" |
| 5. A push without the lock that fetches | yes, Git 2.34.8 in a partial clone only | A second taker got the lock while Git 2.34.8 was fetching. Git 2.56.1 never started that fetch |
| 6. The transcript limit for the marker and the manifests | yes | A valid session with 10 bytes of transcript under a limit of 16: direct fetch `Whole`, copy `TooLarge { limit: 16 }` |
| 7. Fixture lines that no Git prints, and a deletion that counts as an update | yes | A stand-in `git` printed `-<tab>:refs/register/ledger<tab>[deleted]` for an update: `Taken` |

The review was right in every claim that I checked. Its line numbers are of the older commit.

## What changed

1. **Leases** (`crates/core/src/sync/transport/command.rs`). Each change has six leases, five that expect nothing at the other names and then its own. `Command::parse` knows only this form and this order, so the host refuses a push without them.
2. **The result** (`report.rs`). `read_push` gets the changes that were asked for. A line counts as taken only when its whole destination name, its source and its flag fit the change: `*` for a ref that must be new, a space or `+` for one that is moved, `=` for both, `-` for a deletion. Every other line about an asked ref is `NotTaken`, and one about any other ref is passed over. `Pushed::at` therefore never says more than `Pushed::ends`.
3. **What is pushed** (`crates/host/src/transport/check.rs`, new; the checks of a push moved there from `mod.rs`). Before Git starts, in the store alone: every new value has the asked ID, is a commit, and has all it leads to but for what the expected value leads to. New errors: `TransportError::NotWhole { name, commit, missing }` and `NotCommit { name, id }`. All sessions of a push are gone through in one process; each is looked at by itself only when something is missing. A normal push starts two more processes than before (one asks for the clone, one goes through the commits), and a third, which reads the kinds, when no ref had an old value to look for.
4. **Kinds after a fetch.** The type is read first, and anything but a commit is the error `NotCommit`.
5. **The lock** (`mod.rs`, `real.rs`, a comment in `host.rs`). See "The interface" below. While the host has the lock, `git push` also gets it as its standard input, like `git fetch`, so it lasts until Git has ended when gitregister is killed.
6. **Limits** (`fetch.rs`). In a session, a file with the name `transcript` has the limit of the user, every other file that of a record (`MAX_CANONICAL_BYTES`, as in `store_io/session.rs`). Git is asked which files are transcripts only when one is larger than the smaller of the two limits. A file whose bytes are both a transcript and something else has the limit of a transcript; the reader of the store then judges each path.
7. No change in the product.

`crates/cli/src/code.rs` uses `register_host::transport::is_partial_clone`; the one pattern (`PARTIAL`) is in `transport/check.rs`. `StoreError::Host` becomes `TransportError::Host` now, so that a missing store has one name wherever it is noticed.

## The interface

```rust
fn push(&mut self, &RemoteName, changes: Vec<Change>, lock: Option<Locked>) -> Result<Pushed, TransportError>
register_host::transport::{PARTIAL, is_partial_clone}
```

`lock` is what `try_lock` answered to the caller, or `None` when the caller has not asked for it.
- `Some(Held)` or `Some(Unsupported)`: the push asks for nothing and gives nothing up; the caller still has the lock afterwards.
- `None`: in a partial clone the push takes the lock before it looks at the store and gives it up when Git has ended, whatever the result. In any other clone it asks for no lock.
- `Some(Busy)`, or somebody has the lock when the push needs it: `StoreError::Busy`, and nothing is pushed.

A push cannot wait for itself because it never waits: `try_lock` answers at once, also to the host that has the lock. A caller who has it and says `None` gets `Busy`. The waiting that D51 speaks of is the caller's: `crates/cli/src/place.rs` has it (`take_lock`), and `is_partial_clone` tells when it is needed.

## Found on the way

**A branch that has the ID of a commit for its name.** With `refs/heads/<id of the ledger commit>` in the code repository, `git push <remote> <id>:refs/register/ledger` pushes what that branch has, not the commit with the ID. Both Gits do it, with status 0, and the user's commit is then published as the ledger. A tag with such a name does the same. The refspec now says `<id>^0`, which no ref can be called. This is a part of point 3 ("what is pushed is of the store").

## What each test showed before the fix (acceptance 1)

"Before" is the code of `dev` with only the new signatures and error names added, so that the tests compile. I ran them on that code, in the working copy, and not on a checkout of `dce0e4b`. The host tests run with both Gits; the core tests start no Git.

| Point | Test | Before |
|---|---|---|
| 1 | `names::nothing_is_written_to_a_name_that_ends_like_the_ref` | `refs/refs/register/ledger was written` |
| 1 | `names::a_name_that_ends_like_one_ref_stops_no_other` | the branch had the new commit |
| 1 | core `commands::each_command_has_exactly_these_arguments`, `forms_that_are_nearly_right_are_no_command` | no such leases |
| 2 | `reports::a_line_that_does_not_fit_the_change_is_no_success` | `Taken` for `-<tab>:refs/register/ledger<tab>[deleted]` |
| 2 | core `report::a_line_about_something_else_is_no_success`, `each_flag_has_its_meaning`, two properties | yes to a line of another kind |
| 3 | `stored::what_only_the_code_repository_has_is_not_pushed` | the user's `HEAD` was `Taken` |
| 3 | `stored::only_a_commit_is_pushed` | a tag was `Taken` |
| 3 | `stored::the_expected_value_ends_the_look` | no `NotWhole` for a commit with a gap |
| 3 | `stored::a_branch_that_is_called_like_the_commit_is_not_pushed` | `Refused` where `Taken` was expected: Git had sent the branch's commit |
| 4 | `fetch::what_is_no_commit_is_never_whole` | `Ok(Whole)` for the tag |
| 5 | `partial::a_push_from_a_partial_clone_has_the_lock` | `the push has no lock` |
| 5 | `partial::a_push_never_waits_for_the_lock` | pushed while somebody had the lock |
| 5 | `partial::a_git_that_pushes_keeps_the_lock_until_its_last_program_ends` | the lock was free |
| 6 | `limits::a_session_is_fetched_and_copied_alike` | copy: `TooLarge { limit: 16 }`; direct: `Whole` |
| 6 | `limits::each_file_of_a_session_has_the_limit_of_its_kind` | the same |

`partial::a_push_from_another_clone_has_no_lock` and `cleanup::a_cleanup_under_a_pack_writer_loses_nothing` passed before and after: the first keeps ordinary clones without a lock, the second is point 7.

**Point 4, which result each gets.** A blob, a tree and an annotated tag asked for by ID are all `Err(NotCommit { name, id })`, on both Gits, whether the object came with the fetch or was in the code repository and was copied. The error comes from the first look at the store that finds the object, so the second download does not happen. I did not take `Incomplete`, because it says that the remote did not send all of it, and advises `sync --restore`. M4-2b has to treat `NotCommit` as a remote whose tree is not valid. A push may still replace such a value (`stored::what_is_no_commit_can_be_replaced`).

**Point 7, what the pack writer does.** On both Gits `index-pack` reads its input to the end and then fails (status 128, `unable to write file ./objects/pack/pack-<id>.pack: No such file or directory`), whether half of the pack or all but the last 20 bytes had come when the cleanup ran. The store passes `git fsck --full --strict`, a reader gets the same bytes as before, and after the next cleanup nothing is left over. The program under test ends when its input ends, so with the test; every other stand-in stops after two minutes at most.

## Evidence

- `scripts/gate fast`: `RESULT: PASS` on the final code (only this report was edited afterwards).
- Mutation testing, core: `command.rs` 44 mutants and `report.rs` 37 mutants, every one caught or does not compile, none missed, none timed out. (`report.rs` was run by itself after I had stopped a run over the whole directory, which was already past `command.rs`.)
- Mutation testing, host (not asked for), over the changed lines with the new Git only: 65 mutants, 49 caught, 9 do not compile, 7 missed. The run left out `whole.rs`, to be faster. I ran the seven again by hand with `whole::` and `fetch::`: five are caught there. One was a real gap, a second download although the copy had filled the store; the new test `answers::a_gap_that_is_filled_needs_no_other_fetch` catches it. The last, `>=` for `>` where a file is compared with the smaller limit, gives the same result with one question more.
- Breaks by hand, each in a copy of the tree, with both Gits. Every one was found by the tests named:

| Break | Failing tests |
|---|---|
| the lease of the ref stands first | both of `names::` |
| the ID without `^0` | `stored::a_branch_that_is_called_like_the_commit_is_not_pushed` |
| a push is not lent the lock | `partial::a_git_that_pushes_keeps_the_lock_until_its_last_program_ends` |
| the lock is not given up after a push | three of `partial::` |
| the lock is taken in every clone | `partial::a_push_from_another_clone_has_no_lock` |
| the lock is never taken | three of `partial::` |
| the lock of the caller is given up | `partial::a_push_never_waits_for_the_lock` |
| an ID of the other length counts as found | `stored::only_a_commit_is_pushed` |
| what the expected value leads to has to be here | four of `partial::`, `stored::the_expected_value_ends_the_look` |
| the kind is not looked at after a fetch | `fetch::what_is_no_commit_is_never_whole` |
| one limit for all files (the transcript's, the metadata's) | both of `limits::` |
| no limit | `limits::each_file_of_a_session_has_the_limit_of_its_kind` |
| the look at the store also sees the code repository | `stored::what_only_the_code_repository_has_is_not_pushed` |
| any line with a flag that says yes counts | `reports::a_line_that_does_not_fit_the_change_is_no_success` |

- Footprint: the tests of points 1 to 6 with a real Git compare the code repository before and after, but for `partial::a_push_never_waits_for_the_lock`, `a_git_that_pushes_keeps_the_lock_until_its_last_program_ends` and the stand-in in `reports.rs`, which are about the lock and the reader. Point 7 has no transport command in it.
- Existing tests that expect something else now: `answers.rs` (the question about the kind before each walk), `push::a_ledger_that_would_drop_records_is_not_pushed` (a commit that is nowhere gives `NotWhole` with its ID, not `NotAfter`, and for a session not `Refused` by Git), `whole::nothing_is_copied_from_a_commit_that_is_too_large` (its large file is called `transcript`, or the limit of a transcript is not the one that counts), `private.rs` (pushes a commit that the store has). The push tests of `answers.rs` moved to `reports.rs`, one of `push.rs` to `partial.rs`.
- CLI: `hook::git::a_push_of_gitregister_leaves_no_event` publishes a commit of the store, and before it the refusal of the code repository's `HEAD` with `NotWhole`.

## Not done

- No run on Linux, and nothing against GitHub or GitLab: the remotes of the tests are local repositories.
- No run on a checkout of `dce0e4b` (see the table).
- `sync` does not exist yet, so nothing in the product calls `push`.

## Needs a decision

1. ARCHITECTURE 5.5 says that the refspec names the commit by its ID. The code says `<id>^0`, for the reason above. Please change the sentence.
2. `push` does not wait for the lock; it answers `Busy`. M4-2c has to wait and try again, or take the lock itself and say `Some(Held)`. It should do that only when `is_partial_clone` says yes: a lock that the caller has is lent to Git in any clone, and then a slow push keeps the drains waiting.
3. A change takes nearly 1 KiB of the command line now, because of the six leases, and macOS allows 1 MiB in all. A push has room for about a thousand refs, not some thousands. M4-2c has to split a first push of many sessions.
4. What M4-2b does with `NotCommit` after a fetch (see point 4). I think: as with a tree that is not valid, and with a session a replacement by our own.
5. The packet and a comment in `flake.nix` (line 63) call the variable `GITREGISTER_TEST_OLD_GIT`; the flake sets `GITREGISTER_OLD_GIT` (line 139), and the host tests read that. The end-to-end tests read the first one, so in the dev shell they run without the old Git.
6. The packet describes REQ-NFR-006 as "no state after a kill"; in `PRODUCT.md` that requirement is about secrets in logs. I tagged the tests with REQ-STORE-007. REQ-LEDGER-005 is about a remote ledger that does not descend from the last one, which the packet's words also do not say; the test of point 1 carries it as the packet asks.

## Out-of-scope observations

- `crates/core/tests/sync/transport/**` is not in the packet's file list. I changed it, because it holds the tests of the core files that are. `code_commands.rs` is not in the list either and is unchanged; that is why the transcripts are found by asking for `<tree>:transcript`.
- Nix does not see the new files until they are staged: `crates/host/src/transport/check.rs` and `crates/host/tests/transport/{cleanup,limits,names,partial,reports,stored}.rs`.
- Git 2.56.1 takes an ID of 64 digits in a SHA-1 repository for the commit of its first 40; Git 2.34.8 says it is missing. The transport compares the ID that Git found with the one that was asked for. I did not check whether other callers of `Store::measure` can be given such an ID.
