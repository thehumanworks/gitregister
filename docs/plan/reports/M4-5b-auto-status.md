PACKET: M4-5b-auto-status
STATUS: @STATUS@
REQS: REQ-SYNC-008, REQ-SYNC-005, REQ-QUERY-009, REQ-INST-003. Held by tests of this packet too: REQ-LEDGER-004, REQ-NFR-003, REQ-NFR-004, REQ-NFR-006, REQ-CAPTURE-008, REQ-SYNC-002, REQ-SYNC-007.

With `register.<remote>.auto` true, a `git push` is followed by a sync in the background. `status` has a block for each remote, and `doctor` names what a person has to put right about sharing. The base is `518c086`. Nothing is committed or staged, so `nix build` does not see the new files yet.

This is the first pass. Two things were not tried: `ps` on macOS, and a forge.

## What changed

**The hook** (`crates/cli/src/hook/git.rs`). `pre-push` reads the configuration once, writes one marker for each remote that takes its commits from the pushed one, and starts one process when one of them has `auto`. No lock.

**The sync that nobody typed** (`crates/cli/src/sync/auto.rs`, new). It waits for the Git that pushes, reads the markers, drains, and does one remote after another. `go_on` in the same file makes the further rounds, also for a `sync` that a person typed. `sync/markers.rs` (new) reads the markers and takes them away.

**The failures that are remembered** (`sync/stop.rs`, `crates/core/src/sync/remote_error.rs`). Each is written once, in a hold of the lock, and not over a graver one. Each goes only with the success that disproves it.

**The key** (`sync/signed.rs`, `crates/host/src/store_io/sign.rs`). The directory of a run stays until the run has noted the answer, and has a file `remote`.

**`status`** (`status/remotes.rs`, new) and **`doctor`** (`doctor/remotes.rs`, new). Both read `sync/known.rs` (new), which asks no remote.

**The host.** `processes.rs` (new) finds the Git that pushes and says whether a process still runs. `environment.rs` and `real.rs` have the variables with which nothing asks. `log.rs` has the words for how a sync ended.

### Files outside the packet's list

| File | Why |
|---|---|
| `crates/cli/src/lib.rs` | rule 3: the markers are read before the drain that `lib.rs` starts, and whether that drain ended is handed on |
| `crates/cli/src/machine.rs` | the commands reach the new functions of the host through it |
| `crates/cli/src/table.rs` | the two hidden options |
| `crates/cli/src/{fetch,purge}.rs` | one member each: these runs are of another command |
| `crates/core/src/event/mod.rs` | the marker did not have `pusher`, which FORMATS section 6 has |
| `crates/core/src/sync/{pushes,remote_error,sign,mod}.rs` | pure rules: how a push stands, which failure stays, whether a key is named |
| `crates/cli/src/drain/queue.rs` | one line in a test, for the new member |

The host's own list of changes is allowed by the packet "for the detached start and the waiting". The drain's start is used as it is. The waiting is new, because nothing waited for a process before.

## Evidence

- gate: `@GATE@`
- `register-core` and `register-host`: all tests pass, with both Gits.
- `gitregister`: @SUITE@
- `e2e`, `--test hooks`: 29 passed, 0 failed.

### How long a push takes

60 pushes of one commit each to a repository on the same disk, Git 2.56.1, release build, the three kinds in turns.

| | median | 90 % within | longest |
|---|---|---|---|
| without gitregister | 24.1 ms | 27.3 ms | 30.1 ms |
| with its hooks, `auto` not set | 33.2 ms | 38.5 ms | 55.4 ms |
| with its hooks, `auto` true | 35.0 ms | 38.7 ms | 42.4 ms |

So `auto` costs 1.8 ms, which is the start of the process. The hook costs 9 ms in both cases. It runs one `git config` more than before this packet; I did not measure the hook of before.

`status` in a clone with 1,000 links takes 122 ms (median of 25) when no remote shares, and 108 ms with one remote that has all of them. That is the same within the noise.

### The hand trial

A scratch `HOME`, a bare repository as the remote, the release build:

