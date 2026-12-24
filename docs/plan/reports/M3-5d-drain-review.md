PACKET: M3-5d-drain-review
STATUS: done
REQS: REQ-CAPTURE-001, REQ-CAPTURE-002, REQ-CAPTURE-005, REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-CAPTURE-010, REQ-LINK-005, REQ-LINK-008, REQ-PRIV-004, REQ-QUERY-006, REQ-STORE-007, REQ-NFR-004, REQ-NFR-007, REQ-NFR-008

Round 1 was made in the copy `.work/m35c`, on dev `1cec45e`; round 2 is in the next section. All points 2 to 24 are in it (8 was done in M3-5c, 24 is an answer in this report). The four black-box tests of M3-8a that failed now pass; all 46 pass. I did not have to change FORMATS for any point; five questions stand under "Needs a decision".

## Round 2

Copy: `/Users/tomas/experiments/gitregister/.work/accept-stack4`, uncommitted. Round 1 is what is staged there; round 2 is what is not. Everything after this section is the report of round 1, with its numbers of then; I changed it only where a decision was taken since.

### A. One tree

1. **`verify` and a newer `captured`.** `core/src/verify/state.rs` uses the drain's rule now: known, newer or damaged. `repair` counts a newer one and leaves it, and removes a damaged one, as it does with the other caches; `verify` itself does not look at `captured/`. Test: `a_file_of_a_capture_is_judged_in_the_same_way`. `cli/src/repair/events.rs` also got a line for my `Stopped::Format` (`repair::a_ledger_whose_format_is_not_known_lets_the_events_wait`).
2. **`state/drains/`.** `drain::announced` is the only reader of the names, and `Announced::is_running` the only rule: the time in the name is at most one hour away. `repair`, `status` and the drain use both. **This changes what M2-6's `repair` does:** without `--nothing-running` it now removes notes older than an hour, as the next drain would; before, it called them running, with an age from the modification time. While a note is fresh it says: "1 drain that state/drains says is running, for 5 min; one that was killed keeps others from working for an hour; when no other gitregister or Git command is at work in this repository, run 'gitregister repair --nothing-running'", and ends with status 2. With the flag all go. Tests: `repair::the_notes_of_drains_go_when_nothing_is_running` (rewritten; it also compares `status --json`), unit `drain::announce::tests::too_many_files_are_no_reason_to_work`, `a_strange_file_counts_by_its_time`.
3. **Tests of other packets that I changed:**
   - `cli/tests/cli/repair.rs` (M2-6): four tests had their transcripts outside the agents' folders, which point 2 of round 1 refuses. They are inside now; the assertions are the same.
   - `tests/e2e/tests/hooks.rs` (M3-8a), with your permission, for D44: `a_hooks_path_with_added_lines_runs_as_before` first runs a plain `uninstall` and checks that every file of the directory is as it was and that the output names the directory. Then it runs `uninstall --shared-hooks`, with the old expectation.

I found no bug in M2-6, M2-8 or M3-6c.

### B. Decisions

1. **`captured.parts`.** An unchanged thread of several files is known without reading one. Order: the file that was given first, then the others as they are joined, then copies that added nothing. A file whose time says nothing (changed less than two seconds before it was read, or behind a link) is read again. Tests: `drain::parts::an_unchanged_thread_is_not_read` (one, two and three files: no read, and the same number of Git commands), `the_files_of_a_thread_stand_as_they_are_joined`, `a_file_whose_time_says_nothing_is_read_again`, unit `drain::files::tests::the_files_stand_as_they_are_joined`; core `capture/state.rs` and `the_state_names_every_file_of_a_thread`.
2. **A named session without events.** `cli/src/drain/news.rs` (new) asks for size and time of its files and gives the session as news when they changed. While nothing changed, a drain runs no Git command, takes no lock and reads no transcript. Tests: `drain::named::a_session_without_events_is_followed_by_its_file` (both agents), `a_thread_without_events_is_followed_into_its_next_file`, `a_file_that_says_nothing_is_no_news`, `only_a_silent_session_is_asked_for_news`; core `a_session_without_events_is_captured_when_its_file_changed`, `a_session_with_events_is_not_asked_about`, `a_session_is_silent_while_it_only_began`. By hand with the real program after `init --no-agents`: the event waits right after the commit; when the transcript has grown, the next command that drains gives the link `tool-commit` and the queue is empty.
   - *Bound:* the sessions that waiting commits name, at most one for each agent and commit, each asked once before the lock is taken and once in each round of the drain; the queue keeps at most 10,001 commits. Each costs two small state files and the size and time of each transcript file; for Codex also a listing of the day directories.
   - *Wider than the words of 5.2:* the state file does not say whether a session's `start` came from a marker or from the agent. So a session whose agent has so far only said `start` is asked too. It costs the same look, and one capture when the file changed.
   - A session whose file was not found at the first decision is not looked for again until the day ends, as D42 says.
