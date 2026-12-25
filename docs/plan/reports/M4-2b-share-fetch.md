PACKET: M4-2b-share-fetch
STATUS: done
REQS: REQ-SYNC-001, REQ-SYNC-002, REQ-SYNC-006, REQ-SYNC-007, REQ-LEDGER-002, REQ-LEDGER-005, REQ-NFR-006. Also named by tests: REQ-SYNC-005, REQ-SYNC-009, REQ-STORE-004, REQ-STORE-006, REQ-STORE-007, REQ-PRIV-003, REQ-INST-005, REQ-NFR-004

`share` and `fetch` work with the built binary, and the receiving half is one function that `sync` can call with `accept`. A second clone reads the links of the first one after `fetch origin`, and nothing else in its repository changes but `register.origin.fetch`.

`sync` does not exist yet, so 52 of the 60 end-to-end tests in my copy still fail, each at its first `sync` (list below). The base is 433dc61.

## What changed

**Core (pure), `crates/core/src/`**
- `sync/receive.rs` (new): `Last`, `Facts`, `decide`. The decision of step 3.
- `sync/trusted.rs`, `sync/remote_error.rs` (new): the state files `trusted` and `error` (FORMATS §6).
- `sync/one_place.rs` (new): `check_one_push_url` (D50) and `has_two_places`.
- `sync/words.rs` (new): the fixed sentences of `share`.
- `sync/cleanup.rs`: what becomes of local sessions after a merge, what arrived, which entries disagree now.
- `sync/transport/listing.rs`: `Seen::has_branch_like`, the one accessor the packet allows. `sync/mod.rs`: the module lines.
- `plan/mod.rs`, `plan/refs.rs`: `StorePlan::keep_remote_ledger`. Step 4 lacked it: the ref `refs/register/remotes/<remote>/ledger` has to move in the same transaction as the merge.

**Host, `crates/host/src/`**
- `store_io/apply.rs`, `store_io/refs.rs`: apply that part of a plan, and read the ref (`Store::remote_ledger`). Same reason.
- `code_commands.rs`: allows exactly `config --local register.<remote>.{share,fetch,commits} <value>` with checked values.

**CLI, `crates/cli/src/`**
- `sync/{mod,settings,state,receive,view}.rs` (new): the three keys, the state files, the receiving half, its lines and its JSON.
- `share.rs`, `fetch.rs` (new).
- `lib.rs`, `config.rs`: wiring.
- `table.rs`: the two commands. **It is not in the packet's file list**, and there is no other place for a command.

**Tests:** `crates/cli/tests/cli/share/mod.rs`, `crates/cli/tests/cli/fetch/{mod,refused,accepted,ended,several}.rs`, `crates/host/tests/store/remote.rs`, `crates/core/tests/sync/{files,receive,places}.rs` (all new). Lines added in the existing `cleanup`, `listing`, `plan`, `git`, `table` and `main` tests.

The files under `tests/e2e` that differ in this copy are yours, not mine.

### For M4-2c

`receive(machine, layout, remote, &Asked { accept, with_heads, limits, program }) -> Received`. `Received` has `outcome`, `seen` (the whole look), `merge` (`theirs`, `merged`, `arrived`, `removed_here`, `conflicts`), `problem` (a sentence that ends with what to do) and `words` (from Git, not escaped). It takes the lock itself, never during a look, and has given it back when it returns. The store must exist. `sync::view::{members, lines}` make the document and the text.

### For the merge with M4-2d

- `share` and `fetch` push nothing, so the new argument of `Transport::push` touches none of my code. I have no partial-clone rule.
- `of_transport` in `crates/cli/src/sync/receive.rs` matches `TransportError` without a wildcard, so it will not compile until the two new errors have an arm. This is the decided behaviour (`invalid`, remembered, nothing merged):
  ```rust
  TransportError::NotCommit { .. } | TransportError::NotWhole { .. } => invalid(not_valid(&problem)),
  ```
  Today a ref that leads to a tag, a tree or a file already ends as `invalid`. The test `a_ref_that_leads_to_no_ledger_is_invalid` checks that without the wording of the message.
- D57: this packet has no `status` `remotes`. Nothing here reads or clears the `pushed` marker.

## Evidence

- gate: `RESULT: PASS`
- tests added: 10 for `share`, 32 for `fetch`, one unit test each in `settings.rs` and `view.rs`, and the core and host tests in the files above.

| Acceptance | Test |
|---|---|
| 1 `share` | `sharing_is_shown_and_then_recorded`, `a_look_writes_nothing`, `a_consent_is_renewed_for_other_urls`, `the_remote_with_the_code_is_part_of_what_is_agreed` |
| 2 interruption | `an_interrupted_share_enables_nothing`: every call fails once and is the last one once, from four starting states |
| 3 unfit and unknown remotes | `an_unfit_remote_is_refused_with_its_setting`, `arguments_that_make_no_sense_are_refused` |
| 4 two clones | `a_second_clone_reads_what_the_first_one_recorded` (SHA-1 and SHA-256) |
| 5 the cases of step 3 | `fetch/refused.rs`, `a_remote_without_a_ledger_is_done`, `what_is_new_is_merged_into_what_is_here` |
| 6 tombstones | `tombstones_remove_what_they_name` |
| 7 crash gaps | `each_gap_of_a_merge_is_closed`, and three tests that interrupt `fetch` at every call |
| 8 busy, unreachable | `a_store_that_is_locked_is_busy`, `a_remote_that_is_away_is_unreachable` |
| 9 the branch | `a_branch_with_the_name_of_the_ledger_is_no_ledger` |
| 10 property test | in `crates/core/tests/sync/receive.rs` |

### Mutation check

- **Core**, changed lines: 102 mutants, 77 caught, 25 do not compile, none missed. Only the test targets `sync` and `plan` ran against them.
- **Host**, changed lines: 16 mutants, 15 caught, 1 does not compile.
- **CLI**, the new files: 182 mutants. 37 do not compile. 130 were caught: 108 outright, and 22 that ran out of time after a test had failed. The other 15 showed gaps in my tests.
  - 12 are caught now by assertions I added. I checked each again with its new test, eight by hand and four with cargo-mutants. I did not repeat the whole run.
  - 2 change nothing that a user sees: `receive.rs:349` (without the guard, one more call of Git) and `receive.rs:477` (the size of an unchanged ledger is checked once more).
  - 1 is not tested: `receive.rs:439`, `OutputTooLarge` (see the gaps).
  - The run left out the four tests that interrupt a command at every call.
- **By hand**: `last.commit().filter(|last| continues || *last == seen)` in `receive.rs` with `&&` for `||`. Caught by `only_what_is_new_in_the_history_is_looked_at`.

### End-to-end tests

Run on the final product code with `GITREGISTER_TEST_OLD_GIT` set to 2.34.8: 8 pass, 52 fail. The 8 pass with both Gits (2.56.1 and 2.34.8). All 52 stop at `there is no command 'sync'` with the first Git, so they never got to the old one, and what they ask of `share` and `fetch` after that point has not been checked.