1. A push: `git push` ended with 0, the log had `auto-sync done records=1`, and the remote had the link.
2. A dry run, and a push that the remote refused: `nothing-to-send`, and the remote had what it had before.
3. A remote that refuses `refs/register/*`: `refused`. Two more pushes, the second after the remote took it again: `refused`, and the remote was not asked. `status` named the failure and `gitregister sync origin`. That command sent all three links, and the failure and the markers were gone.
4. A remote that was away: `unreachable`, nothing remembered.
5. A signing program that says no: `not-signed` for four pushes, and the program ran once. With a good key `sync` sent a signed commit.
6. `doctor` without `user.signingkey`: a `fail` line for `signing` with what to do.

### The mutation check

One line was broken at a time and put back. The tree was the same afterwards.

| Broken line | Tests that failed |
|---|---|
| `markers.rs`: a push that only counts as over loses its marker | `a_marker_without_a_process_stays_for_an_hour`, `a_sync_ends_while_another_push_is_under_way` |
| `markers.rs`: a drain that did not end changes nothing | `a_sync_whose_drain_did_not_end_clears_no_marker` |
| `auto.rs`: no further round | `a_push_that_ends_after_the_drain_is_not_done_with_it` and two more |
| `auto.rs`: no stepping back | `a_killed_run_is_nobody`; two more tests hung, see below |
| `auto.rs`: `error` and `auto` not read again before the key | first none, now `an_automatic_sync_asks_whether_it_may_just_before_the_key` |
| `stop.rs`: any success removes any failure | `a_failure_goes_with_the_success_that_disproves_it` and three more |
| `stop.rs`: a failure over a graver one | `a_failure_is_written_once`, `a_no_is_not_lost_to_another_run` |
| `hook/git.rs`: started without `auto` | `a_push_starts_one_sync_where_one_is_wanted` |
| `signed.rs`: the file `remote` not written | `one_automatic_sync_asks_the_key_at_a_time`, `a_signature_is_sent_whatever_is_pushed_meanwhile` |
| `environment.rs`: no `SSH_ASKPASS` | `nothing_asks` |

The fifth one survived the first time: the code was right, and nothing tested it. The test is new. In the fourth and the ninth, tests waited for ever for a key that nobody was to ask. They now answer such a question and fail.

## Rules 1 to 14

Tests are in `crates/cli/tests/cli/sync/auto/` where nothing else is said.

| Rule | Code | Tests |
|---|---|---|
| 1 the hook | `hook/git.rs::pre_push`, `host/processes.rs::pushing_git` | `hook/push.rs` (5 tests); e2e `the_marker_names_the_git_that_pushes` (five shapes of a hook, two of a push); three tests in `processes.rs`, also of the table of `ps` |
| 2 the waiting | `sync/auto.rs::wait` | `the_sync_begins_when_the_push_is_over`, `a_push_without_an_end_is_waited_for_ten_minutes`, `a_push_that_nobody_can_look_at_is_waited_for_a_fixed_time` |
| 3 markers, then the drain | `sync/markers.rs`, `core/sync/pushes.rs`, `lib.rs` | `a_push_that_ends_after_the_drain_is_not_done_with_it`, `a_sync_whose_drain_did_not_end_clears_no_marker`, `a_marker_without_a_process_stays_for_an_hour` |
| 4 one remote after another | `sync/auto.rs::run`, `sync/command.rs::all` | `every_push_is_followed_by_a_sync` |
| 5 beginning at a remote | `sync/auto.rs::begin` | `a_refusal_is_not_tried_again_at_each_push`, `a_sync_by_hand_asks_the_key_again`, `a_damaged_failure_waits_for_a_person` |
| 6 before the key | `sync/auto.rs::steps_back`, called in `sync/signed.rs::draft_or_prepare` | `an_automatic_sync_asks_whether_it_may_just_before_the_key`, `one_automatic_sync_asks_the_key_at_a_time`, `an_automatic_sync_leaves_the_key_alone_after_a_failure`, `a_sync_by_hand_never_steps_back` |
| 7 the sign | `host/store_io/sign.rs::{name_remote, is_key_awaited}` | `a_killed_run_is_nobody`; host: `a_run_says_for_which_remote_it_waits` |
| 8 the answer | `sync/signed.rs::{bring_in, leave_unsigned}` | `a_no_is_not_lost_to_another_run`, and `sync/signing.rs` for the lock that is not got |
| 9 the failures | `sync/stop.rs::{disproved, remember_locked}`, `core/sync/remote_error.rs` | `a_failure_is_written_once`, `a_failure_goes_with_the_success_that_disproves_it`; core: `a_failure_never_takes_the_place_of_a_graver_one`, `a_success_ends_what_it_disproves_and_nothing_else` |
| 10 the end at a remote | `sync/auto.rs::go_on` | `pushes_in_a_row_are_all_followed`, `a_signature_is_sent_whatever_is_pushed_meanwhile`, `a_sync_ends_while_another_push_is_under_way` |
| 11 other ends | the same: only a run that finished gets there | `a_marker_outlives_every_other_end`, `a_marker_outlives_a_sync_that_is_killed` |
| 12 the log | `sync/auto.rs::{note, entry}`, `host/log.rs::Synced` | `the_line_of_a_sync_says_how_much_it_sent`, and the word in nearly every other test |
| 13 `status` | `status/remotes.rs` | `nothing_waits_without_a_reason_when_every_program_has_ended`, `status/remotes.rs` (8 tests) |
| 14 without locks | `is_key_awaited` is false when no lock can be busy | `without_locks_nobody_steps_back` |

