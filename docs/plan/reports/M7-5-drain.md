PACKET: M7-5-drain
STATUS: partial
REQS: REQ-CAPTURE-001, REQ-CAPTURE-004, REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-LINK-005, REQ-LINK-008, REQ-LINEAGE-001, REQ-PRIV-002, REQ-PRIV-004, REQ-NFR-004, REQ-NFR-006, REQ-NFR-007, REQ-NFR-008

## What changed

- The Antigravity hook publishes a repository's workspaces together. A drain cannot observe the first half of that publication. Core checks and folds the whole group and withholds a session whose state cannot represent it.
- The queue can follow a silent session across a wait. The last decision can remember even a file that was too short to replace a previous capture. A marker without a session ID can now get the later evidence without another hook.
- Counts and decisions get room before unreached notes. The command that shows waiting events now accounts for every push marker, including several for one remote. Git's reflog output is reduced while it is coming in. The process dispatch is shared with the work on blame.
- New regression tests cover the limit on temporary origins, failure to write session state, naming a replacement, large sets of notes, and the limits of file comparisons. No existing property had its case count, assumptions or assertions reduced.

## Evidence

- gate: pending the integrated build. The focused checks below cover the two models, real Rust subsets, synthetic Git and the command line of a build before the watch change.
- tests added: see the table and the two model mappings in verification/models/README.md. The affected Rust packages are register-core, register-host and the CLI.
- mutation check: the original whole-output reflog reader failed both new assertions. The streaming reader passed both. The original tried state reader lacked the removal operation. The implementation passed 13 focused tests, including all 64 lengths of a watch list, malformed rows, loss of room, retry-count survival, exact stamping and version handling. The first event run found that null is refused by canonical decoding before a field is checked. The test checks that exact error and separately the wrong type. After correction 23 event tests passed, including 5,000 generated workspace groups.
- verification (V packets): before implementing either protocol change, ran `TLA_WORKERS=1 scripts/qa/tla.sh one verification/models/drain/Workspaces.tla Workspaces.cfg` and the same command for Watching. The final Workspaces run generated 383 states, 215 distinct, depth 13. Watching generated 8,711 states, 4,226 distinct, depth 23. No errors. Six Workspaces controls and eight Watching controls failed as intended. The headers record each change and its first failing state. Neither result is a claim about arbitrary network filesystems or unbounded histories.

### Disposition