Pass:
- `sharing`: `share_shows_every_url_and_records_the_choice`
- `transport`: `share_refuses_a_remote_with_several_push_urls`, `share_refuses_a_remote_that_cannot_be_made_safe`, and the five `scene_…` tests, which run no gitregister command of this packet

Need `sync` (red until M4-2c):
- `sharing`, all other 38: `a_changed_url_needs_share_again`, `a_clone_that_is_behind_says_what_waits_and_sends_it_after_a_fetch`, `a_clone_that_publishes_between_the_look_and_the_sync`, `a_clone_that_was_offline_merges_later`, `a_commit_that_was_amended_away_is_neither_sent_nor_waited_for`, `a_dry_run_announces_exactly_what_is_sent`, `a_dry_run_takes_in_what_waits`, `a_large_session_in_a_sha256_repository_with_an_unusual_path`, `a_level_decides_what_goes`, `a_level_in_the_configuration_cannot_replace_share`, `a_missing_ledger_can_be_accepted`, `a_missing_ledger_is_reported_and_restored`, `a_private_session_stays_until_it_is_allowed`, `a_project_that_moved_takes_its_records_with_restore`, `a_push_url_of_another_repository_is_named_when_the_ledger_is_missing`, `a_push_url_of_its_own_is_allowed_and_share_says_what_it_must_be`, `a_refusal_is_said_once_remembered_and_tried_again_by_hand`, `a_refused_transcript_leaves_its_entry`, `a_remote_without_a_ledger_is_no_failure`, `a_replaced_ledger_waits_for_accept`, `a_second_clone_reads_with_fetch_alone`, `a_session_of_mixed_scope_waits_for_allow`, `a_session_with_unpushed_work_keeps_its_newer_transcript`, `a_transcript_goes_after_its_entry`, `a_withdrawal_reaches_the_other_clone`, `accept_and_restore_with_nothing_to_do_are_a_plain_sync`, `an_invalid_ledger_is_not_merged_and_does_not_stop_the_others`, `each_remote_has_a_place_of_its_own_in_the_store`, `links_beside_the_code_and_transcripts_elsewhere`, `nothing_is_sent_before_share`, `share_and_sync_refuse_what_they_do_not_know`, `share_none_stops_and_removes_nothing`, `share_without_a_level_only_shows`, `shared_records_hold_no_free_text`, `status_shows_a_remembered_refusal`, `the_link_of_an_unpushed_commit_waits_for_the_push`, `two_clones_that_publish_at_once_both_succeed`, `what_the_remote_advertises_now_decides`
- `transport`, 14: `a_ledger_that_was_fetched_by_hand_does_no_harm`, `a_partial_clone_reads_and_shares`, `a_push_url_that_was_added_after_share_stops_the_push_alone`, `a_remote_that_is_away_does_not_stop_the_others`, `a_shallow_clone_reads_and_shares`, `a_url_rewrite_and_a_credential_helper_of_the_repository_are_used`, `after_sharing_plain_git_knows_nothing_of_it`, `no_hook_of_the_code_repository_runs`, `only_fetch_and_sync_connect`, `over_a_path_a_level_says_what_goes`, `over_ssh_a_level_says_what_goes`, `over_ssh_a_second_clone_reads`, `sync_refuses_a_remote_that_became_unfit`, `the_ssh_command_of_the_repository_is_used`

`status_shows_a_remembered_refusal` also has the line about `error.at` that you named. I did not reach it and left the file alone.

### Hand trial

Two clones and one bare remote, the built binary, Git 2.56.1. Shortened: `<dir>` is the scratch directory, and `…` stands for lines that repeat. The ledger went to the remote with plain Git.

```
$ gitregister share origin
origin: not shared
  fetch    <dir>/one/../remote.git
  push     <dir>/one/../remote.git
  level    none: Nothing is sent there.
Whoever can read the repository at these URLs can read what is sent.
gitregister cannot see who that is.
What was sent cannot be taken back from a copy that somebody made.
Nothing is shared with origin, and nothing was changed. To share, run 'gitregister share origin ledger' or 'gitregister share origin all'.
See what would be sent: git register sync --dry-run origin
[status 0]
$ gitregister share origin ledger
origin: shared
  …
  level    ledger: The ledger goes there: which commit belongs to which session, as IDs, evidence tags and numbers, and no text of a person.
  …
[status 0]
$ gitregister share origin ledger --json
{"remote":"origin","level":"ledger","urls":{"fetch":["<dir>/one/../remote.git"],"push":["<dir>/one/../remote.git"]},"result":"unchanged"}
[status 0]
$ gitregister share other all          (its URL has a user and a password)
other: shared
  fetch    https://example.com/x.git
  push     https://example.com/x.git
  …
[status 0]

in the second clone
$ gitregister fetch
No remote is enabled, so nothing was fetched. 'gitregister fetch <remote>' takes what others shared there, and 'gitregister share <remote>' shows what sharing with it means.
[status 0]
$ gitregister fetch origin
origin  merged  (c51f3401a8)
  arrived: 1 link, 1 session record
[status 0]
$ gitregister show HEAD
ec4277bf9d0f  first
  my-agent:run_42  My-Agent m-1  2026-09-29 17:38 UTC  1 step in 0 s
    link        manual     linked by hand
    transcript  not here: this clone does not have it
[status 0]
$ gitregister fetch origin --json
{"remotes":[{"remote":"origin","fetched":"unchanged","ledger":"c51f3401a8d26050a49cca7491e0d13538a3af5f","arrived":{"links":0,"sessions":0,"voids":0,"tombstones":0,"newerFormat":0,"removedHere":0}}]}
[status 0]
files that differ in the second repository: ./.git/config, by register.origin.fetch=true
refs of the remote: refs/heads/main, refs/register/ledger

the ledger on the remote replaced by another history
$ gitregister fetch
origin  replaced
gitregister: origin: its ledger does not continue the one that was accepted from it before, so somebody replaced the shared history, and nothing was merged. Ask those who push there; 'gitregister sync --accept origin' takes the ledger that is there now as the new start.
[status 2]
state/remotes/origin/error: {"at":1798122069,"kind":"replaced","ref":"refs/register/ledger","t":"remote-error","v":1}

the ledger deleted there
$ gitregister fetch
origin  missing
gitregister: origin: the ledger that was accepted from it is gone from there, and nothing was changed here. 'gitregister sync --restore origin' publishes it again, and 'gitregister sync --accept origin' accepts that there is none.
[status 2]

the ledger put back, then the remote moved away
$ gitregister fetch
origin  unchanged  (c51f3401a8)
[status 0]
$ gitregister fetch
origin  unreachable
  Git: fatal: '<dir>/remote.git' does not appear to be a git repository
  …
gitregister: origin: There is no Git repository at the address of the remote. Check it with `git remote -v`.
[status 2]
```