`every_push_is_followed_while_a_key_waits` runs each of nine steps beside a waiting key, for a typed and an automatic sync, and 15 generated orders of several steps. `every_push_is_followed_without_a_key` runs six orders of two pushes, each with an event that no drain had read.

**The nine rows of `verification/models/README.md`.** All the tests that they name exist under those names. The three promises of `Sharing.beside.cfg` (`ADoneSyncIsNoted`, `TrustedNeverGoesBack`, `NoFalseAlarm`) are of `M4-7` and are not here.

**"What the code of M4-3 does otherwise."** Each point there is changed: the markers are read before the drain; the directory stays until the answer is noted; `remember` is written once and with the lock; `finish`, which removed any failure, is gone.

## The purge, against the five points of "A purge that signs"

1. *Its directory must not name a remote.* It holds. `purge` runs as `By::OtherCommand`, which never writes the file `remote`. A deletion that a `sync` finishes is part of that sync and does write it.
2. *Its No may be written in the hold in which its directory goes.* So it is now (`leave_unsigned`). Before, it was written at the end and without the lock.
3. *Its good look may take away `invalid`, `replaced`, `missing` and `incomplete`.* It does, in the hold of the look.
4. *Its Yes and its push must leave `unsigned` and `refused` alone.* This did not hold: `finish` took away any kind. Now it does. What a person sees of it: after a purge that a remote refused, a second `purge` that the remote takes leaves `refused` there, until somebody runs `sync`. `crates/cli/tests/cli/purge/remotes.rs` expected the opposite and now expects this.
5. *It clears no marker.* It holds. `purge/events.rs` removes events of the session alone, and `purge` never calls `go_on`.

M7-5's line for a command that waits for the lock is not printed by an automatic sync, nor by a further round (`RealHost::ask_nobody` drops it). `a_push_that_is_followed_is_not_held_up` and the check in `follow_on` that nothing is printed cover it.

## Tests that were changed

| Test | Before | After | Why |
|---|---|---|---|
| `hook/git.rs::a_hook_runs_git_once_or_twice` | no `git config` in `pre-push` | one | the hook has to know who follows |
| `status.rs::an_empty_register_costs_one_question` | one question | two, and the name says so | `status` reads the settings of the remotes |
| `status.rs`, `doctor.rs`, two tests and one with a machine in memory | no answer for that question | "no setting" | the same |
| `fetch/{ended,refused}.rs` | `error` held the letter `x`, and a `fetch` took it away | it holds a real `missing` | FORMATS section 6: a file that cannot be read counts as a refusal, so only a person takes it away. `a_damaged_failure_waits_for_a_person` covers that |
| `purge/remotes.rs` | a later purge takes `refused` away | a `sync` does | point 4 above |
| `share/mod.rs`, the files that are left of a remote | also `pushed` | without it | ARCHITECTURE section 4.5 has no such file any more, and nothing ever wrote one |
| `sync/races.rs` | the marker was that file | it is an event | the same |
| `sync/signing.rs::a_purge_finishes_while_a_key_waits` | waits for the directory to go | waits for the lock in it | rule 8: the directory stays until the answer is noted |

