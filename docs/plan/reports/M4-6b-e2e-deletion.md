# M4-6b-e2e-deletion: report

## Integration run

On Linux at `6c7da97`, all 24 cases in the [deletion suite](../../../tests/e2e/tests/deletion.rs)
passed. The run at `dd33fbf` had 19 passes and five failures. The
[integration record](../reviews/integration-2026-12-29.md#other-issues-found-in-integration-tests)
explains the D103 refusal, local transport, dry-run and reader cleanup
changes. The reader case also passed separately on both pinned Gits.

The later sharing run exposed a weakness in the queued event used by
`a_purged_session_cannot_come_back`. In the 24-case run the event
could be refused even without the purge. The [stronger case](verification-integration.md#queued-captures-and-partial-clones)
first demonstrates that the same session reaches the remote. It passed
on both Gits with the fixture from `760698a`. The [combined repeat](verification-integration.md#combined-sharing-deletion-and-transport-targets)
at `080c15b` passed all 24 deletion cases with that fixture.

This is the selection for repeating just that suite. The integration
run used the same dev binary as the [offline demonstration](verification-integration.md)
and ran the whole end-to-end package with `--no-fail-fast`.

```sh
export CARGO_PROFILE_DEV_OPT_LEVEL=0 CARGO_PROFILE_TEST_OPT_LEVEL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo build -p gitregister --bins --offline --locked
GITREGISTER_TESTS=whole RUST_TEST_THREADS=2 \
  cargo test -p e2e --offline --locked --test deletion
```

The original packet report follows.

Tests for `purge`, `scrub`, `transcript --fetch`, signed publishing, `verify` of signatures, the automatic sync and `status` `remotes`, written from the specification at `a34b80c` and, for the signatures of `verify`, `a8b7b46` (D54).

## Belongs to round 2 of M4-6a, not to this packet

Two changes in `tests/e2e/tests/sharing.rs`, as asked: number 38 (only the words "one repository" count) and number 40 (new test `restore_without_a_consent_is_a_plain_sync_where_a_ledger_is`).

A mistake of mine in that file (`status_shows_a_remembered_refusal` read `error.at` as a number) is corrected in round 2 below.

## What the specification did not decide (round 1; decided by D57, see Round 2)

"A5.6" is ARCHITECTURE §5.6, "F8" is FORMATS §8. **Bold** items can lose content, leak it, or leave a user stuck. The comments in the tests say "list 45".

| # | Place | Reading 1 | Reading 2 | What the test takes |
|---|---|---|---|---|
| 41 | F8 `purge` `here.bytes` | Bytes of the transcripts | Transcripts and manifests | Either: at least the transcript's bytes |
| 42 | Packet, scenario 5: "a key that names no session: status 2, nothing written", against A5.6: an unknown full key is accepted | Status 2 for every unknown name | A full key gets a tombstone, `wasKnown` false, status 0 | A5.6. Status 2 for unknown digits, for fewer than 8 digits and for text that is no key |
| 43 | Packet, scenario 2: `import` of a purged session is "refused" | Status 2 | Status 0 with `result` `purged`, as the binary does today | Reading 2 |
| 44 | **A5.6 with §5.5 Signing: signing is required and fails while a purge or a scrub publishes its tombstone.** F8 has no `not signed` among the results | The deletion waits, with a result that F8 lacks | A deletion goes out unsigned: removing a leak matters more | Only the good case: the commit of a deletion is signed. The failure is not tested |
| 45 | A5.6 "how many more values were replaced" against F8 `redactions`: "its count", the new snapshot's | The difference | The whole count of the new snapshot | F8 |
| 46 | **A5.6 scrub: "a current snapshot whose content cannot be obtained is tombstoned without a replacement".** Does a remote that is not reached for a moment count? | Yes. A scrub without network, in a clone that has only the ledger, then deletes the only shared copy for everybody | Only when each remote that could have it answered and none has it (as D54 says for `check`); otherwise nothing is written, status 2 | Only the safe case is tested: the remote answers and has no ref. The exit status is not asserted. I recommend reading 2 |
| 47 | **A5.6 scrub in a clone without the transcript: "not kept if it was not here before".** Where does the new snapshot live, when no remote may get it (level `ledger`) or none takes it? | It is dropped, and the redacted transcript exists nowhere once the old one is deleted | It is kept here until a `sync` sent it | Only that the value is gone, everywhere. With the level `all` and a remote that accepts |
| 48 | A5.6 "the tombstones and the new entries are published" against the SessionEntry row of §5.5, for a session that is `private` or has pending work | The new entry goes, the transcript does not | The new entry waits as well | Asserted for a lowered level only (entry there, no transcript). For the other two: the tombstone is there and no content |
| 49 | **§5.5 "Auto": "writes one line to `log` (fixed words, the remote's name and numbers)" against §4: `log` holds "one line for each failure", and an entry "has no place for text that was read from anywhere"** | A line for each run, with the name | A line only for a failure, without the name | One line for each run that names the remote. When §4 wins, `log_lines` in `src/removal.rs` and the waits that use it have to change |
| 50 | §5.5 `transcript --fetch` when the transcript is here | No network | It looks for a newer one | No network |
| 51 | §5.5 "Nothing that runs from a hook signs" against "the automatic sync does not ask the user's key agent again at every push" | The automatic sync, which a hook starts, never signs, so with required signing it never publishes | It signs, and stops after one failure | Only what both allow: after a failure it does not ask again |
| 52 | F8 `status` after an automatic sync that could not log in. A remote that is not reached leaves no `error` file, so `remotes` says nothing | `lastFailure` alone | A key of the remote as well | `lastFailure` is not `null`, and the text names the remote. Whether `hasPushWaiting` stays true is not asserted |
| 53 | **§5.5 "nothing it starts can ask a question".** `GIT_TERMINAL_PROMPT=0` does not stop `GIT_ASKPASS` or `core.askPass`: Git 2.56.1 and 2.34.8 both still start that program (tried), and it is usually a window. A credential helper can open one too | The background sets an askpass that fails | A window after a push is accepted | Not tested. I recommend `GIT_ASKPASS` and `SSH_ASKPASS` set to a program that fails, and `core.askPass` with them |
| 54 | §5.5, a fetched tree that fails the check "gets no ref"; the packet says "not kept". Its objects are in the store by then, and no redaction saw them | They stay until something prunes the store | They are removed before the command ends | No ref, never printed, `verify` and the store sound. The objects are not looked for |
| 55 | F8 has no entry for `verify --json` | | | The text form: the line with "signatures" has `pass`, `fail` or `not checked` |
| 56 | A5.6: a second `scrub` while a remote is unfinished. "`purge` again, and every `sync`" is said of purge | It finishes the remote, though nothing is new | Only `sync` does | Reading 1, `snapshots` `unchanged` and the remote `done` |
| 57 | A5.6: does a refused deletion write `remotes/<remote>/error`? | Yes, and the automatic sync stops for that remote | No, `purging/` says it | Not asserted |
| 58 | F8 `sync`: how an old deletion that still fails shows in the result | Any values of `fetched` and `published` | One new value | Status 2, and an `error` for the remote |

The packet names REQ-NFR-003 for the delay of a push. That one is about platforms; the 20 ms are REQ-NFR-004.

## Scenarios and tests

| Scenario | Tests (`deletion.rs`, from 9 on `reach.rs`) |
|---|---|
| 1 | `a_purged_session_is_gone_everywhere`, `the_tombstone_is_on_a_remote_before_the_transcript_goes` |
| 2 | `a_purged_session_cannot_come_back`, `a_clone_that_was_offline_does_not_bring_a_purged_session_back`, `a_purge_during_the_sync_of_another_clone_holds` |
| 3 | `a_deletion_that_a_remote_does_not_take_is_finished_later`, `a_remote_that_takes_the_tombstone_and_keeps_the_transcript_is_not_done`, `a_remote_that_fails_does_not_stop_the_deletion_at_the_others` |
| 4 | `a_deletion_needs_no_consent`, `a_dry_run_of_a_deletion_changes_nothing_and_asks_nobody` |
| 5 | `a_purge_takes_one_session_and_is_done_once`, `purge_and_scrub_refuse_what_names_no_session` |
| 6 | `a_value_that_was_found_later_is_removed_everywhere`, `a_transcript_that_cannot_be_obtained_is_removed_and_said`, `a_clone_without_the_transcript_can_scrub_it` |
| 7 | `a_scrub_removes_everywhere_and_sends_only_where_it_may`, `a_scrub_that_a_remote_does_not_take_is_finished_later` |
| 8 | `a_purged_session_cannot_be_scrubbed`, and the dry run of 4 |
| 9 | `a_transcript_is_fetched_when_it_is_asked_for`, `a_transcript_that_no_remote_gives_is_said_with_the_reason` |
| 10 | `what_was_fetched_to_be_read_is_never_sent_on` |
| 11 | `a_tree_that_does_not_match_the_ledger_is_refused`, `a_purge_reaches_a_transcript_that_was_fetched_to_be_read` |
| 12 | `a_published_commit_is_signed_when_it_must_be`, `nothing_is_published_when_signing_fails`, and `the_commit_of_a_deletion_is_signed_when_it_must_be` in `deletion.rs` |
| 13 | `verify_names_a_published_commit_that_is_not_signed`, `verify_looks_at_the_first_published_commit_too` |
| 14 | `a_push_is_followed_by_a_sync_in_the_background`, `a_push_does_not_wait_for_the_sync`, `a_push_never_fails_because_of_the_register` |
| 15 | `a_push_that_did_not_happen_publishes_nothing`, `a_refusal_is_not_tried_again_at_the_next_push`, `a_push_starts_nothing_unless_it_is_asked_to` |
| 16 | `a_background_sync_never_asks_for_a_password`, `a_background_sync_tells_ssh_not_to_ask` |
| 17 | `status_says_how_things_stand_with_each_remote` |
| 18 | `after_deletions_no_repository_has_a_trace_of_them` (in `deletion.rs`) |

The helpers are in `tests/e2e/src/removal.rs`. Two `scene_` tests try the signing key and the wait after a push with plain Git alone.

## Evidence

40 tests: 20 in `deletion.rs`, 20 in `reach.rs` (two of them `scene_`).

- **Against my stand-in** (a throwaway script outside the repository), on Git 2.56.1 and 2.34.8: all 40 pass. In `sharing.rs` 39 of 40 pass on both Gits; the other one is `status_shows_a_remembered_refusal`, described at the top. All 21 of `transport.rs` pass.
- **Planted faults**, Git 2.56.1 only: 42 faults, 48 runs of the test that each is for, and every run fails. Each of the 38 command tests has at least one. Eight runs passed at first. Six of those faults did nothing or were aimed at the wrong test, and I corrected them. Two showed weak tests, which I sharpened: a sync that does not wait for the push (the remote is now slow with the branch), and `register.origin.share` set by hand without a consent. Two more faults, for 38 and 40, fail as well.
- **With the binary of this copy** (`5bc796d`), on both Gits: the 38 command tests fail. 36 stop at "there is no command 'share'", one at "there is no command 'purge'", and the status test because `status --json` has no `remotes`. So these runs say nothing yet about the behaviour behind `share`. The two `scene_` tests and every earlier test of the package pass; the command tests of `sharing.rs` and `transport.rs` fail as before.
- `scripts/gate fast`: `RESULT: PASS`. It lints these tests and does not run them; `scripts/gate full` does, and is red until the commands exist.

**What the stand-in shows, and what not.** It shows that the tests can pass, that the demands do not contradict each other, and that the planted faults are seen. I wrote both from the same reading, so a wrong reading is in both. It passes most other commands on to the real binary.

## Not verified

- Remotes over http(s), real forges, OpenPGP and X.509 signatures: ssh stands for the mechanism.
- The 20 ms of REQ-NFR-004. The test holds the sync back at the remote and checks that the push returns before it; it measures no time.
- What a server keeps of a deleted object. The tests prune the bare remote themselves before they look for words.
- `push_to_the_end` waits through an inherited pipe. A background process that closes every inherited descriptor would escape it, and the tests that nothing was published would then look too early.
- `a_push_is_followed_by_a_sync_in_the_background` finds a sync that does not wait for the push only if that sync finishes looking within two seconds.

## Round 2

The tests follow DECISIONS D57 and the changed text of ARCHITECTURE §4, §5.5, §5.6 and FORMATS §8, read in the main repository. The sections above describe round 1.

### What changed

| Number | Test | What it demands now |
|---|---|---|
| 41 | `a_purged_session_is_gone_everywhere` | `here.bytes` is exactly the length of the transcript |
| 44 | new: `a_deletion_does_not_wait_for_a_signature` | `purge` and `scrub` with a signing program that fails: the content leaves the remote, the remote's ledger does not move, `not signed`, status 2, the note in `purging/`, `error` of the kind `unsigned`, no second try after a push. With a working key, `purge`, `scrub` or `sync` publishes the signed tombstone |
| 46 | `a_transcript_that_cannot_be_obtained_is_removed_and_said`; new: `a_scrub_that_could_not_look_everywhere_writes_nothing` | `removed` with status 0 when the remote answered. When a remote is away: status 2 with its name, and no ref changes here or on a remote. A remote that never had anything of the session is not asked |
| 47 | `a_clone_without_the_transcript_can_scrub_it` | Four cases. The remote took the new snapshot: this clone keeps nothing. Level `ledger`, never shared, or refused: it is kept here and a later `sync` can share it. The fetched content is never kept |
| 48 | `a_scrub_removes_everywhere_and_sends_only_where_it_may` | `private` and pending work: the tombstone alone goes. After consent the new entry follows |
| 49 | `log_lines` and all tests that wait for it | One line for each run, only a time, fixed words, numbers and IDs, and no remote's name. A good run is no `lastFailure` |
| 51 | new: `the_automatic_sync_signs_and_gives_up_after_one_failure` | As decided |
| 52 | `a_background_sync_never_asks_for_a_password`, `a_refusal_is_not_tried_again_at_the_next_push` | No `error`, `hasPushWaiting` true, `lastFailure` set, and the next push publishes. After a refusal the push still waits as well |
| 53 | new: `a_background_sync_opens_no_window_for_a_password` | `GIT_ASKPASS`, `SSH_ASKPASS` and `core.askPass`, each alone: the background never starts the program, a typed `sync` does. `GCM_INTERACTIVE=never` is seen by the credential helper |
| 54 | `a_tree_that_does_not_match_the_ledger_is_refused` | No object with the refused text is in the store, loose or packed |
| 57 | `a_deletion_that_a_remote_does_not_take_is_finished_later`, `a_scrub_that_a_remote_does_not_take_is_finished_later`; new: `a_refused_deletion_is_not_tried_again_at_every_push` | `error` of the kind `refused`; a push does not try again; `purge`, `scrub` and `sync` do |
| `sharing.rs` 1158 | `status_shows_a_remembered_refusal` | `error.at` is UTC text |

42, 43, 45, 50, 55, 56 and 58 stay as they were.

### Evidence

45 tests: 23 in `deletion.rs`, 22 in `reach.rs` (two of them `scene_`). The stand-in was changed to follow D57.

- **Against the stand-in**, on Git 2.56.1 and 2.34.8: `deletion.rs` 23 of 23, `reach.rs` 22 of 22, `sharing.rs` 40 of 40. After that run I changed one test, `a_scrub_that_could_not_look_everywhere_writes_nothing` (number 59 below), and ran only that one again, on both Gits: it passes.
- **Planted faults**, Git 2.56.1 only: 28 faults in 35 runs of the test that each is for. Every run fails, at the assertion that the fault is meant for. Each new or changed test has at least one. The faults of round 1 were not all run again.
- **With the binary of this copy** (`5bc796d`), on both Gits: all 83 command tests of the three files fail and the two `scene_` tests pass. In `deletion.rs` and `reach.rs` 41 stop at "there is no command 'share'", one at "there is no command 'purge'", and the status test because `status --json` has no `remotes`. So nothing is known yet about how the product behaves here.
- `transport.rs` and the earlier test files were not run in this round. Neither they nor the helpers that they use were changed.
- `scripts/gate fast`: `RESULT: PASS`. It lints these tests and does not run them.

### What D57 still leaves undecided

| # | Place | Readings | What the test takes |
|---|---|---|---|
| 59 | **§5.6 scrub, a clone without the content: one remote is away, and another one gave the transcript** | The sentence "when one of them did not answer, `scrub` writes nothing" has no exception, so nothing is written. Its reason (do not delete the only copy) does not apply here: a redacted replacement could be made, and the remote that is away be finished later, as when the transcript is here. Then a leak goes sooner from the remotes that answer | The sentence as it stands: nothing is written |
| 60 | FORMATS §6, `purging`: `last` is one of `refused`, `unreachable`, `kept moving` | §8 has two more results that keep a remote in the file: `not signed` and `unfit`. The table should have them | `last` is not asserted for these two |

### Not verified in round 2

- D57 number 3: another clone publishes the session again while the tombstone waits for a signature, and the unfinished deletion removes it again. No test makes that race.
- That the askpass program of the background is a certain one. The tests see only that the user's is not started.
- A credential helper or a key agent that opens a window of its own (D57 says that it cannot be stopped).

## Round 3

59 and 60 are decided (ARCHITECTURE §5.6 and FORMATS §6 at `6e74198`). Only `tests/e2e/tests/deletion.rs` changed; it has 24 tests now.

| Number | Test | What it demands now |
|---|---|---|
| 59 | new: `a_scrub_that_has_the_content_does_not_wait_for_a_remote_that_is_away` | A clone without the transcript, `origin` away, `other` gives it. The scrub is done here and on `other`, status 2 names `origin`, which stays in `purging` with `last` `unreachable`. `scrub` again or `sync` finishes it |
| 59 | `a_scrub_that_could_not_look_everywhere_writes_nothing` | Two cases are left: both remotes away; one answers without the content and the other is away. Nothing is written |
| 60 | `a_deletion_does_not_wait_for_a_signature` | `last` is `not signed` |
| 60 | `a_deletion_that_a_remote_does_not_take_is_finished_later` | No test of a deletion made `unfit` before. This one has it as a third reason now (`remote.origin.mirror`), with `last` `unfit`, finished by `purge` or `sync` |

`last` is read from the file in `purging/`: `status --json` has only the number of deletions that wait.

### Evidence

- **Stand-in**, Git 2.56.1 and 2.34.8: `deletion.rs` 24 of 24, `reach.rs` 22 of 22.
- **Planted faults**, Git 2.56.1 only: 4 faults in 5 runs, and every run fails. A remote that is away holds back a scrub that has the content; `sync` does not come back to `purging`; a scrub goes on although nobody who answered has the content; `last` is left out for `not signed` and for `unfit` (two tests).
- **With the binary of this copy** (`5bc796d`), on both Gits: all 24 fail, 23 at "there is no command 'share'" and one at "there is no command 'purge'".
- `scripts/gate fast`: `RESULT: PASS`. It lints these tests and does not run them.

### Undecided

| # | Place | Readings | What the test takes |
|---|---|---|---|
| 61 | §5.6 scrub, the case of 59: `other` took the new snapshot, so this clone drops it (47). When `origin` is finished later, the new transcript is no longer here to send | `origin` gets the tombstone and the entry, and has no transcript until a clone that has the new snapshot syncs with it. Or this clone keeps the new snapshot while a remote is left in `purging/`, and sends it then | Neither is asserted: only that the old content is gone and the tombstone is there |

## Round 4

61 is decided (ARCHITECTURE §5.6 at `439a8e9`). Only `a_scrub_that_has_the_content_does_not_wait_for_a_remote_that_is_away` in `deletion.rs` changed. It runs once with `scrub` again and once with `sync`:

- While `origin` is in `purging/`, this clone's store has the title, the prompt and the answer of the new snapshot, without the codeword and without the token. The same holds after one more try while `origin` is still away.
- After `origin` is finished, it holds the new snapshot under the same ID, redacted and otherwise whole. This clone has no ref of the session and no object with its text, loose or packed.

Evidence:

- **Stand-in**, Git 2.56.1 and 2.34.8: `deletion.rs` 24 of 24.
- **Planted faults**, Git 2.56.1 only, and every run fails: the snapshot is dropped at once; it is never dropped; `sync` fetches the session again after the drop and leaves its objects in the store (my stand-in did this by itself at first). `a_clone_without_the_transcript_can_scrub_it` still fails for its two faults, dropped too early and never dropped.
- The binary of this copy was not run again: it has no `share`, where this test stops.
- `scripts/gate fast`: `RESULT: PASS`. It lints these tests and does not run them.

Undecided:

| # | Place | Question | What the test takes |
|---|---|---|---|
| 62 | FORMATS §6, `purging` | A later run has to know that this clone holds the new snapshot only because of the scrub, or it either keeps it for good or drops the copy of a clone that had the transcript before. The file has no key for that. My stand-in writes one of its own | Only the behaviour; the file's keys are not compared as a whole |