The trial ran before I reworded the end of the `missing` sentence. It is shown here as it reads now.

## Not done / known gaps

- `sync --accept`, `sync --restore` and `sync --dry-run` are named in messages and do not exist before M4-2c. The accepting path is tested through `receive`.
- Removing purged snapshots from `refs/register/remotes/<remote>/sessions/…` is M4-2c's, as the packet says.
- Not tested: a listing of the remote's ledger that is larger than what the host reads of one Git command (`OutputTooLarge`). It is mapped to `invalid`.
- Not tried by me: a remote over SSH or HTTPS, a partial clone, a shallow clone. The end-to-end tests for these stop at `sync`.
- The three tests that interrupt `fetch` at every call took several minutes on this machine under load. They are built like those for `import`.

## Needs a decision

1. **A damaged or newer `trusted` file is reported as `replaced`.** FORMATS has no word of its own for it. Nothing is merged until `--accept`, and the message says what happened. I recommend keeping it.
2. **An `incomplete` that a cut connection caused is written to `error`**, and that would stop the automatic sync until somebody runs a command. I recommend that the automatic sync tries again after `incomplete`. A remote that moved at each of five tries writes no `error` file.
3. **`share <remote> none` works for an unfit remote and for one that is gone from Git** while a setting or a consent is left. The text of §5.5 can be read as refusing it. Refusing would leave a user unable to stop sharing. I recommend keeping it.
4. **A merge that would take the local ledger over its limits is `invalid`**, and nothing is merged, because this clone could not read its own ledger afterwards. FORMATS describes `invalid` only for the remote's ledger.
5. **`share <remote> none` on a remote that was never shared** writes `share = none` and says `stopped`. The second run says `unchanged`.

## Out-of-scope observations

- **`git fast-import` never ends when its input stops inside a `merge` line.** It loops and its memory grows (1.5 GB when I stopped it). Reproduced by hand with Git 2.56.1 and 2.34.8. A `gitregister` that is killed should not cause it: the line is among the first few hundred bytes, which one write carries. This is my reasoning, not a test. My interruption test hit it, because the harness cuts the input in half, and now uses a longer input. Putting the parents of a merge commit in another way would remove the case.
- Several `gitregister` and stand-in `git` processes of other test runs have been running on this machine for 3 to 15 hours, each using CPU time. They are not mine and I left them alone.
- Git allows a remote name with a `/`. `RemoteName` does not, so `share` and `fetch` say that there is no such remote.
- The parser's message for one argument too many repeats what was typed, which can be a URL with a password.
- `Consent::shown()` still shows URLs with an older function than `shown_url`. I do not use it.
- Nix does not see the new files before they are staged.

# Round 2

STATUS: done
REQS: as above; tests now also name REQ-PRIV-001, REQ-PRIV-002, REQ-NFR-008 and REQ-CAPTURE-005

Base: scratch commit c7d40cb in `.work/m42b-r2`. Specification: the main tree at 55cc00a. The first five questions of round 1 are decided and are closed.

## What changed

**1. Names and passwords in words of Git.** `shown_words` (`crates/core/src/sync/transport/url.rs`) now removes, in this order: the part before `@` in whole URLs and in text with `://`; the user part and the password of the remote's own URLs wherever they stand, as written and percent-decoded; and a bare `user:password@`. If a removal makes one of them come together again, nothing of the words is shown.
- `read_push` takes the URLs of the remote too, so the reason of a refused push is cleaned in the same way. This is a new third argument. Its only caller in the product is the transport.
- `NoAnswer` is read from Git's own words and no longer from the cleaned ones. Otherwise a user named `repository` would change the advice.
- **One exception, for you to confirm** (question 1 below): the user name `git`.

**2. Only a tombstone removes content.** `local_cleanup` keeps everything that no tombstone names. New: `kept_older` in `cleanup.rs`, `Merge::kept_older`, `arrived.keptOlder`, and this line:

`  kept here: 1 transcript of an older state than what arrived; 'gitregister transcript <session> --fetch' asks for the newer state`

It counts what this merge replaced, so it is said once. `to_look_at` has the ledger before the merge as a new first argument, and reads fewer trees than before.

The changed M4-1 test, now `what_was_purged_or_scrubbed_elsewhere_goes_and_nothing_else` (1 is replaced by 2, 3 is scrubbed, 9 has no entry):

| The tree holds | Old expectation | New expectation |
|---|---|---|
| 1, 2 | rewritten with 2 | stays |
| 1, 3 | ref deleted | rewritten with 1 |
| 1, 2, 9 | rewritten with 2 | stays |
| 1 (new row) | | stays |
| 3 (new row) | | ref deleted |
| 1, 2, 3, 9 (new row) | | rewritten with 1, 2, 9 |

The other rows are as they were. `only_sessions_with_something_gone_are_looked_at` is now `only_sessions_with_something_to_do_or_say_are_looked_at`: a session with a replaced snapshot is looked at in the merge that replaces it and not in later ones.

**3. A fault of this clone** is status 2 with its sentence, and no `error` file is written or changed. `fetched` is `incomplete` then, because FORMATS §8 has no other word. The file is still written when Git ended the fetch with an error and when the remote did not send all.

**4 to 8.**
- `the_lock_is_held_for_writing_only` compares the order of the calls.
- A remote that goes away between the look and the end of the fetch has a test, and so has what was remembered before.
- Printed words are cut to 1,024 bytes at a character (`cut_words`, the function that the stored ones use).
- The message for several push URLs names one key (`Remote::push_key`).
- A union over the limits names the limit that it is over (files or bytes) and blames nobody.
- The sentence for an unreadable `trusted` says that the record of what was accepted cannot be read.

**`share <remote> none` for a name that is no remote** works while a `share`, `fetch`, `commits` or `auto` key, or a `consent`, `trusted` or `error` file is left. The files alone were refused before this round. With nothing left it is status 2 and changes nothing; an empty directory counts as nothing. Such a name still gets the key `share = none`, as §5.5 has it for every `none`.

## A session whose local transcript was replaced, today

Tried with the built binary: a clone with the first state, and a ledger that has a second state of the same session.

| Command | What it says |
|---|---|
| `verify`, `verify --full` | all pass; content: `1 transcript`, so the older one is checked |
| `doctor`, `repair` | nothing about it; `repair` leaves the ref as it is |
| `show`, `sessions` | `not here`, in `show` with "this clone does not have it"; the JSON has `"state":"not here"` and the newer snapshot |
| `transcript <session>` | status 2, "is not here: this clone does not have it"; it points to `import` |
| `status` | `1 session, 1 without a transcript here` |
| `import` of the same old file | "already recorded", "recorded before, and then replaced or scrubbed"; the ref stays |

So none of them says that an older state is here. That is M4-5a's.

**Nothing sends such a snapshot.** `select` takes only `state.current()`, `Judged::used` leaves out a replaced one, and `session_push` keeps and adds only current ones. I read this in the code; the property tests of M4-1 check the first and the last.