| Item | Decision and evidence |
| --- | --- |
| 14 | D89 and M3-24. Import invalidates decisions before the capture cache can hide the news. The new invalidation drops watches too. See `what_an_import_captures_is_told_to_the_commits_that_wait`, `an_import_that_ends_anywhere_hides_no_news` and `without_locks_an_import_writes_no_state`. |
| 26 | Keep the documented §5.4 exception. An old pair restored after a squash cannot establish who made an already settled temporary commit. Reopening on the pair alone would fabricate that evidence. The separate 64-case generator `a_pair_put_back_after_a_squash_needs_its_origin` varies both successors, origin and ordering after three failures. It compares a real commit, the temporary one, and explicit recovery. Keep the original 10,000-case bound. A person can record the link or use `resolve --from` where evidence survives. |
| 27 | D107, Workspaces. The only file for the repository contains every directory of that call. See `the_directories_of_a_hook_are_one_event`, `one_file_is_enough_to_check_every_workspace`, `more_workspaces_than_the_state_holds_block_capture`, `a_large_group_is_never_split_and_its_neighbour_still_gets_a_file` and `one_repository_can_refuse_a_group_without_stopping_the_next`. |
| 29, 69 | M3-22 and D85. Exclusive temporaries and a drain's private directory keep simultaneous publications separate. Repair retires abandoned temporaries outside the store after an hour. See `two_hooks_and_two_pauses_at_once_lose_no_write` and `repair_removes_old_temporaries_of_drains_and_hooks`. |
| 30, 31 | Keep §5.1's minute. A prior observation can be stale after a commit is brought back and immediately amended again. A delayed first look at a pair with no waiting event can miss its successor. Starting a new minute on every look can retain unreachable commits indefinitely. See `a_commit_that_nothing_reaches_stays_for_a_minute`, `an_old_pair_stays_while_its_new_commit_is_noted`, `an_old_pair_stays_while_a_rewrite_leads_on_from_it` and `when_the_pair_comes_does_not_matter` for the covered cases. |
| 32, 33 | `a_rewrite_ends_the_minute_of_its_old_commit` checks replacement. `new_waiters_take_their_places_before_new_notes` fills counts, waiting names and notes in the same round and checks re-reading. Cost comments cite REQ-NFR-004. |
| 41, 42, 48 | See the command traces and Watching below. `a_commit_waits_for_a_transcript_that_is_only_begun`, `a_decision_remembers_even_an_empty_file` and `a_silent_session_can_wake_a_commit_that_did_not_name_it` cover the three waits. |
| 43 | Keep the transcript boundary in §5.2. A session that reaches past the commit has spoken. An individual call may have no matching result at all. Waiting for every outstanding call could delay even later independent operations by a day. A concurrent result can still contradict words counted earlier. `the_words_of_a_call_wait_for_the_rest_of_its_own_transcript` distinguishes the same second and a later entry. |
| 59 | See the memory and scheduling limits below. No new cap on a single decision. |
| 60 | `waiting.pushEvents` counts files. The list of remotes still deduplicates names. The text breakdown mentions pushes when relevant. `status_counts_every_push_even_when_the_remotes_repeat` and `a_directory_with_too_many_events_is_a_lower_bound` cover real markers and a partial listing. A matching successful sync that saw the push finish clears it. One without a process waits until older than one hour. |
| 76 | `Host::reflog_actions` leaves the Git argument list and the raw 256 MiB cap in force. The real reader keeps the action through the first colon and space boundary and skips the rest of the subject until newline. A custom action without this boundary must remain intact. See `only_the_part_after_the_first_colon_and_space_goes` and `the_subject_counts_toward_the_limit_and_takes_no_space_of_its_own`. |
| 78, 79 | M3-21 gives the first new decision room and carries evidence up a family. See `no_event_is_held_up`, `a_session_that_each_turn_finds_again_gets_its_room`, `a_session_that_a_commit_captured_is_news_for_the_commits_before`, `a_sub_session_is_news_also_when_its_main_session_works_elsewhere` and `no_link_is_overlooked`. |
| 86, 87, 90 | M3-21 and D104. An earlier failure, a fault that passes and another drain's decisions are covered by `a_commit_is_not_decided_without_what_failed_in_an_earlier_turn`, `what_was_only_kept_is_looked_at_in_the_next_turn`, `what_a_killed_drain_noted_is_news_for_a_commit_without_a_marker`, `a_rewrite_follows_its_commit_when_another_drain_worked_between_two_turns` and `a_rewrite_does_not_wait_for_a_commit_that_a_killed_drain_decided`. |
| 94, 99 | D85, D87, D89 and D94. The unsupported-lock drain gives way, repair waits up to ten seconds, removal cannot report completion before exclusive repair, and import writes no capture cache. See `a_drain_that_was_taken_over_replaces_nothing` and `a_repair_waits_for_the_first_drain_before_putting_events_back`. The filesystem and purge limits below still apply. |
| 101 | D88. The cheap look assumes a decided commit can still be waiting. The round determines which sessions are open. Corrected the comment. A failed event is visible in status. Restoring events does not reconstruct every settled decision. After repair, scan can find missing links. Precharging a try would turn interruption alone into a failure. A suspended owner can hold a lock until resumed. The large safety runs of the earlier Drain model were not proofs of liveness. |
| 128 | D104. `an_unwritten_session_that_could_not_be_read_still_counts_for_a_later_commit` requires the event to stay without charging a try. A later markerless commit must wait too, then get its file link after both faults pass. |
| 129 | `View::learn_all` asks about the deduplicated set of unknown session IDs, including stored children whose files have disappeared. A child's ledger entry says who started it, so querying only named parents would miss it. M3-21 partitions the questions and isolates damaged answers. See `all_are_asked_about_however_many_there_are` and `a_damaged_one_hides_only_itself` in drain/pieces. A decided wait without news bypasses this work. The earlier audit measured about 70 ms CPU per 1,000 sessions in the detached drain. M7-1 owns the integrated timing. |

### One publication per repository

For a single directory the session event stays at version 1. A group for Antigravity uses version 2, `cwd` first and another one to seven absolute paths under `also`, in strict byte order. Version 1 readers leave a version 2 event for a compatible reader. The limit of eight distinct absolute paths is global. Repeated paths do not use another place. A ninth distinct path leaves no event for the call and a generic diagnostic. Unresolvable paths within the bound make known groups outside as before. Encoding beyond 65,536 bytes or failure to publish a particular group omits that whole group. Other known repositories remain independent. A folded set that overflows the 64-directory state limit blocks capture and implicit evidence. No action withdraws a snapshot from an earlier independent call. The in-memory hook tests parse the one published event and check its timestamp, all three sorted directories, preservation of occupied names and one drain dispatch. The deletion test still requires zero register recreation.

