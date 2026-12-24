PACKET: M3-8a-e2e-attribution
STATUS: partial
REQS: REQ-CAPTURE-001, REQ-CAPTURE-002, REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-CAPTURE-010 (in part, finding 3), REQ-LINK-005, REQ-LINK-006, REQ-LINK-007, REQ-LINK-008, REQ-INST-001, REQ-INST-002, REQ-INST-004, REQ-PRIV-004, REQ-REDACT-001, REQ-STORE-001, REQ-STORE-003, REQ-STORE-004, REQ-NFR-006, REQ-NFR-008. Not REQ-NFR-003 (see "Not done").

46 tests for the 19 scenarios: 42 pass, 4 fail. Two of the four are D42, expected until M3-5d. The other two are one new defect, in `pause`.

## Findings

### 1. A query while capture is paused uses up the commits that wait, and their links are lost for good

Tests: `what_was_queued_before_a_pause_waits`, `a_pause_costs_no_link_of_an_earlier_commit` (`tests/e2e/tests/hooks.rs`).

- **Specified:** ARCHITECTURE 5.9, "Pause, private, allow": "while it is there the hooks write no event and the drain captures nothing, and events already queued wait". ARCHITECTURE 5.2, "Not without its session": "nobody decides again about a commit whose event is gone, so deciding without that session would lose its link for good".
- **Steps:** the test holds `register/lock`, so that the queue is certain to be full. A session starts, edits two files, commits one with its marker and ends; a person commits the other file. Then `gitregister pause`, release the lock, `gitregister sessions --json`, `gitregister resume`, `gitregister show <commit> --json`.
- **Seen after the query:** the three `session` events are still queued, the two `commit` events are gone.
- **Seen after `resume`,** with the session captured:

| Commit | Specified | Shown |
|---|---|---|
| By the agent | `agent`, `env:claude-code files:1 tool-commit` | `agent`, `env:claude-code` |
| By the person, of a file the session edited | `assisted`, `files:1` | no link |

ARCHITECTURE 5.1 says only that a paused round "keeps every `session` event and captures nothing"; it does not mention `commit` events. 5.9 does say it for all events, and 5.2 says why. The two sections should agree (see "Needs a decision").

### 2. D42, expected until M3-5d

| Test | Specified (ARCHITECTURE 5.2, "A named session that is not here yet") | Shown |
|---|---|---|
| `a_commit_waits_for_the_session_that_its_marker_names` | the commit waits "until a session with that ID is captured", then `agent`, `env:claude-code` | the commit's event is gone after the first drain; no link after the session was captured |
| `a_session_of_claude_code_from_another_directory_commits_here` | the transcript is looked for "in every folder where the agent keeps transcripts"; `agent`, `env:claude-code` | no session, no link |

The same case with Codex passes, because its files do not lie by project.

### 3. No output says that a sub-agent's session and the session that started it belong together (seen by hand, no test)

- **Specified:** REQ-CAPTURE-010, "every output that shows one of the two shows that they belong together"; ARCHITECTURE 5.2, "outputs name the session that started it beside it".
- **Shown:** `show`, `show --json`, `sessions`, `sessions --json` and the text of `transcript` for the main session have no such line or key. The ledger has it (`parent` in the SessionEntry; tested). For Claude Code the parent's ID can be read off the sub-session's key; for Codex it cannot.
- **Why no test:** FORMATS 8 names no key for it and nothing gives the words of the text form, so a test would have to invent them.

## Scenarios

"Both" means that the test does it with a Claude Code session and with a Codex session.