## Evidence

- `scripts/gate fast`: RESULT: PASS, on the final sources (only this report was written afterwards).
- **Mutation check of the changed lines** (`cargo mutants --in-diff`):
  - core: 62 mutants, 53 caught, 9 do not compile, 0 missed.
  - cli: 33 mutants, 23 caught, 9 do not compile, 1 ran into the time limit without a result (`view.rs:97`, `>` to `>=`). Broken by hand, that one fails `what_arrived_is_said_in_few_lines`.
  - host: 12 mutants, 9 caught, 2 do not compile, 1 missed (`transport/mod.rs:154`, `<` to `>`), because I had left the `push` tests out of the run. Broken by hand, it fails `push::every_push_url_has_its_result`.
- **The two survivors, broken again by hand:**
  - `lock-before-look`: killed by `fetch::ended::the_lock_is_held_for_writing_only`.
  - `unreachable-remembered`: killed by `fetch::words::a_remote_that_goes_away_before_the_fetch_is_unreachable`.
- The real `git://ada:…@127.0.0.1:1/x` and a stand-in for the connection program (it prints `<user>@<host>: Permission denied`, the password alone, and both) are in `crates/cli/tests/cli/fetch/words.rs`, which is new. They look at the text, `--json`, standard error and the `error` file.
- The tests of the core failed before the code was there: they did not compile, and one row then found a real mistake (a `:` that stayed). For the command line I wrote tests and code before the first run, so only the mutation check shows that those tests can fail.

## Not done / known gaps

- The end-to-end tests for sharing are not in this copy, so I did not run them again. I changed none.
- No real host was asked, only 127.0.0.1 and stand-ins.
- `transcript <session> --fetch` is named in the new line and does not exist yet.

## Needs a decision

1. **The user name `git` is removed only where `@` follows it.** §5.5 says every occurrence of the user part. Taken literally, with `git@github.com` Git's sentence "github.com: Permission denied" becomes "hub.com: Permission denied", and "not a git repository" loses its word. The name `git` is secret nowhere. I recommend one sentence in §5.5 for it. Every other name goes everywhere, also inside a host.
2. **Where a fault of this clone is said.** I read §8 so that the remote keeps its row (`incomplete`) and the sentence, and that the other remotes go on. With several remotes the same sentence comes once for each. The other reading is a document with `error` alone. I recommend the row, because a remote that was done before the fault keeps its result.

## Out-of-scope observations

- **`SessionTree::merge` would delete a kept older transcript.** It keeps only what is current and says "empty means the ref is deleted". If `transcript --fetch` (M4-4a, M4-5a) merges a remote's tree that has nothing current either, the older content here goes without a tombstone.
- **A scrub elsewhere does not reach a kept older transcript.** The tombstone names the snapshot that was scrubbed. An older one that is kept here can hold the same secret. It is never sent, but it stays on this disk until the next capture.
- `shown_url` shows `https://user:12/w@host/x` as it is, because `user:12` is a host with a port for Git. A password that starts with digits and has a `/` that is not encoded would be shown by `share`.
- The hook that stops network commands also stops a shell command whose text contains such a URL. I edited those files with the file tools and ran nothing on the network.
- I ran `git add -N` and `git reset -q` on my one new file, to have it in a diff. The index is as it was. No commit, branch or other file was touched.

# Round 3

PACKET: M4-2b-share-fetch
STATUS: done
REQS: REQ-PRIV-001, REQ-PRIV-002, REQ-PRIV-003, REQ-SYNC-006, REQ-NFR-006, REQ-NFR-008

## What changed

- `crates/core/src/sync/transport/url.rs`: the special case of `git` is gone. The user part of one of the remote's own URLs goes wherever it stands when it has 8 bytes or more, and the password when it has 4 or more. Each of the two forms, as written and percent-decoded, is measured by its own length. The exact `<user>:<password>@` of the URL goes at any length, also with a `/` or a space in the password.
- `crates/core/tests/sync/transport/urls.rs`: new rows for 7 and 8 bytes, 3 and 4 bytes, bytes and not characters, both forms, `git`, `me`, `oauth2` and `x` in ordinary words, the `github.com` sentence, a long token alone in the words, and `https://user:12/w@host/x`. The property test now draws parts on both sides of the limits. It also checks that short parts change nothing in words that have no `@` and no `://`.
- `crates/core/tests/sync/cleanup.rs`: two rows for a snapshot that is both replaced and tombstoned.
- `crates/cli/tests/cli/fetch/words.rs`: the user is now as long as a token. A new test has the user `git`, the password `x` and the host `github.com`. Both look at text, `--json`, standard error and the `error` file.
- `crates/host/tests/transport/private.rs`: the user is now 8 bytes long, so the check that it is gone everywhere stays as strong as it was.

Tests that expected a short user such as `ada` to go everywhere now expect it to stay, because the rule changed.

## How I read the rule

1. **`git@github.com: Permission denied` stays as it is.** A short user part in front of `@`, without a password and without `://`, is none of the shapes in §5.5. Round 2 printed `github.com: …` there.
2. **A part of a user or password that has an `@` in it.** Git can take the first `@` for the end, so round 2 also removed the parts between them. For a long password I still remove each part before an `@`, and each part of 4 bytes or more anywhere. For a long user I remove a part only before an `@`. Otherwise the user `me%40example.com` would turn `git.example.com` into `git.`, which is the fault of `hub.com` again.

## A tombstone of a replaced snapshot that was kept

A test already showed it: `fetch::accepted::a_transcript_that_was_replaced_elsewhere_is_kept`. After the older transcript was kept, the other side publishes a tombstone that names it, and the next `fetch` removes the session's tree here. The two new rows in the core say the same: alone in its tree the ref is deleted, and beside the new one the tree keeps the new one. They passed at once, as no code had to change.

## Evidence

- `scripts/gate fast`: RESULT PASS on the final sources, at the second run. The first run failed in one test, `partial::a_push_from_another_clone_has_no_lock` in `crates/host/tests/transport/partial.rs` ("the push has the lock"), with a load average of about 60 on the machine. Between the runs I made the breaks by hand and restored them, so both ran on the same sources. See the observations.
- The new rows and the property test failed on the code of round 2, for the expected reason (`sevenby` was removed). The first try at the command-line test named a package that does not exist, so I did not see that test fail before the code was there. The breaks by hand show that they can fail: with limits of 3 and 1 bytes `a_short_name_and_password_leave_the_other_words_as_they_are` fails, and with limits of 99 `a_name_and_a_password_of_the_remote_are_never_shown` fails. The source is restored and compared.
- `cargo mutants` on the changed lines of `url.rs`, with the `sync` tests of the core: 10 mutants, 10 caught.

## Not done / known gaps

- The end-to-end tests for sharing are not in this copy, so I did not run them.
- No real host was asked, only 127.0.0.1 and stand-ins.
- A token shorter than 8 bytes that is used as the user part, or a password shorter than 4, stays in ordinary words. That is the rule of §5.5.

