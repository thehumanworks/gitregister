# M4-6a-e2e-sharing: report

The list comes first, because the implementers need its answers. The tests and what was run stand after it.

## What the specification did not decide

"A5.5" is ARCHITECTURE §5.5, "F8" is FORMATS §8. **Bold** items can leave records behind or a user stuck and need a decision; the others only need one sentence in the specification. The numbers are the ones that the comments of the tests name ("list 7").

| # | Place | Reading 1 | Reading 2 | The test took |
|---|---|---|---|---|
| 1 | **A5.5 "What a push did": several push URLs.** "the remote is done only when every URL took it", and gitregister looks only at the fetch URL | A URL that refused gets the records at a later `sync`, once it accepts again | The fetch URL has them, so nothing is selected any more: the second URL never gets them, and the next `sync` says `nothing to send`, status 0, and removes the remembered refusal | Only the first run is tested (one URL has them, the other is named, status 2). What the next run does is open |
| 2 | **A5.5 steps 1 and 3 with a push URL that is another repository than the fetch URL** (a fork workflow: fetch from upstream, push to the fork) | Supported | After the first push the store trusts a ledger that the fetch URL never has: the second `sync` says `missing` and is stuck, and `--restore` pushes to the wrong place again | Not tested. My recommendation: refuse as unfit when no push URL is a fetch URL, or say that it is not supported |
| 3 | **A5.5 "Consent is for a destination" with step 3: the URL now names a new, empty repository** (the project moved) | `share` for the new URLs is a new start: `trusted` goes, and `sync` publishes everything | `trusted` stays, `sync` says `missing` after `share` as well, until `--accept` or `--restore` | The test changes the spelling of the URL (path to `file://`), so the repository is the same. The other case is open |
| 4 | **F8 `status`: no key for remotes.** A5.5 and REQ-QUERY-009 want the remembered refusal and what is unpublished for each remote | There will be a member for remotes | `lastFailure` is all there is | A test of its own: after a refusal, some string of `status --json` is `origin` and some string is `refused`. The state file (F6 `remote-error`) is tested apart |
| 5 | **A5.5 `--restore` where no consent stands** (never shared, `share <r> none`, URLs changed) | It pushes: the user asked for it by name | Nothing is sent without a consent (REQ-SYNC-001) | Reading 2: after `share origin none` a `sync --restore origin` leaves the remote empty |
| 6 | A5.5: when does `trusted` move? F6: "written after each merge and by `sync --accept`" | Also after a push, because the pushed commit is merged | Only after a fetch | Reading 1: a clone that only ever pushed reports a deleted ledger as `missing`, and `--restore` brings back the commit it pushed |
| 7 | A5.5 and F8: the level is raised in the configuration by hand | Nothing is sent (`share again`, `changed` = `level`) | The lower level goes on (F8: `level` is "the lower of the configuration's and the consent's") | Reading 1, status 2 |
| 8 | A5.5: the level is set in the configuration and there never was a consent | `not shared`, status 0 | `share again`, status 2 | Only that nothing is sent and the output names `share` |
| 9 | A5.5: `sync` or `fetch` without a name when no remote is enabled | Status 0, `remotes` empty, the text says that nothing is shared and names `share` | Status 2, "nothing to do" | Reading 1 for `sync`; `fetch` is not tested in that state |
| 10 | F8 `sync`: `published` when the fetch could not reach the remote | `not tried` ("the fetch did not finish") | `unreachable` | Either |
| 11 | F8 `sync`: `fetched` and `published` for an unfit remote. A5.5 says for the refspec that "fetching is safe and goes on", and nothing of the kind for a mirror or `ext::` | Refspec: fetched as usual, `published` = `unfit`; mirror and `ext::`: `unfit` in both | `unfit` in `fetched` for all, `published` = `not tried` | Refspec: `published` = `unfit`. Mirror and `ext::`: `unfit` in one of the two. Status 2 (the list of A5.5 for status 2 does not name unfit remotes). `unfit` wins over `share again` when a changed URL is an `ext::` one |
| 12 | §7.5 "with status 2 the document has an `error` member" against F8, where `error` is a key of each remote, and only for values of `fetched` | The document has `error` at the top as well | Only the remote has it, also for `refused`, `share again`, `unfit` | The document has `remotes`, and `error` stands at the top or in the remote |
| 13 | §7.5: where the text of a remote that was not done goes | Standard output, with the other remotes | Standard error | Either: tests search both |
| 14 | F8 `held`: which reason, when several fit. The SessionEntry of a session with one unpushed commit is `no shared link` and `pending work` at once | One item for each rule that fails | One item, with an order of the reasons | The link: `unpublished`. The entry or the snapshot: at least one item of the session; `pending work` is asserted only where the session also has a published link |
| 15 | F8 `held`: `what` for a held entry (`record`), its transcript (`snapshot`) or all of a private session (`session`) | One item each | One item `session` | Tests look at `why` and the session, never at `what` |
| 16 | F8 `held`: the shape of `session` | `{key, id}` as in `transcripts` | The key alone | Either: the key occurs in the item |
| 17 | F8 `held`: `count` for an unpublished link | One item for each link, `count` 1 | One item for the session, `count` = its commits | `count` is asserted only as 1 with one commit |
| 18 | F8 `changed` | A word | A list of words (two things can have changed) | Either |
| 19 | F8 `published` of a dry run with nothing to send | `nothing to send` | `not sent` | Not asserted |
| 20 | F8 `fetched` and `arrived` of a dry run, which merges nothing | What a real run would say | `unchanged` | Not asserted |
| 21 | F8 `records` after a refused push | What was sent: nothing | What was selected | Not asserted; the remote is looked at |
| 22 | A5.5 `--dry-run` "writes nothing", and `sync` "first drains" | The dry run drains (as every query) | It does not | The queue is empty in these tests |
| 23 | §4.1 names `import`, `link` and the drain as makers of the store | `fetch`, `share` and `sync` make it too | They end with status 2 without a store | `fetch origin` in a fresh clone works. `share` as the first command of a clone is not tested |
| 24 | A5.5: `share <r> <level>` again without `--commits`, when the key is set | The key stays and is shown | The key goes, the remote itself decides | Not tested |
| 25 | A5.5: does `sync <r>` set `register.<r>.fetch` as `fetch <r>` does | No | Yes | Not asserted |
| 26 | A5.5, REQ-SYNC-001: "all of them", with two `remote.<r>.url` | Git fetches only from the first, so `fetch` has one | `git remote get-url --all` prints both | One `url` and two `pushurl` in the tests |
| 27 | F6, F8: "without the part before `@`" | Only the user part of the authority (`git@host:x` prints `host:x`; a directory with an `@` stays) | Everything before the first `@` | Only that the password and the name are not printed, and that the host and the path are |
| 28 | A5.5 `share`: the sentences about readers have no fixed words | – | – | The output has "read" and "cannot"; the last line has `git register sync --dry-run <remote>` |
| 29 | A5.5 "Heads that are not in the code repository are skipped and counted" | – | – | F8 has no key for that number. Not asserted |
| 30 | §7.3: in a shallow clone "reachability-based selection reports what it could not read" | – | – | F8 `sync` has no key for it. The tests link the commit that the shallow clone has |
| 31 | A5.5: `--restore` with a ledger that is there, `--accept` with nothing replaced, both together, either with `--dry-run` | Refused | A plain `sync` | Only: both need a named remote (status 2) |
| 32 | The packet, scenario 10: "named once". A5.5 pushes a refused ref twice | The words of the remote stand once in the output | Once for each try | Reading 1 |
| 33 | The packet, scenario 18: Git asks a credential helper only for http(s) | – | – | A remote helper of the test (`login::<path>`), which asks `git credential fill` as `git-remote-https` does. A5.5 refuses `ext::` and `fd::` only, so this transport must work |
| 34 | A5.5 step 7 at the level `ledger`, on a remote that still holds a session ref from the time of `all` | "Removing is not sharing": a ref whose snapshot was replaced is deleted there too (`refs`: `deleted`) | Step 7 is for `all` only, and the old transcript stays | Reading 1. For the user it means that lowering the level removes the shared transcript as soon as the session grows |
| 35 | **A5.5 "Published commits": heads of the remote "that the code repository has"; REQ-SYNC-004: "reachable from the branches … that the remote advertises"** | A clone that has not fetched since a colleague pushed does not have the head of `main`. All its links count as `unpublished`, also those to commits that have been on `main` for months, until the user runs `git fetch` | The commit is reachable from what the remote advertises, so it goes; the clone cannot prove that from the heads alone | Either, as long as the link is sent or listed in `held`; after `git fetch` it must go. In a team this is the normal state. My recommendation: keep the rule, and let the output say that the remote has branches this clone has not fetched and that `git fetch` comes first (the "skipped and counted" heads of number 29) |