| # | Test | Requirement | Result |
|---|---|---|---|
| 1 | `an_agents_commit_is_linked_by_the_hooks_alone` (both; no command that drains until the background is done) | REQ-CAPTURE-001, -002, -009, REQ-LINK-008 | passes |
| 1 | `an_agents_commit_of_files_it_did_not_edit` (both) | REQ-LINK-006, -008 | passes |
| 2 | `a_marker_finds_its_session_without_the_agents_hooks` (both) | REQ-LINK-008, REQ-CAPTURE-001, -002 | passes |
| 2 | `a_commit_waits_for_the_session_that_its_marker_names` | REQ-LINK-008 | finding 2 |
| 2 | `a_session_of_claude_code_from_another_directory_commits_here` | REQ-LINK-008 | finding 2 |
| 2 | `a_session_of_codex_from_another_directory_commits_here` | REQ-LINK-008 | passes |
| 3 | `a_persons_commit_while_a_session_is_open_has_no_link` (both) | REQ-LINK-007 | passes |
| 4 | `a_persons_commit_during_a_long_command_has_no_link` (both) | REQ-LINK-007 | passes |
| 5 | `a_persons_commit_of_files_that_a_session_edited_is_assisted` (both) | REQ-LINK-006, -007 | passes |
| 6 | `an_edit_counts_until_the_file_is_committed` (both) | REQ-LINK-007 | passes |
| 7 | `the_same_path_in_another_worktree_is_no_evidence` (both) | REQ-LINK-007, -008 | passes |
| 8 | `two_sessions_at_once_are_told_apart` (two of Claude Code, one of each, two of Codex; the shell calls overlap) | REQ-LINK-008 | passes |
| 9 | `a_marker_without_a_name_goes_to_the_session_that_ran_the_commit` | REQ-LINK-008 | passes |
| 10 | `each_part_of_a_sessions_work_is_linked` (both) | REQ-LINK-007 | passes |
| 10 | `one_hunk_of_a_file_that_a_session_edited` (a real `git add -p`) | REQ-LINK-007 | passes |
| 11 | `a_file_that_a_sub_agent_edited` | REQ-CAPTURE-010, REQ-LINK-008 | passes; finding 3 beside it |
| 11 | `a_commit_of_a_sub_agent` | REQ-CAPTURE-010, REQ-LINK-008 | passes |
| 12 | `an_automatic_capture_is_redacted` (both; every kind of `fake::secrets`, in prompts and in a command's output) | REQ-CAPTURE-001, -002, REQ-REDACT-001 | passes |
| 13 | `hooks_added_to_the_files_of_init_run_as_before` (way `files`) | REQ-INST-001, -004 | passes |
| 13 | `hooks_beside_the_configuration_run_as_before` (way `config`) | REQ-INST-001, -004 | passes |
| 13 | `hooks_with_added_lines_run_as_before` (way `lines`) | REQ-INST-001, -004 | passes |
| 13 | `a_hook_that_is_no_shell_script_is_not_changed` | REQ-INST-001 | passes |
| 14 | `a_hooks_path_beside_the_configuration_runs_as_before` | REQ-INST-001, -004 | passes |
| 14 | `a_hooks_path_with_added_lines_runs_as_before` (`--shared-hooks`) | REQ-INST-001, -004 | passes |
| 14 | `a_foreign_hooks_directory_is_left_alone` | REQ-INST-001 | passes |
| 15 | `own_files_of_a_program_that_is_gone` | REQ-INST-001 | passes |
| 15 | `a_configuration_of_a_program_that_is_gone` | REQ-INST-001 | passes |
| 15 | `added_lines_of_a_program_that_is_gone` | REQ-INST-001 | passes |
| 16 | `the_agents_settings_come_back_byte_for_byte` (eight shapes of file, both agents) | REQ-INST-002, -004 | passes |
| 16 | `a_settings_file_that_init_created` | REQ-INST-004 | passes |
| 16 | `init_again_changes_nothing_and_moves_between_the_ways` | REQ-INST-001 | passes |
| 16 | `uninstall_keeps_what_is_recorded_unless_told` | REQ-INST-004 | passes |
| 16 | the five tests of 13 and 14 that run the project's hooks also compare the hook files and `.git/config` after `uninstall` | REQ-INST-004 | pass |
| 17 | `nothing_that_happened_while_paused_is_recorded` (both) | REQ-PRIV-004 | passes |
| 17 | `what_was_queued_before_a_pause_waits` | REQ-PRIV-004 | finding 1 |
| 17 | `a_pause_costs_no_link_of_an_earlier_commit` | REQ-PRIV-004, REQ-LINK-008 | finding 1 |
| 18 | `a_repository_without_init_gets_nothing` (both) | REQ-INST-002, REQ-CAPTURE-009 | passes |
| 19 | `the_repository_holds_only_what_people_and_agents_did` (both, two worktrees) | REQ-STORE-001, -004, REQ-INST-001 | passes |
| more | `the_trailer_stands_only_where_an_agent_wrote_the_message` (both) | REQ-LINK-005 | passes |
| more | `a_hook_only_notes_what_happened` (the lock is held by the test) | REQ-CAPTURE-009 | passes |
| more | `a_damaged_register_never_stops_git_or_an_agent` (six kinds of damage) | REQ-CAPTURE-008 | passes |
| more | `a_failure_is_shown_by_status` | REQ-CAPTURE-008, REQ-NFR-006 | passes |
| more | `strange_input_of_a_hook_is_survived` | REQ-CAPTURE-008, REQ-NFR-008 | passes |
| more | `a_dry_run_shows_every_change_and_makes_none` (five ways) | REQ-INST-002 | passes |
| more | `a_settings_file_that_cannot_be_changed_safely_is_left_alone` | REQ-INST-002 | passes |
| more | `only_the_agents_that_are_there_or_chosen_get_hooks` | REQ-INST-002 | passes |
| more | `a_repository_with_sha256_and_unusual_names` (both) | REQ-LINK-008, REQ-STORE-003 | passes |

For 13 to 15 the same Git commands (commit, amend, rebase, merge, push, and with hooks that refuse) run with the same dates in a second repository without gitregister. What Git prints, its statuses, what the project's hooks were given and all refs must be equal.

## What changed

- `tests/e2e/tests/attribution.rs`: 21 tests, scenarios 1 to 12 and 19, the trailer, SHA-256 with unusual names.
- `tests/e2e/tests/hooks.rs`: 25 tests, scenarios 13 to 18, failing open, `init` and the agents' files. 1,117 lines, over the guide of 400: the packet allows these two test files.
- `tests/e2e/src/agent.rs` (new): a simulated session; writes the files of FORMATS 5.3 and 5.4 and runs the hook commands that stand in the settings file.
- `tests/e2e/src/watch.rs` (new): commits at the time of the clock, links from `show --json`, bounded waiting on `status --json`.
- `tests/e2e/src/lib.rs`, `sandbox.rs`: the two modules, `LEDGER` exported, `Env::home`.
- `tests/e2e/src/repo.rs`: `Repo::picture` waits until Git's own background maintenance has released `objects/maintenance.lock` (see the gate below).

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, on the final state, at the fourth try on that state or one like it). The three earlier runs failed in `cargo test`, each in one other product test, none in the e2e package (the fast gate does not run it):