## Needs a decision

None.

## Out-of-scope observations

- **`partial::a_push_from_another_clone_has_no_lock` failed once in a loaded gate run.** Alone it passed three times, and the second gate run passed. I did not find the cause. That file is not in my diff. `crates/host/src/transport/mod.rs`, which pushes, is in it since round 2, only for how the words of Git are cleaned; its lines on the lock are untouched. The test waits up to 20 seconds until the lock is free, and then asks a second time and asserts on that answer, so somebody who has the lock for a moment in between would be enough. That is a guess from reading it.

# Round 4

PACKET: M4-2b-share-fetch
STATUS: done
REQS: REQ-PRIV-001, REQ-SYNC-001, REQ-SYNC-005, REQ-SYNC-006, REQ-SYNC-007, REQ-NFR-006, REQ-NFR-008, REQ-INST-005

## What changed

1. **The user part in every form of an address** (`crates/core/src/sync/transport/url.rs`). The user is read as Git reads it: brackets around the host alone or around user and host, a port inside them, IPv6, `ssh://` with brackets, `%40` and `%5B`, and for `ssh`, `git`, `git+ssh` and `ssh+git` a host that ends only at `/`. The shown URL follows the same reading: `[user@host:22]:x` is shown as `[host:22]:x`.
2. **A password that Git cuts** (same file). `<user>:<start>` goes at any length for each start before a `/` or `@`, and a start alone from 4 bytes on. A long user part is also taken up to a `/`, by its length of 8.
3. **A store that cannot be written** (`crates/host/src/transport/fetch.rs`, `error.rs`, `crates/cli/src/sync/receive.rs`). After a fetch that Git did not finish, and after a failed `index-pack`, an empty file `tmp_gitregister` is made and removed in `objects` and in `objects/pack`. When that fails the result is the new `TransportError::StoreNotWritten { directory }`: row `incomplete`, status 2, the path in the sentence, no `error` file. **The Host trait has no new method**; `metadata`, `write_file_atomic` and `remove_file` were enough. A missing `objects/pack` is skipped, because Git makes it itself. (Corrected in round 5: a look that was interrupted left `.gitregister.tmp`, which `git prune` does not remove. The file has its own name from the start now.)
4. **`share <remote> none`** (`crates/cli/src/share.rs`) removes the consent first. When the key then cannot be set, the message starts "nothing is shared with origin any more: what was agreed to is removed. But " and goes on with why the key was not set. Status 2.
5. **Names that differ only in case** (`crates/core/src/sync/transport/remote.rs`): new `Unfit::SameLetters`, which names the other remote. Only `none` works for such a remote.
6. **`pushed`** counts as state of a remote (`crates/cli/src/sync/state.rs`).
7. **Two URLs that differ only in what is not shown** (`one_place.rs`, `words.rs`, `receive.rs`): `has_two_places` is now `Places::of` with `One`, `Unseen` and `Apart`. `share` says that they differ in the name or password, which is not shown. The auditor was right about `missing`: it had the same fault, and has its own sentence now.
8. **Traces** (`crates/host/src/environment.rs`): look, fetch and push lose every `GIT_TRACE*` variable and `GIT_CURL_VERBOSE`.

New test files: `crates/host/tests/transport/forms.rs`, `crates/host/tests/transport/unwritten.rs`, `crates/cli/tests/cli/share/stopped.rs`. The other tests are in the files that exist.

## Answers to your questions

- **Characters of a remote's name.** ASCII letters, digits, `.`, `_` and `-`, not starting with `-` or `.`, without `..`, not ending in `.` or `.lock` (`is_remote_name` in the kernel). Letters outside ASCII and their composed and decomposed forms are no question here: such a remote is never accepted and has no state directory.
- **`RemoteError::at_url` and `url` stay.** M4-2c needs them: a push that is refused writes the `error` file with kind `refused`, and the URL that did not take the push is named without credentials (FORMATS section 6, the optional `url`).
- **`SeveralPushUrls::setting` is removed.** It had no caller.

## How I read the rules

- "Another remote" of point 5 is any other `remote.<name>.*` setting, also one without a URL. That can refuse a remote because of a forgotten section, and the message names that section.
- In `<token>:<password>@<host>/x`, without a scheme, Git takes the token as the host. It goes from the words, but the shown URL keeps it, as an older row for `host:a@other/x` says.

## Evidence

- `scripts/gate fast`: RESULT PASS on the final sources, at the third run. The first run is explained in the next point. The second was red only in `writers::whoever_is_killed_after_its_reader_has_written_nothing`, one of the two you named, so I ran the gate once more on the same sources.
- **Runs that I repeated because of the full process table (22:54 to 23:40).** My first gate run ended red in that window, in `each_hook_returns_quickly` and `installed::the_installed_hooks_return_quickly` (tests of the hooks, which this packet does not touch); right after it a command of mine failed with "fork failed". Outside the window both passed alone on the same sources, and I repeated the whole gate. The test runs in which I first saw the new tests fail were also in the window; each failed at its own assertion with the wrong value or text, not at starting a program. I did not repeat those on the old code.
- **Red first.** Points 1 and 2 (core), 3, 4, 5 (core), 6, 7 (core) and 8 were seen to fail before their code. Three tests I did not see fail for the right reason, because the core code was there before them: the command-line tests of points 5 and 7, and the row for `missing`. `forms.rs` and the bracketed row in `fetch/words.rs` were also written after the core code; I put the `url.rs` of round 3 back, saw both fail with the token in the text, and restored the file. For the three command-line tests, and for the http part of the trace test (which had failed at its push part first), I broke the code by hand: all four fail. The sources are restored and compared with checksums.
- `forms.rs` has 25 forms. An ssh stand-in notes whom Git tells it to connect to, so each row is checked against what Git really does, with both Git versions.
- The test for point 8 uses a small server on 127.0.0.1, checks that the header was sent and that it is not in the words.
- **Mutation testing of the changed lines.** Core: 64 mutants, 59 caught, 2 that do not compile, 3 missed; I added rows for the three and they are caught now. Host: 11 mutants, 8 caught, 2 that do not compile, 1 missed (the `Debug` text), caught now by a new check. Command line: 10 mutants, 8 caught, 2 that do not compile. An earlier core run was stopped by me, because its limit of 24 seconds gave only time-outs on the loaded machine.

## Not done / known gaps

- The end-to-end tests for sharing are not in this copy, so I did not run them. No real host was asked.
- The names that differ in case ran only on this Mac's file system, which takes them for one. The test has the other branch too, for a file system that tells them apart, and that branch has not run.
- A disk that is full and still takes an empty file stays `incomplete`, as section 5.5 says.

## Needs a decision

None.

## Out-of-scope observations

- Git can also be told to trace by `trace2.*` keys in the user's own configuration, which point 8 does not turn off. I did not try what they write.
- `FORMATS.md` in this copy is older than the one in the main tree (the `older` transcript state, the Antigravity reader). I worked by ARCHITECTURE 5.5 and 7.1 of the main tree.