The packet itself, scenario 21: "`git push --mirror --dry-run` names no `refs/register` ref" cannot hold against `origin` once something is shared, because a mirror push deletes those refs (A5.5) and the dry run names them. The test runs it against an empty repository.

## The tests

Every scenario of the packet has a test. "Both Gits" (22) holds for every test in both files, through `with_each_git`.

| Scenario | Test |
|---|---|
| 1 | `nothing_is_sent_before_share` |
| 2 | `share_shows_every_url_and_records_the_choice`, `share_without_a_level_only_shows` |
| 3 | `a_level_decides_what_goes`, `a_transcript_goes_after_its_entry`, `over_a_path_a_level_says_what_goes` |
| 4 | `the_link_of_an_unpushed_commit_waits_for_the_push`, `a_session_with_unpushed_work_keeps_its_newer_transcript`, `what_the_remote_advertises_now_decides`, `a_commit_that_was_amended_away_is_neither_sent_nor_waited_for`, `a_clone_that_is_behind_says_what_waits_and_sends_it_after_a_fetch` |
| 5 | `a_dry_run_announces_exactly_what_is_sent` |
| 6 | `a_private_session_stays_until_it_is_allowed`, `a_session_of_mixed_scope_waits_for_allow` |
| 7 | `links_beside_the_code_and_transcripts_elsewhere` |
| 8 | `a_second_clone_reads_with_fetch_alone`, `a_remote_without_a_ledger_is_no_failure` |
| 9 | `a_clone_that_publishes_between_the_look_and_the_sync`, `two_clones_that_publish_at_once_both_succeed` |
| 10 | `a_refusal_is_said_once_remembered_and_tried_again_by_hand`, `status_shows_a_remembered_refusal`, `a_refused_transcript_leaves_its_entry` |
| 11 | `a_missing_ledger_is_reported_and_restored`, `a_missing_ledger_can_be_accepted`, `a_replaced_ledger_waits_for_accept`, `an_invalid_ledger_is_not_merged_and_does_not_stop_the_others` |
| 12 | `a_changed_url_needs_share_again`, `a_level_in_the_configuration_cannot_replace_share` |
| 13 | `share_none_stops_and_removes_nothing` |
| 14 | `a_clone_that_was_offline_merges_later` |
| 15 | `a_second_push_url_gets_the_records_too`, `a_push_url_that_refuses_is_named_and_the_other_has_the_records` |
| 16 | `share_refuses_a_remote_that_cannot_be_made_safe`, `sync_refuses_a_remote_that_became_unfit` |
| 17 | `no_hook_of_the_code_repository_runs` |
| 18 | `a_url_rewrite_and_a_credential_helper_of_the_repository_are_used`, `the_ssh_command_of_the_repository_is_used` |
| 19 | `a_shallow_clone_reads_and_shares`, `a_partial_clone_reads_and_shares` |
| 20 | `over_ssh_a_level_says_what_goes`, `over_ssh_a_second_clone_reads` |
| 21 | `after_sharing_plain_git_knows_nothing_of_it`; besides, every run of a command in every test compares the whole code repository before and after (`scene::quiet`) |
| Not in the packet's list, from its requirements | `share_and_sync_refuse_what_they_do_not_know`, `shared_records_hold_no_free_text`, `only_fetch_and_sync_connect`, `a_withdrawal_reaches_the_other_clone`, `each_remote_has_a_place_of_its_own_in_the_store`, `a_ledger_that_was_fetched_by_hand_does_no_harm`, `a_remote_that_is_away_does_not_stop_the_others`, `a_large_session_in_a_sha256_repository_with_an_unusual_path` |