| Failed once | Why |
|---|---|
| `install::asked::a_wrong_choice_stops_everything` (`crates/cli/tests`) | the two pictures it compares differ in `.git/objects/maintenance.lock`, which looks like Git's own background maintenance after a commit of the test. The pictures of the e2e tests could meet the same, so `Repo::picture` now waits for that file to go |
| `import::several_first_imports_make_one_store` (`crates/cli/tests`) | "another gitregister command is running; try again": the 10 s wait for the lock was not enough |
| `cost::k4_replacement_takes_one_pass_after_sorting` (`crates/kernel/tests`) | a comparison of two run times |

  Each passed three times out of three alone (the first one eight of eight). The load of the machine was 34 to 84 in these hours, in part from my own runs, so I read them as load and not as defects.
- end-to-end: `attribution.rs` and `hooks.rs` ran ten times in a row with the same four failures and no other (load 24 to 80): six runs of the two files, four of the whole package. The last three, of the whole package, are on the final state. The other tests of the package passed each time.
- tests added: the 46 of the table above.
- two of my tests failed now and then at first, because two things of one second cannot be told apart by records that count in seconds (see "Out-of-scope observations"). Sessions now begin in a second of their own.
- mutation check: I do not read or change `crates/`, so the final tests ran against a wrapper around the binary that is wrong in one way (`/Users/tomas/experiments/gitregister/.work/m38a-out/mutate.sh`, results in `/Users/tomas/experiments/gitregister/.work/m38a-out/mutants.log`). "Caught" means that the test passes with a wrapper that changes nothing. The three tests of scenario 15 cannot be judged this way: they fail with every wrapper, because the hooks name the real binary.