# Round 5

PACKET: M4-2b-share-fetch
STATUS: done
REQS: REQ-PRIV-001, REQ-SYNC-001, REQ-SYNC-005, REQ-SYNC-006, REQ-SYNC-007, REQ-NFR-006, REQ-NFR-008, REQ-INST-005, REQ-STORE-004

## What changed

- **Major: a secret as a program prints it** (new `crates/core/src/sync/transport/printed.rs`, `url.rs`). The user part, the password and their parts are looked for without regard to the case of ASCII letters. What is longer than 100 bytes is also taken by its first 100 bytes, at a character. What has a control character is also taken in the form with `?` (a tab and a line end stay, as in Git). `%00` is left as it is written, because Git does not decode it.
- **1. A forgotten scheme** (`url.rs`). What stands between the first `:` and the last `@` is the password, also with a `/`. The cut before a `:` is one more place.
- **2. An `@` in the path** (`url.rs`). When the host has a user part, the path is shown whole. `remote_error.rs` needed a change for this: it refused its own `error` file when the URL in it had such a path.
- **3. An account that the URL shows** (`url.rs`). It stays in the words, except in the shapes.
- **4. `share <remote> none` reads the key again** (`crates/cli/src/share.rs`, `sync/settings.rs`). When `ledger` or `all` is still there: status 2, and the message has the level, the file and what to do.
- **5. State by the exact letters** (`crates/cli/src/sync/state.rs`, `share.rs`, `sync/receive.rs`, `advice.rs`). A directory with other letters has nothing for this name.
- **6. `trace2`** (`crates/host/src/environment.rs`). The three variables are set to `0` for look, fetch and push.
- **7. The look at the store** (`crates/host/src/transport/fetch.rs`). `tmp_gitregister` has that name from the start, through the `append` of the Host trait, so there is still no new method. Only a file that cannot be made is a fault. The comment and the sentence of round 4 are corrected.

## Answers to your questions

- **`trace2`: the premise holds with both Gits (2.56.1 and 2.34.8).** With all three targets in the configuration, the three variables at `0` give no trace. An empty variable does not win over the configuration. The three keys on the command line do **not** work with either Git: it reads that configuration before `-c`. So 7.1 is right as it stands.
- **Does the account rule open anything?** I found one case and closed it. In `https://TOKEN:p/w@host/x` and in `TOKEN:x@host/y` with the scheme forgotten, `shown_url` shows the token, but only because it stands where a host does. The exception would then have let it stay in the words. So it counts only when Git itself reads the name as a user. In every other case the same bytes are on the screen of `share` already.
- **The real ssh was not run.** The guard refuses `ssh` to agents, so I left that test out. The stand-in in `forms.rs` now prints the host in three ways: as given, in lower case, and cut at 100 bytes. A second test there has what Git itself says (`strange hostname '…' blocked`, `protocol '…' is not supported`), with real Git and without a connection.

## How I read the rules

- **Writing under other letters.** On a file system that takes the two names for one, `share Origin all` would write into the directory of `origin`. Section 5.5 only says to whom a state belongs. I refuse such a `share` and `fetch` with status 2, change nothing, and name the directory and what to do with it. `none` works.
- **The host in an address without a scheme.** `host.example:~me/repo@v2.git` looks like a forgotten scheme, so Git's words lose `host.example` there. That is the safe side of the two.

## Evidence

- `scripts/gate fast`: RESULT PASS on the final sources, at the first run.
- **Red first.** The core tests, the host tests of points 6 and 7 and the command-line tests of points 4 and 5 failed before their code, each at its own assertion. The host tests in `forms.rs` came after the core code. I broke the three rules of `printed.rs` one at a time, and each time one of them fails (lower case, 100 bytes, `?`). The source is restored and compared. The new lines for point 2 in the `share` test came after the core code too and were not seen red; the core rows for it were.
- **Mutation testing of the lines changed since round 4.** Core: 50 mutants, 46 caught, 4 that do not compile. Host: 6, all caught. Command line: 29 mutants, 21 caught, 7 that do not compile, 1 missed (the search among several directories), caught now by an added check.
- **Changes to checks that exist.** Four rows or conditions changed because the rule did: `[user:p/w@host:22]:x@y` is shown with its path; "what is shown once is shown the same again" now knows of a name that stood before the host; the property on short names knows the shape `<user>:`; and with two remotes that differ in case, `none` for one now always leaves the consent of the other. `disturbed.rs` lets the empty `tmp_gitregister` be made without a sync.

## Not done / known gaps

- The end-to-end tests for sharing are not in this copy, so I did not run them. No real host was asked.
- Point 5 ran only on this Mac's file system, which takes the two names for one.

## Needs a decision

1. **An email address as the user, with the scheme forgotten.** `me@example.com:secret@host/x` has a user part for Git (`me` on `example.com`), so by the rule of point 2 the path `secret@host/x` is shown whole, by `share` and in the words. Nothing tells it from `git@host:team@corp/x`. I followed the rule. If you prefer the safe side: hide up to the last `@` when that `@` stands before the first `/` of the path. `org/repo@v2.git` would still be shown whole, and `repo@v2.git` directly under the host would not.

## Out-of-scope observations

- **For M4-2c:** `RemoteError::at_url` wants the URL as it is configured. Given one that is shown already, it can cut a path with an `@` a second time. Nothing private comes out, but the path would be short.
- After a remote was renamed only in the case of its letters, the store's `refs/register/remotes/<remote>/…` have the same question as the state directory. I did not look into it.

# Round 6

STATUS: done
REQS: REQ-PRIV-001, REQ-SYNC-001, REQ-SYNC-005, REQ-SYNC-006, REQ-NFR-006

## What changed

- **An `@` before the first `/` of a path is a password** (`crates/core/src/sync/transport/url.rs`), when the host has a user part. `shown_url` hides what stands up to the last such `@`, so `share`, `--json` and the `error` file do too. The words lose it as they lose every other password: alone from 4 bytes on, and shorter in the shape `<user>:<start>`. An `@` behind the first `/` changes nothing, and the path is whole.
- **The bracketed forms follow the same rule.** Git reads one there: with a stand-in for the connection program, both Gits pass `'<password>@host.example/x'` on as the path for `[me@example.com]:…` and `[me@example.com:22]:…`.
- **The new base.** Round 5 compiled on it, and its tests passed, without a change. No test of mine used an old helper. One had the fault that round 3 of M2-5c repaired elsewhere: `the_lock_is_held_for_writing_only` (`crates/cli/tests/cli/fetch/ended.rs`, new in this packet) wanted the lock at the first try, but a program that another test starts can have a copy of it for a moment. It now waits with `wait_until` while the machine of the command is still there. With an `unlock` that does nothing the test still fails.

## What the rule gives