The five tests `scene_…` in `transport.rs` run plain Git only and show that the remotes, the stand-in for ssh, the transport with a login, the refusing and the delaying remote and the two incomplete clones are what the tests take them for (acceptance 2).

## What was run

- `cargo test -p e2e` with today's binary, on Git 2.56.1 and, where a test has the switch, 2.34.8: the 50 tests of the commands fail, each with "the command is missing" and nothing else. The 5 `scene_` tests and every earlier test of the package pass.
- The tests against a throwaway stand-in for `share`, `fetch` and `sync` (a script outside the repository, written from the same specification, every other command being the real binary). All 55 tests have passed with it on both Gits, though never all in one run:
  - In the first run on both Gits `a_dry_run_announces_exactly_what_is_sent` failed because the script listed `held` in a random order. It passed after the script sorted.
  - In the last run `two_clones_that_publish_at_once_both_succeed` failed because a plain `git init` of the harness (2.34.8, SHA-256) did not end within 120 s, at a machine load of about 40. It did not happen again in 5 repeats, and I did not find the cause.
- Eleven faults planted in the stand-in, one at a time (password shown, hooks left on, no `--no-filter`, URLs not compared, a missing ledger taken for empty, remote-tracking refs trusted, `private` ignored, reachability ignored, pending work ignored, transcripts sent at `ledger`, transcript before its entry): each makes its test fail at the assertion meant for it.

What the stand-in shows is that the tests can be met and agree with one another. It is my reading of the specification, so it says nothing about whether that reading is right.