### Watching a decision

A known `tried` with observations uses version 2. Without observations it has the original version 1 bytes. In a version 2 file `watch` has one to 64 rows `[event, session-id, [state-hash, files-hash]]`, ordered strictly by the first two fields. A row is for a decided event. The session ID and tags are 64 lowercase hex digits each. The state tag is SHA-256 of the canonical bytes of `state/sessions/<id>`. The file tag is SHA-256 of the concatenation, in UTF-8 path byte order, of the path bytes, one zero byte, size in bytes as an unsigned 64-bit big-endian integer and modification time in nanoseconds since 1970-01-01 UTC in the same encoding. It holds no raw path, native key or content. A row including its comma costs 246 bytes. Counts, decided names and unreached notes take precedence within 1 MiB.

A held-lock decision saves observations only for considered silent Codex or Claude Code sessions with usable state and an observed file set. It can record a file that is only begun. A previously considered decision that still waits can keep its row. The pre-lock hint reads known matching state and file metadata. It adds no transcript reads, Git processes or new candidates. Every actual decision still applies the ordinary worktree, purge, exclusion, pause and relationship rules. A changed tag can only prompt another decision. The explicit marker comparison remains for an absent or invalid row, changed state, unknown format, symlink, metadata failure, lack of room or a filesystem without locks. Otherwise the next event or end of the day remains the fallback. No content comparison can be inferred from metadata that stayed the same.

Import invalidates decisions before publishing the cache. A locked purge invalidates every decision watching the session. A switch to a filesystem without locks can leave local IDs and hashes until the next successful rewrite by a drain. The pre-lock check can see these hints before it knows about the switch. Under unsupported locks the drain uses the marker fallback and discards watches on rewrite. A removal there must not rewrite shared counts beside another drain. An unreadable or newer file stays intact. See `a_watch_cannot_open_a_session_or_override_a_pause`, `a_purge_removes_the_observations_of_its_session`, `forgetting_a_watch_keeps_unrelated_failures` and `sixty_four_observations_neither_disclose_paths_nor_displace_counts`.

### Focused command traces

The pre-watch CLI ran `init --no-agents` and `drain` against disposable local repositories and synthetic Codex files. The test placed a logging wrapper before each pinned Git on PATH. Both versions made two common discovery calls per CLI invocation, `version` and `rev-parse`. These are outside the drain function that the CLI fixtures count.

| Pre-watch invocation including discovery | Git 2.56.1 calls | Git 2.34.8 calls |
| --- | ---: | ---: |
| First plain commit | 8 | 9 |
| First commit with a Start event and an empty transcript | 8 | 9 |
| Each of four idle drains for that wait | 2 | 2 |
| Each of four drains after an earlier capture and truncation to zero | 10 | 12 |
| Growth after an earlier marker and a later marker without an ID | 2, commit still waiting | 2, commit still waiting |

For item 41 the first two commands had identical Git command sequences on each version. Beyond discovery they read configuration, looked up the ledger and session refs, checked objects and used rev-list and diff-tree. The older Git checked partial-clone configuration as well. There is no extra set of eleven in this current trace. The earlier audit recorded totals without its command-by-command trace. It is not possible to identify the exact eleven historical processes from that record. The repeated cost in item 42 does reproduce, including a read of the ledger format and batched metadata. This is the reason to compare the last files considered.

### Integrated trial after D108

Repeating the same synthetic Codex cases with `dd33fbf` gave the following
calls, including the two for discovery. Each idle row ran four times. The
counts held on all four. Growth changed only the file size. Its modification
time was put back to the same value on every write.

| Invocation | Git 2.56.1 | Git 2.34.8 | Queue after |
| --- | ---: | ---: | --- |
| Start and an empty file, first drain | 8 | 9 | Waiting, one watch |
| Idle after that start | 2 | 2 | Waiting |
| Growth after that start | 8 | 9 | Empty |
| Idle after an earlier capture and truncation to zero | 2 | 2 | Waiting, one watch |
| Growth after truncation | 18 | 20 | Empty |
| Idle after an earlier marker and a later one with no ID | 2 | 2 | Waiting, one watch |
| Growth after that later marker | 12 | 14 | Empty |