| URL | Shown |
|---|---|
| `me@example.com:secret@host.example/x` | `example.com:host.example/x` |
| `[me@example.com:22]:secret@host.example/x` | `[example.com:22]:host.example/x` |
| `git@host.example:org/repo@v2.git` | whole, without `git@` |
| `[git@host.example:22]:org/repo@v2.git` | whole, without `git@` |
| `git@host.example:repo@v2.git` | `host.example:v2.git` (the known cost) |
| `[git@host.example:22]:repo@v2.git` | `[host.example:22]:v2.git` (the known cost) |

- **The cost is also in the words.** With `git@host.example:repo@v2.git`, `repo` is a password of 4 bytes, so "is no repository" becomes "is no sitory". A test row says so.
- **The consent is not touched by the cut.** It keeps and compares the whole URLs, so `a@v2.git` and `b@v2.git` stay two destinations. When the fetch and the push URL differ only in the hidden part, `share` says that they differ "only in the name or password, which is not shown". For two such repositories that sentence is not exact, but the warning is there.

## Evidence

- `scripts/gate fast`: RESULT PASS on the final sources, at the first run (one earlier run was stopped by me before it had a result, for the change to `ended.rs`).
- **Red first.** Before the code, these failed, each at its own assertion: three core tests (`a_url_is_shown_without_what_is_private`, `a_password_behind_the_address_of_a_person_leaves_the_words`, `a_url_with_an_at_in_its_path_is_kept`), the host test `the_name_in_every_form_of_an_address_is_in_no_text`, and the command-line tests `a_password_behind_the_address_of_a_person_is_never_shown` and `a_consent_is_renewed_for_other_urls`. After the code I corrected three rows of the new core test that I had written wrongly: the two-letter name `me:` (and `a:`) stays when the password goes alone, as in every other form, and one address was not the form I meant.
- **Mutation testing of the lines changed in this round.** 24 mutants, all in `url.rs`, 24 caught.
- **The whole test binaries, once.** `register-host`: 342 tests and 2 in the documentation, 0 failed. `gitregister` (the command line): 706 tests, 0 failed. The change to `ended.rs` came after this run; that test was run alone, and the gate ran all of them again.

## Not done / known gaps

- The real ssh was not run, as before, and no real host was asked.
- A password with fewer than 4 bytes stays in the words where it stands alone, as in every other form (ARCHITECTURE 5.5).

## Needs a decision

Nothing.

## Out-of-scope observations

- **For M4-2c:** `Consent::shown()` in `crates/core/src/sync/consent.rs` (from M4-1) has a rule of its own, `for_people`, which leaves an address without `://` whole, with its user and its password. No command calls it today; only a test does. `sync` must not use it for what it prints. It should go, or call `shown_url`.

## Existing tests whose expectation changed, over all rounds

Made from the diff against `dev`, with the tests that were there before this packet only.

| Test | What it expects now | Rule |
|---|---|---|
| `crates/core/tests/sync/cleanup.rs`, `what_was_purged_scrubbed_or_replaced_elsewhere_goes`, now `what_was_purged_or_scrubbed_elsewhere_goes_and_nothing_else` | A snapshot that a fetched entry replaced stays. Three rows changed: "replaced" and "no entry and a replaced one" from a rewrite to `Keep`; "only what is gone", now "replaced and scrubbed", from the deletion of the ref to a rewrite that keeps the replaced one | REQ-SYNC-006: only a tombstone removes content here |
| The same file, `the_voids_and_tombstones_that_arrived_are_counted`, now `what_arrived_is_counted_by_kind` | Links, sessions and records of a newer version are counted too. The input is larger, so the numbers are others | REQ-SYNC-006: what `fetch` says of a merge |
| `crates/core/tests/sync/transport/urls.rs`, `nothing_private_is_ever_shown` | What is shown once is shown the same again, given that a name stood before the host if there was one. Before: always | 5.5: with a user part, an `@` behind the first `/` is a part of the path |
| The same file, `a_report_has_no_password_in_any_text` | The words of the remote have the password alone as well, and it goes. `read_push` is given the URLs | 5.5: a password of 4 bytes or more goes wherever it stands |
| `crates/host/tests/transport/environment.rs`, `only_transport_commands_reach_the_objects_of_both` | Look, fetch and push also have `GIT_TRACE2`, `GIT_TRACE2_EVENT` and `GIT_TRACE2_PERF` at `0` | 7.1: no trace in what a transport command says |
| `crates/host/tests/transport/private.rs` | The user is `LONGUSER` and no longer `USER`; the hook of the remote also says the name and the password alone | 5.5: a name goes everywhere only from 8 bytes on |
| `crates/host/tests/transport/answers.rs`, `the_last_fetch_is_judged_by_all_of_the_store` and `a_fetch_that_failed_is_not_made_twice` | The same results. The machine in memory now has the directory of the packs | 5.5: after a fetch that failed, gitregister looks whether the store can be written |
| `crates/cli/tests/cli/table.rs`, three tests over all commands | `share` and `fetch` are in the lists | The packet: two new commands |

Two more changes are to helpers and calls, not to an expectation:

- `crates/cli/tests/cli/disturbed.rs` lets the empty file `tmp_gitregister` be made without a sync. Every other `append` is refused as before.
- `read_push` has a third argument (`crates/core/tests/sync/transport/report.rs`, `properties.rs`), and `Refs` a field `remote` (`crates/core/tests/plan.rs`). Their expected values are the same.

# Round 7

STATUS: done
REQS: REQ-PRIV-001, REQ-SYNC-001, REQ-SYNC-005, REQ-NFR-006

## What changed

- **The rule on words (item 1).** `shown_words` (`crates/core/src/sync/transport/url.rs`) passes words on only when every URL of the remote has no `@`, or one with a plain name before it. "Every URL" is each `url` and `pushurl` as configured, and each fetch and push URL after the rewrites (`Remote::all_urls`). For a plain remote the rules for the name are as they were.
- **Held back is a value of its own.** `register_host::transport::Words` is `Passed(text)` or `HeldBack { status }`, in the two errors and in `Pushed`. `read_push` gives `NotTaken(None)`. `sync` has to say something for both.
- **What is said instead.** "Git failed with status 128, and its words are held back, because a URL of this remote has a password in it, or a name that is not plain. 'git ls-remote origin' shows them." In text it is on standard error, in `--json` in the error, and the `error` file has that sentence as its only words.
- **`share <remote> none` (item 2)** reads the key in the repository's own file and sets it unless it is there with `none` alone (`settings::is_none_here`). With two values, `ledger` and `none`, Git refuses to set the key; the command then ends with status 2 and says that nothing is agreed to and that the key is not set, as 5.5 has it.
- **Advice after a rename in case (item 4).** I tried it: with a fetched ledger, renaming or removing the directory both end in a `git update-ref` that fails, and giving the remote its old name works. The message now says so. A test shows the rename and the way back; whoever repairs this in M4-2c will see it fail and can take the clause away.

## How many lines went