## Not done / known gaps

- **macOS.** `ps` is built (`ps -A -ww -o pid=,ppid=,args=` for the way up, one `ps -p` for each look) and has tests with a made-up table. It was not tried on a Mac.
- **The markers of a remote for which no `sync` runs** stay in the queue. Every `git push` leaves one, also in a clone that shares nothing, and `waiting.events` counts them. No drain and nothing else removes them. This was so before this packet. See "Needs a decision".
- **The signature after a commit of the user.** A push throws no signature away. A drain that records a new commit while the key waits does: the ledger of the clone moved, so the run starts again and asks once more, five times at most. The model says so too ("unless something moved"). For a person who keeps committing it means more than one question.
- No test starts a credential helper. Its standard input is the null device and `GIT_TERMINAL_PROMPT` is 0, which the test `nothing_asks` sees.

## Needs a decision

1. **Markers where nothing is shared.** `pre-push` could write one only for a remote with a setting of gitregister or with state here. Rule 1 says "for each remote", so I did not do it. I propose it for the next change of the specification: otherwise a clone that never shares collects one small file for each push.
2. **A further round only where `auto` is true.** Rule 10 lets any `sync` go on for a push that ended meanwhile. Rule 5 then ends the round at once when `auto` is off. I ask that before the drain, so a clone without `auto` gets no second drain and no line in the log. The result is the same.

## For the architect

Points where the specification says something else than was built, or nothing, each with a sentence for it.

1. ARCHITECTURE section 5.5 "Auto", "with four differences": there are five with the stepping back. "It is a `sync <remote>` with these differences:"
2. The same, the variables: `SSH_ASKPASS_REQUIRE=force` is set too, because OpenSSH otherwise asks a terminal before it asks the program of `SSH_ASKPASS`. "..., `SSH_ASKPASS_REQUIRE=force` (OpenSSH asks a terminal first without it), ..."
3. The same, a process that gives up after ten minutes writes one line `not-tried`, whatever number of remotes it was for. "It writes one line for all of its remotes then."
4. The same, a hook that cannot read the configuration: "When the configuration cannot be read, the hook writes the marker of the pushed remote alone, starts nothing, and leaves a line in `log`."
5. The same, a remote that the configuration names and Git does not have gets no marker: "A remote that follows R counts only when Git has a remote of that name."
6. The same, or FORMATS section 8 `sync`: the words in the log have hyphens in place of spaces, because a kind is one word: `done`, `nothing-to-send`, `not-shared`, `share-again`, `not-tried`, `not-signed`, `refused`, `kept-moving`, `unreachable`, `unfit`, `left-to-another`. The numbers are `records` and `transcripts`, left out when they are 0. A remote that could not be reached at its first look has `unreachable`, where the document of `sync` says `not tried`.
7. FORMATS section 8 `status`: `lastFailure` "does not count the lines `done`, `nothing-to-send`, `not-shared` and `left-to-another` of an automatic sync, which are no failures."
8. FORMATS section 8 `status`, `level`: "the lower one of the configuration's level and the one that was agreed to". `error` of a file that cannot be read: "`{"kind":"refused","at":null}`". `notThere`: "`null` when the copy of the remote's ledger cannot be read". `consent` with `share` set and no consent at all: "`share again` with `changed: ["level"]`".
9. ARCHITECTURE section 5.6: "A `purge` leaves a remembered `unsigned` or `refused` of a remote as it is, also when its own push is taken. A `sync` that a person types takes it away."
10. The packet asks for the remote's name in the log line. DECISIONS D57 and section 5.5 say that there is none, and none is there.
11. `verification/models/README.md`: the rows of `AutoSync` say "To be written in M4-5b". The tests are there now.

Seen on the way, and not touched: section 5.5 "Mirror pushes" says that `pre-push` prints a warning for a remote that is configured as a mirror. I found nothing in the code that does.