3. `tool-commit` in the same second: nothing done (M3-10).
4. **`status --json` has `drain`**, before `lastFailure`. Tests: `cli/tests/cli/status.rs` (whole document), `drain::unlocked::status_tells_of_a_drain_that_seems_to_run`. There is no example file of `status`.
5. **Order of writes:** I compared the code with 5.1 step 3, and it is that order: store, `state/sessions/`, `state/tried`, then `state/captured/` and `state/facts/`, then the events.
6. Nothing to change.
7. The three gaps stay under "Not done / known gaps".

### C. Help

`show`, `sessions` and `transcript` now say that they first record what the hooks have queued, and wait a moment for that when another gitregister command is at work. `status` keeps "takes no lock", which is true. Test: `drain::readers::the_help_says_whether_a_command_takes_the_lock` compares the help of each with what it does.

### Evidence of round 2

- gate: `RESULT: PASS` (`scripts/gate fast` on the final code, load 37 to 54). The run before it failed in one test, `cost::k4_replacement_takes_one_pass_after_sorting` of the kernel, at a load of about 75. That is a time test that QA-1 mended on dev after this copy's base; here it passed three times in a row alone, at a load of 83 to 91.
- end-to-end: `cargo test -p e2e` on the final code: 219 pass, 0 fail (load 44 to 62). `attribution` and `hooks` of M3-8a: 21 + 25 = 46 pass.
- mutation check, in a copy of the tree:
  - `core`, `cargo mutants` on the lines of round 2: 43 mutants, 29 caught, 14 do not compile, 0 missed.
  - `cli`, 38 breaks by hand: 37 caught, 1 alive. Eight had survived a first run with too few tests; I added `a_file_whose_time_says_nothing_is_read_again`, `the_files_stand_as_they_are_joined`, `only_a_silent_session_is_asked_for_news`, `a_thread_without_events_is_followed_into_its_next_file` and a case in `a_drain_gives_way_to_a_young_one`, and they catch those. Alive: in `repair/drains.rs`, that a note which is gone when it is to be removed is no failure. No test machine here can make a file go between the listing and the removal.

### Needs a decision (round 2)

1. **`doctor` and a drain that seems to run.** D41 says that `status` and `doctor` show it; `doctor` (M3-6c) does not. `drain::running` is ready for it. I recommend a small addition to a later packet of `doctor`.
2. **FORMATS 8, `status`:** "elsewhere `status` waits for the drain" is not what `status` does: it neither drains nor waits. I recommend to change the words.
3. **The words of 5.2** could say "a session whose agent has told nothing but that it began" instead of "never had an event of its own", which the state file cannot tell. The other way is a new key in `state/sessions/`. I recommend the words.

Nix sees `crates/cli/src/drain/news.rs` only after `git add`, besides the files that round 1 names.

## What changed (round 1)

By point. Paths are below `crates/`.

- **2, folders.** `cli/src/drain/folders.rs` (new) resolves every link and compares with the agent's folders, for the environment's directory and for the default one. It is asked before the first byte is read: for the event's file, each part of a thread, each sub-session and a file found by a marker. A path outside is set aside at once (log kind `outside`). The adapters and `docs/research/agent-hooks.md` name only `sessions/` for Codex; the packet names `archived_sessions/` too, and I took both. `adapters/src/home.rs` makes the list public.
- **4, drains without locks.** `cli/src/drain/announce.rs` (new), as D41 says. `status` has a line "a drain seems to have been running for ..."; `status --json` has it since round 2.
- **5, the session tree's format.** `Store::have_snapshots` also reads each tree's `format`, in its two commands for all sessions together.
- **6, Codex threads of several files.** `cli/src/drain/files.rs` (new) and `places.rs` find, order and join the parts. The size limit is for the whole. A refusal has the log kind `parts`.
- **7, newer `captured`.** `Captured::parse` tells newer from damaged; the drain and `import` leave a newer one alone.
- **9, 21, the queue.** `cli/src/drain/queue.rs` goes through the whole directory in pieces and keeps the oldest 10,001 events of sessions, as many commits, and what waits. While events of sessions are left over, no commit is settled. Names that are not text are counted and moved to `failed/`.
- **11, memory.** One transcript of a family is taken in any case, the rest when there is room; the parent's event stays until all are captured.
- **13, 14, 23, named sessions.** `cli/src/drain/search.rs` (new) looks in the likely places, then in every directory of the agent's folders, the newest day first, with a bound of 50,000 directory entries for each session. If nothing is found the commit waits (D42). An excluded session gets no link, also from a marker.
- **15.** `cli/src/code.rs::can_fetch` is the one place.
- **16, 17, 19, 22.** One classification decides whether a session is tried again and whether its commits wait, missing files included. A listing that failed or is too long is not an empty one. A ledger format that could not be read stops the drain without counting a try. A failure that will be tried again sets `queueNotRead`.
- **18, pause.** The drain looks for `state/paused` before each capture; a commit that needs a capture held back waits. `pause` waits up to 10 s for `lock`, or for the announcements where there are no locks.
- **20, the order of writes.** Now: store, `state/sessions/`, `state/tried`, then `state/captured/` and `state/facts/`, then the events. The crash test found that `tried` before the events is not enough: with `captured/` on disk and `tried` not, the next drain saw an unchanged session, and the commit had no news.
- `cli/tests/cli/install/drained.rs`: the strong assertion is back. I also changed that file's helper `World::stop`: its transcript now ends one second after now, because a commit waits for a transcript that stops before it.
- The tests' fixture has a home with the agents' folders, because a transcript anywhere else is now refused. The test `a_commit_opens_no_transcript_while_capture_is_paused` became `a_commit_waits_while_capture_is_paused`: point 18 changed what is right.