| Part | Added | Removed |
|---|---|---|
| Core, `url.rs` (376 lines before, 262 now) | 30 | 136 |
| Core, `printed.rs` (46 before, 34 now) | 7 | 19 |
| Core, all sources | 59 | 159 |
| Host, sources | 42 | 20 |
| Command line, sources | 49 | 14 |

Blank lines are not counted. The search for passwords, for their parts, for decoded forms and for the starts that are cut is gone. What `shown_url` needs stays.

## Answers to your questions

- **Item 3.** Both URLs are rows of `a_url_is_shown_without_what_is_private`, with a comment that says that they are known limits of 5.5. No code.
- **Item 5.** `nothing_private_is_ever_shown` is stricter than in round 6, but not as strict as before the packet. What is shown once must be shown the same again; the other reading is accepted only when the text itself has `@<host>:`, so that a name did stand before the host. That exception has to stay, and the new rule does not touch it: it comes from `shown_url`, not from the words. `me@host:a/b@c` is shown as `host:a/b@c`, and shown again, without the name, that is `host:c`. I ran the property once with 1,000,000 texts; it held.

## How I read the rule

- **An encoded `@` (`%40`) counts as an `@`.** By the letter of 5.5, `ssh://ada%40host/x` has no `@` and would be plain. Git decodes it and finds a name, and in `ssh://ada:<password>%40host/x` a password. So any `%40` after the scheme holds the words back.
- **A helper before a name holds back.** In `helper::https://name@host/x` the text before the `@` has a `:`, so it is not plain.
- **The cost of the rule.** An `@` in a path holds back too: `git@host.example:org/repo@v2.git`, `/a/b@c`. That is the letter of 5.5, and the sentence is then not exact (there is no password). It says how to see the words.
- **"The remote gave no answer."** has no "Try `git ls-remote`" behind it when the words are held back, because the sentence that follows names that command.

## Evidence

- `scripts/gate fast`: RESULT PASS on the final sources. It also passed before the two last changes to tests of the host (`errors.rs`, `reports.rs`); one run was stopped by me near its start, for one more core test.
- **Red first.** Against the unchanged code, 4 of the 5 new command-line tests of `fetch/held_back.rs` failed on words of the stand-in that were shown (the fifth, on plain URLs, has to pass before and after). `the_file_of_the_repository_never_keeps_a_level` failed with `unchanged` where `stopped` was expected. The test on the renamed remote failed on the missing clause. The core and host tests of the rule came together with the code, because the types changed; I did not see them red. The mutants below are the evidence that they test something.
- **The three shapes of the audit** end with nothing of the secret in standard output, standard error, `--json` or any file under the register, with both Gits. The stand-in prints the host alone, in lower case, cut after 100 bytes, then whom and what it was given, then every argument.
- **The property** `nothing_that_is_said_about_such_a_url_reaches_anybody`: 25 random URLs for each of the two Gits, each against two stand-ins (no answer to the look; an answer to the first run only), in both forms of output. One in the core asks the rule itself 8,000 times.
- **Mutation testing of this round's lines.** Core: 19 caught, 3 that do not compile. Host: at first 3 of 5 were missed. For two of them my tests were too weak (the text of the error without words, and the words of the look that follow those of the push); for the third my run had left out the test file that catches it. I wrote the tests, and then all 5 were caught, with 2 that do not compile. Command line: 14 caught, 5 that do not compile.
- **Whole test binaries, once.** `transport` of the host: 83 tests, 0 failed. `sync` of the core: 161 tests, 0 failed.

## Not done / known gaps

- The real ssh was not run and no real host was asked.
- The end-to-end tests were not run in this round.
- For a plain remote, a query that a helper prints in part (`https://host/x?token=…` without the URL around it) stays in the words. 5.5 has no rule on it, and I added none.

## Needs a decision

- **`%40` in 5.5.** I hold the words back for it (above). If you agree, one clause in 5.5 would make it the letter of the rule. Nothing waits for it.

## Out-of-scope observations

- **For M4-2c:** `At.url` of a push report is what Git prints behind `To`, through `shown_url`. For a remote whose words are held back, `sync` should print the URLs of the configuration instead, through `shown_url`: then nothing in its output comes from Git.

## Existing tests whose expectation changed, over all rounds

This list replaces the one of round 6. Made from the diff against `dev`, with the tests that were there before this packet only.

| Test | What it expects now | Rule |
|---|---|---|
| `crates/core/tests/sync/cleanup.rs`, `what_was_purged_scrubbed_or_replaced_elsewhere_goes`, now `what_was_purged_or_scrubbed_elsewhere_goes_and_nothing_else` | As in round 6 | REQ-SYNC-006 |
| The same file, `the_voids_and_tombstones_that_arrived_are_counted`, now `what_arrived_is_counted_by_kind` | As in round 6 | REQ-SYNC-006 |
| `crates/core/tests/sync/transport/urls.rs`, `words_are_shown_without_what_is_private` | The URL of the remote in it had a password; it has a query with the same odd characters now, because words about the old one are held back. The results of the rows are the same (new in round 7) | 5.5: plain URLs only |
| The same file, `nothing_private_is_ever_shown` | What is shown once is shown the same again, except where a name stood before the host. Before the packet: always. The random texts are given to `shown_words` as the URL too, and the result may be "held back" | 5.5: with a user part, an `@` behind the first `/` is a part of the path |
| The same file, `a_report_has_no_password_in_any_text` | The text of the remote is the one from before the packet again, with the same result for a plain URL. For the URL with a password there are no words (changed again in round 7) | 5.5: plain URLs only |
| `crates/host/tests/transport/environment.rs`, `only_transport_commands_reach_the_objects_of_both` | As in round 6 | 7.1 |
| `crates/host/tests/transport/private.rs`, `a_password_in_a_url_is_in_no_text` | Runs for two URLs. With the password: no words of Git and no words of the remote on the ref. With a query only: the words, as before. The user is `USER` again, as before the packet (changed again in round 7) | 5.5: plain URLs only |
| `crates/host/tests/transport/reports.rs`, `a_look_that_fails_takes_no_result_away` | The same, and in addition that the words of the push and of the look are both there (new in round 7) | 5.5 |
| `crates/host/tests/transport/answers.rs`, `the_last_fetch_is_judged_by_all_of_the_store` and `a_fetch_that_failed_is_not_made_twice` | As in round 6 | 5.5 |
| `crates/cli/tests/cli/table.rs`, three tests over all commands | As in round 6 | The packet |

Changes to helpers, types and calls, without another expected value: those of round 6 (`disturbed.rs`, `read_push`, `Refs`), and in round 7 `Words` in the place of a `String` in the host's `answers.rs`, `environment.rs`, `errors.rs`, `fetch.rs`, `push.rs` and `settings.rs`, `Option<String>` in `NotTaken` (`crates/core/tests/sync/transport/report.rs`), and `gits()` in `crates/cli/tests/cli/processes.rs`, which other test files can call now.