For item 42 the four idle invocations following truncation therefore
cost eight Git processes in total on each Git. Before D108 they cost 40
and 48. For item 48 the later commit now leaves the queue on growth.
One control had an empty file, a marker naming a session, no start
event and no usable session state. Both builds left the commit waiting
when the file grew. There is no observation for that case. The ordinary
event and time fallbacks still apply.

For item 76 both Git versions wrote 3,145,788 bytes for the synthetic reflog with a 3 MiB subject. A direct pinned Rust probe on the production reader retained 60 bytes in a buffer of capacity 64. An isolated `rustc --test` run passed both tests.

## Not done / known gaps

An individual decision must be able to read all its required transcripts. The ordinary round allowance is not a bound on their combined size. Two 40 MiB files can account for 168 MB including the redacted copies. A hard cap would require deciding what evidence a link can omit or changing the ordering of storage and links. With configured secrets the cache does not survive the turn. Configuration can have changed while a process waited for the lock.

The M3-21 report's extra runs of `a_drain_in_turns_leaves_what_one_drain_leaves` distinguish four seeds beyond its 3,000 cases. In 62185 and 109063 the commit and its rewrite fail together in one drain but are tried separately across turns. In 177033 the reverse happens with two waiting rewrites. In 45264 a circular rewrite can label the copied origin differently after a turn forgets a finished pair. The earlier M3-20 observation at 4948 concerned a previously failed event. These are separate from the ordinary suite. The original property stays intact.

I ran each of these five seeds against the shared pre-watch build of register-core. A standalone pinned `rustc --edition 2024 -C panic=abort` entry point selected the seed in a scratch copy of the support loop. It kept the original generators, sizes, predicates and assertions. Seed 4948 passes. Seed 45264 still fails `world.links().iter().all(|link| links.contains(link))`. Seeds 62185, 109063 and 177033 still fail `one.iter().all(|(name, now)| turns.get(name) == Some(now))`. This confirms limits of the expanded property. The same probe passed all 64 generated temporary-origin cases in item 26 and the new paired-fault regression of item 128.

Exclusive publication assumes consistent lock support, atomic rename from a directory and visibility of listings. Mixed lock support on different machines and network filesystem behavior are unverified. A turn older than an hour can be repeated. Perpetual simultaneous starts or clocks more than an hour apart can prevent progress until somebody runs alone. No D41 hybrid writer is added for an unreleased format. D87 explicitly keeps a local working-state file if an open agent reports after purge. The tombstone still forbids using its transcript. A lost state write and a simultaneous unreadable transcript can delay evidence under D88.

### Additional probe on 968ac68

The [M3-25 follow-up](M3-25-real-source.md) resolves the origin discrepancy below and checks the retry costs against actual attempts.

The fresh register-core library was written at 17:58:58 UTC. I built a standalone observer with pinned rustc against it, leaving the generators, sizes and assertions intact. A read-only round callback recorded the queued names, counts and links. I compared the ledger's actual commit/session pairs and direct link kinds, evidence and times. The existing `World::links()` text does not include the commit or the origin.

| Seed and size | One continuous lock | A turn after every round |
| --- | --- | --- |
| 4948, 29 | Pass | Pass |
| 45264, 25 | Six rewritten records, including B1 as the amend origin on A0 for codex:three | Eight rewritten records. B1 is omitted. Three A2 rebase origins on A0 are added for claude-code:one, its child and codex:three |
| 62185, 26 | Event 24 has one failure | Event 24 has none |
| 109063, 24 | Event 21 has one failure | Event 21 has none |
| 177033, 34 | Events 16 and 31 have one and zero failures | Events 16 and 31 have two and one failures |

For every seed both schedules agree on snapshot sets, set-aside names, queue contents, actual commit/session pairs and all direct links. On clones of each outcome I restored store and session-state writes and ran one more ordinary drain. Those equalities still held. The noted differences persisted. This extra turn did not remove unrelated faults. Counts can therefore differ going into a future third try.

In 45264 the first event is a rebase with pairs B1→B1 and A2→A2. It leaves in the first round. Events 3, 15 and 24 include the cycle A2→B1→A0→A2. B1 is absent and there is no reflog. The in-memory replacement set knows in round two that the first pair named B1 as a real origin. A new turn loses it. The difference in the ledger's origins is real. The single successful rebase in the original Squash model does not cover this case.

## Needs a decision

Resolve the cyclic origin difference and confirm the treatment of held versus attempted rewrites before calling the expanded properties complete.

## Out-of-scope observations

None.

GATE-BLOCKED: waiting for the shared build and integrated run.