Nix sees these new files only after `git add`: `crates/cli/src/drain/{announce,files,folders,search}.rs`, `crates/cli/tests/cli/drain/{named,outside,parts,unlocked,withheld}.rs`, `crates/core/tests/drain/named.rs`. Your patch m38a-r1 is applied in the copy unchanged (`tests/e2e/**` and `docs/plan/reports/M3-8a-e2e-attribution.md`), so it is part of the diff.

**For `repair --nothing-running` (M2-6):** it removes every file in `state/drains/`. Names are `<20 digits>-<16 lower-case hex digits>`, the digits being nanoseconds since 1970. A file counts as a running drain when the time in its name is at most one hour from now, before or after; one whose name does not begin with a number and `-` counts by its modification time. Older ones go with the next drain that has no locks. The files are empty.

**For `doctor` (M3-6c's agent, so not done here):** `drain::running(machine, &layout) -> Result<Option<u64>, HostError>` gives for how many nanoseconds the drain has run that began last and seems to run still.

## Evidence (round 1)

- gate: `RESULT: PASS` (`scripts/gate fast` on the final code; load average 28 to 55, much of it not mine)
- end-to-end: `cargo test -p e2e`: 176 pass, 0 fail, on the final code
- `attribution` and `hooks` (M3-8a), debug build: 21 + 25 = 46 pass, 0 fail.
- `what_the_hooks_queue_is_done_in_the_background`: 20 runs in a row pass (load 42 to 57).
- Tests fail before the fix: I ran 47 of the new and changed tests against the code of `1cec45e` in a copy. 29 fail, each for the reason it was written for, among them `drain::outside::a_transcript_outside_the_folders_is_not_read` and `drain::withheld::an_event_stays_until_it_is_noted_what_it_was_news_for`. The 18 others pass there: guards such as `with_locks_nothing_is_announced`, and cases that were right already. The tests that I added later, for the mutation check, are checked by it and were not run against the old code.
- Git commands of an unchanged drain: **10** for 1, 10 and 200 sessions, each with a sub-agent (`drain::counted::unchanged_transcripts_cost_a_fixed_number_of_commands`).
- Privacy: announcements are empty files; the log has the kind and the hashed session ID as before, and no path.

| Point | Tests (cli unless said) |
|---|---|
| 2 | `drain::outside::*` (6), `drain::named::a_named_session_outside_the_folders_is_not_read`, unit `drain::folders::tests::a_file_is_in_a_folder_by_its_real_place`, `drain::search::tests::a_file_outside_the_folders_is_not_read`; core `a_transcript_outside_its_folders_is_set_aside` |
| 4 | `drain::unlocked::*` (6, the review's interleaving among them), unit `drain::announce::tests::*` (2) |
| 5 | `drain::refused::an_unchanged_session_of_a_newer_version_is_left_alone`; host `the_snapshots_that_are_here_are_found_with_two_commands`, `a_snapshot_in_a_tree_of_another_format_is_not_here` |
| 6 | `drain::parts::*` (6), unit `drain::files::tests::the_files_of_a_thread_are_bounded_together` |
| 7 | `drain::quiet::damaged_files_are_made_again_and_newer_ones_are_left`, `import::a_captured_file_of_a_newer_version_is_left`; core `a_newer_state_is_known_as_one` |
| 8 | `drain::commits::facts_are_those_of_the_snapshot_that_they_name` (M3-5c) |
| 9 | unit `drain::queue::tests::*` (7); host `only_names_that_are_not_utf8_are_moved`, `names_that_are_not_utf8_can_be_moved` (Linux only) |
| 11 | `drain::withheld::a_large_family_is_captured_in_parts`, `a_transcript_larger_than_the_room_is_captured`; core `a_family_is_captured_in_parts` |
| 13 | `drain::named::a_named_session_is_found_in_any_folder_of_its_agent`, unit `drain::search::tests::*` (5); e2e `a_session_of_claude_code_from_another_directory_commits_here` |
| 14 | `drain::named::a_commit_waits_for_a_named_session_that_is_nowhere`, `install::drained::what_the_hooks_queue_is_done_in_the_background`; core `named.rs`; e2e `a_commit_waits_for_the_session_that_its_marker_names` |
| 15 | the existing tests of `standing.rs` and `partial.rs`, through `code::can_fetch` |
| 16 | `drain::withheld::a_commit_waits_for_a_transcript_that_is_missing`; core `a_commit_is_not_decided_without_a_session_that_is_tried_again`, `a_failure_of_an_earlier_round_holds_up_a_commit` |
| 17 | `drain::withheld::no_commit_is_decided_when_the_sessions_cannot_be_listed`; core `no_commit_is_decided_without_all_the_states` |
| 18 | `drain::withheld::a_pause_holds_back_the_next_capture`, `drain::waiting::a_commit_waits_while_capture_is_paused`, `pause::a_pause_waits_for_the_drain_that_runs`, `pause::a_pause_says_that_a_drain_may_still_run`; core `a_commit_waits_for_what_the_pause_holds_back`, `a_named_session_waits_for_the_end_of_a_pause`; e2e `what_was_queued_before_a_pause_waits`, `a_pause_costs_no_link_of_an_earlier_commit` |
| 19 | `drain::withheld::a_ledger_whose_format_is_not_known_stops_the_drain` |
| 20 | `drain::withheld::an_event_stays_until_it_is_noted_what_it_was_news_for` (the write fails; a kill after every change) |
| 21 | `drain::withheld::a_commit_waits_for_the_events_behind_a_full_round`; core `a_commit_is_decided_after_every_event_of_a_session`, `news_of_a_full_round_counts_for_the_commits_after_it` |
| 22 | `drain::readers::a_reader_says_when_an_event_failed` |
| 23 | `drain::named::an_excluded_session_gets_no_link_from_a_marker`; core `an_excluded_session_gets_no_link` |
| 24 | the section below |

- mutation check: done in copies of the tree.
  - *`core` and `adapters`* (`cargo mutants` on the changed lines): 119 mutants, 81 caught, 34 do not compile, 4 missed. The 4 are in `Carried::is_done` and `is_waiting`; I wrote `the_rounds_say_what_became_of_an_event`, and it catches them.
  - *`host`*: 53 mutants. The first run missed 6 in the fake host; `only_names_that_are_not_utf8_are_moved` now catches them. All in `store_io` are caught, by a run with only the tests of those functions, because the whole suite takes minutes for each. Left are 6 in the move of names that are not UTF-8: 3 in `files.rs` missed and 2 in `real.rs` not settled (one ran into the time limit, one was not run), which only Linux can test, and 1 in the default of `Host::move_unnamed`, which no host here uses.
  - *`cli`*, 50 breaks by hand: the first run left 23 alive, and one more was caught only by the chance failure named at the end. I added or sharpened tests, and now 47 are caught, for example `if is_paused(...)` to `if false` by `drain::withheld::a_pause_holds_back_the_next_capture`, and `written.map_err(...)?` dropped by `an_event_stays_until_it_is_noted_what_it_was_news_for`. One of the 47 (`self.held > 0 &&` removed) is caught by a drain that never ends, stopped by the time limit. Two change nothing that can be seen: not leaving out compressed files in the search (they are read and are no transcript), and not unlocking after `pause` (the system does when the program ends). The last was a second check of the size limit that could never fail; I removed that check.

**Point 24, old Git.** The dev shell has Git 2.34.8 now, so I compared: a scratch repository with a branch, a merge, an empty commit, an amended commit that no ref reaches and a path with a space. For each command below the output of Git 2.34.8 and of 2.56.1 is equal byte for byte. I changed nothing. That repository was small, and the test suite itself has not run with the old Git.

| Command | What changed since 2.34 | Why it does not matter here |
|---|---|---|
| `rev-list --stdin --not --all` (`standing.rs`) | how `--not` before or inside standard input is read (2.42, 2.43; from memory) | `--stdin` comes before `--not`, so the lines are positive in both |
| `rev-list --first-parent --stdin`, paths after `--` on standard input and as arguments (`history.rs`) | nothing I know of | compared with each |
| `diff-tree --stdin --always --root --diff-merges=first-parent -r --no-renames -z --format=...` with `--raw` or with `--no-patch` (`history.rs`) | `--no-patch` together with other formats (about 2.42; from memory) | the two are never given together |
| `cat-file --batch-check` (`standing.rs`) | nothing I know of | compared, with a commit that no ref reaches |

`GIT_NO_LAZY_FETCH` exists only since 2.45; that is what `can_fetch` is for.

**The review's findings.** Each that I was given holds against the code. The one exception is its question 3: `--stdin` with `--not` is no problem in the order that we use, see above.

## Not done / known gaps

- **What the fast way of point 5 does not check:** the content of the manifest and the transcript (only that the objects are there), and any other file of the session tree. `verify` has to find those.
- `import` of one part of a thread takes that part as the whole session. After importing two parts one by one the session has two current snapshots, and `show` says so. My points for `import` did not include this.
- A compressed part (`.zst`) with no plain twin refuses the whole thread, because nothing here can unpack it.
- A transcript in a `CLAUDE_CONFIG_DIR` or `CODEX_HOME` of its own is set aside when the drain runs in a shell without that variable; `repair` can try it again.
- Events of `generic` or unknown providers are always outside: such an agent has no folder.
- Point 11's limit counts a transcript twice (before and after redaction) and holds for families of session events. The candidates of the first commit of a round are taken whole, as before.
- A session that was captured before it was excluded can still get links while its file does not change.
- An excluded session gets no link, but its marker still counts as naming it, so no other session takes its place. ARCHITECTURE 5.3 says "no candidate"; I read that as "no link", which you accepted.
- A ledger whose `format` is there but damaged does not stop the drain; a missing one or a failed lookup does. When the ledger's ref itself cannot be read, tries are counted as before.
- A file swapped for a link between the check of its folder and its reading is not noticed. Who can do that can write in the agent's folder.
- macOS refuses names that are not UTF-8, so `names_that_are_not_utf8_can_be_moved` runs on Linux only. I have not run it: the real move of such names is untested by me.

**The tester's two observations.** In round 1 I changed neither; the first is solved in round 2, the second is packet M3-10:

1. *After `init --no-agents` the queue does not empty for a day.* A session found through its marker counts as open (`core/src/drain/round/candidates.rs`, `Phase::Start`), and without the agent's hooks nothing says that it ended or grew. Decision 2.
2. *A person's commit in the same second gets `tool-commit`.* This is the table of ARCHITECTURE 5.2 as written ("either the call's command has the word `git` followed ... or the call's output contains ..."), and the rule is in `core/src/link/tool_commit.rs`, outside my files. Decision 3.

## Needs a decision (round 1; all five are decided, see round 2)

1. **`captured` for a thread of several files** (FORMATS 6). It has one `path`, `bytes` and `modified`. An optional list with the same three for each further file would let an unchanged thread be known without reading it. I recommend that.
2. **When a commit stops waiting for a session without hooks.** I recommend: while a session was found through a marker and never had an event, each drain asks for the size and time of its file, and reads it again when they changed. The commit is settled when the transcript reaches past it. Cost: one `stat` for each such session, against "a waiting commit costs nothing" in 5.2. The other way, to treat it as ended at once, empties the queue but loses `tool-commit` when the drain is faster than the transcript.
3. **`tool-commit` when the output names another commit.** 5.2 could say that a call whose output has the start of the ID of another commit of the repository, and not of this one, does not count by its words. That needs the hex words of the output compared with other commits, which `core/src/link` does not have today.
4. **A key for a running drain in `status --json`.** FORMATS 8 has none, so only the text form shows it.
5. **Words of ARCHITECTURE.** 5.2, "Not without its session", says "its file was unreadable, or Git failed"; point 16 adds a missing file. 5.1 could name the order of writes of point 20.

## Out-of-scope observations

- `pause::a_pause_waits_for_the_drain_that_runs` failed once, in a mutation run whose change has nothing to do with it (load about 40). I had not kept the output, so I do not know which assertion it was. It then passed 25 times in a row and in every later run. If it fails again, its output is worth keeping.
- `pause.rs` has its own two constants for waiting, because `place.rs` was not in my list; they could be one with those.