| Wrong in this way | Caught by |
|---|---|
| the commit hook loses the marker's name | scenarios 1, 2, 3, 4, 8, 11, 12 |
| the commit hook loses the marker | the same and 9 |
| a person's commit gets a session's marker | scenarios 3, 4, 5, 6, 7, 10, 11, 19 |
| the commit hook does nothing | 18 of the 19 passing tests of `attribution.rs`; the one left is the trailer's |
| `prepare-commit-msg` adds a trailer line to every message | `the_trailer_stands_only_where_an_agent_wrote_the_message` |
| the agent's hook copies the transcript into `.git/register` | scenario 12 |
| the agent's hook makes a register anywhere | scenario 18 |
| the commit hook leaves a file in the working tree | scenario 19, 13, 14, damaged register |
| lines in `post-rewrite` do not give the input back | scenarios 13 and 14, ways `files` and `lines` |
| the added lines end the script | the same, and 16 |
| `uninstall` leaves one line end behind | scenarios 13, 14, 16 |
| each hook takes 4 s | `a_hook_only_notes_what_happened` |

## Not done / known gaps

- REQ-NFR-003 (macOS and Linux) is in the packet's list, but the tests ran on macOS arm64 only. No test claims it. AGENTS.md and the packet cite it for "fail open, be fast", which is REQ-CAPTURE-008 and REQ-NFR-004.
- The 20 ms of REQ-NFR-004 are not measured. Scenario 15 has a bound of three times the time without hooks plus 20 s, and `a_hook_only_notes_what_happened` 10 s for four hooks and a commit.
- The way `lines` was reached with `--hooks files` on Git 2.56.1. No Git older than 2.54 is in the dev shell, so the choice that `init` makes there by itself is not tested.
- The debug build was used, as `scripts/qa/test.sh full` does, not a release build.
- Whether the simulated files and hook inputs are what the real programs give rests on FORMATS 5.3 and 5.4 and `docs/research/agent-hooks.md` (M3-8b). In particular the tests assume that a sub-agent's shell commands carry the ID of the session that started it.
- Out of scope and not tested: links of amended and rebased commits (M3-7a), `scan`, sharing.

## Needs a decision

1. Finding 1: what a paused round does with `commit` events. I recommend that they wait like `session` events, as 5.9 says, and that 5.1 says so too.
2. Finding 3: a key for the parent in FORMATS 8 (Session: `parent?`) and a line in the text forms. Then a test can be written.

## Out-of-scope observations

- **Without the agents' hooks every agent commit waits a day.** After `init --no-agents`, `status` says "2 commits waiting for a transcript" although both links are there: a session found through its marker counts as open and nothing ever ends it. This follows from 5.1 and 5.3, but such a user always sees a queue that does not empty. Nothing reads the transcript again before the next event either, so I expect the rest of it, and `tool-commit`, to stay out until then (not tested).
- **A person who commits in the same second as an agent's `git commit` call is linked as `agent`, `tool-commit`,** although the call's output has the ID of another commit. It is within the table of 5.2 (whole seconds, words of the command). My first version of a test met it. A call whose output names another commit of the repository could be refused.
- `show --help` says "It only reads, and takes no lock". ARCHITECTURE 5.1 has it drain first, waiting for the lock, and it does.
- The guard on shell commands refuses a command whose text mentions `.claude/settings.json` near a `>` or a Git command that writes a ref, also when the text only goes into a test helper or a script for temporary repositories.

GATE-BLOCKED: acceptance tests fail, see "Findings" (4 of 46: two for D42, expected until M3-5d; two for `pause`). `scripts/gate fast` itself passes.
