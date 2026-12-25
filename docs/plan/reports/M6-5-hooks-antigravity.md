PACKET: M6-5-hooks-antigravity
STATUS: done
REQS: REQ-CAPTURE-004, REQ-INST-002, REQ-INST-004, REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-LINK-006, REQ-LINK-007, REQ-LINK-008, REQ-PRIV-004, REQ-NFR-006, REQ-NFR-008 (each for Antigravity)

## What changed

After `init`, a stand-in for Antigravity is captured and its commit is linked by the hooks alone. Antigravity itself was not run.

`crates/core`:
- `install/agent/named.rs` (new): the member `gitregister` of `~/.gemini/config/hooks.json`: add, remove, find its program.
- `install/agent/mod.rs`: `Agent::Antigravity`, its two events, its timeout, where its hooks lie in the file, the command that ends with `{}`, the reason `SomebodysHook`.
- `install/agent/{add,remove,layout}.rs`: the edits of the text that both shapes of file share.
- `capture/prepare.rs`, `capture/mod.rs`: `Source.directory`. A reader answers with `Unread` when it cannot read, and too many entries become `TooManyLines`.
- `drain/facts.rs`, `drain/round/mod.rs`: the `Reader` of the packet, and `LookAt.directory`, the directory of the events.

`crates/cli`:
- `antigravity.rs` (new): its three program folders, its home, a UUID in lower case, the full file beside a named one.
- `hook/agent.rs`: one table of providers with the keys and variables of foreign callers, and the reading of Antigravity's input.
- `drain/{family,folders,look,news,places,search,stated}.rs`: the reader gets the ID and the directory of the event; `transcript_full.jsonl` is preferred; its folders are never searched.
- `install/agents.rs`, `install.rs`, `init.rs`, `table.rs`: the third agent, the lines to add by hand, the help.
- `doctor/{checks,facts,hooks}.rs`: a line for Antigravity, and a line `grok build` when `~/.cursor` or `~/.grok` exists. `status` names Antigravity without a change of its own.
- `import.rs`, `import/read.rs`: use the shared functions. `facts` says why it could not read.

Tests: see below. `tests/e2e/tests/attribution.rs` expects three agent files instead of two; no stand-in was added there. `crates/adapters` has no change.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, exit 0, no skips, run after the last change to code and tests)
- end-to-end: every program of `tests/e2e` passed after `cargo build --workspace`, 231 tests. Tests changed after that run, product code did not.
- tests added: `crates/core/tests/install/antigravity.rs` (9), `crates/cli/tests/cli/install/antigravity.rs` (9), `crates/cli/tests/cli/hook/antigravity.rs` (7, one of them the measurement), `crates/cli/tests/cli/drain/antigravity.rs` (11), `the_command_of_antigravity_ends_well_and_in_time` in `tests/install/by_shells.rs`, `too_many_entries_are_too_many_lines` in `import/read.rs`, `a_transcript_with_too_many_entries_has_too_many_lines` and `a_question_has_the_directory_of_the_events` in core.
- red first: before the product code changed, 22 of the 25 new CLI tests of that time failed and the core tests did not compile. The other 3 guard what must not happen. Six tests were added or made stricter later, for the survivors below.
- mutation check, core: 61 mutants in the lines that I changed, tested with the programs `install`, `capture` and `drain`: 37 caught, 23 unviable, 0 missed, 1 timed out. The one that timed out (`named.rs:86`, `==` to `!=`) hit the time limit on the loaded machine, so I ran it again with a longer one: caught. Nothing for `verification/mutants-accepted.txt`.
- mutation check, `crates/cli`, which the script does not cover: 33 lines broken one at a time on a copy. 27 were caught at once and 6 survived. I added or tightened tests for those 6, and each is caught now. One example: `foreign_keys: &["cursor_version"]` emptied is caught by `a_hook_of_claude_code_ignores_another_program`.

Cost of the hook, release build, load average 40 to 55, in the process of the test (no start of a program or shell counted):

| Hook | Runs of Git | Median | Slowest |
|---|---|---|---|
| Claude Code, one repository | 1 | 23 ms | 37 ms |
| Antigravity, one path | 1 | 21 ms | 66 ms |
| Antigravity, eight paths | 8 | 125 ms | 222 ms |

Repeat it with `GITREGISTER_MEASURE=1 nix develop -c cargo test --release -p gitregister --test cli hook::antigravity::the_cost -- --nocapture`.

### What I assumed where the guide is silent

I used `docs/research/more-agents.md` and `agent-hooks.md`, not the guide itself: your message keeps Antigravity's own folders closed, though the packet allows its guide.

- No key names the event. An input with `executionNum`, `terminationReason` or `fullyIdle` is a `Stop`; any other is a `SessionStart`.
- No variable is known that moves `~/.gemini`, so only `HOME` counts.
- A transcript is read only below `~/.gemini/antigravity-cli`, `~/.gemini/antigravity` or `~/.gemini/antigravity-ide`.

### Commands for the hand trial

I did not run these as a script. The tests `a_commit_in_antigravity_is_linked_to_its_conversation` and `a_conversation_in_two_repositories_is_in_both` do the same steps with a stand-in. Run them in `bash`, from the copy, after `nix develop -c cargo build --workspace`:

```
B=$PWD/target/debug/gitregister; T=$(mktemp -d); export HOME=$T/home
unset CLAUDE_CONFIG_DIR CODEX_HOME
mkdir -p "$HOME/.gemini/antigravity-cli" "$T/code"; cd "$T/code"
git init -q; git config user.name x; git config user.email x@localhost
"$B" init; cat "$HOME/.gemini/config/hooks.json"; "$B" doctor
# Start Antigravity here with this HOME, let it edit a file and commit it, and end the turn. Then:
"$B" status; "$B" show HEAD
"$B" uninstall --agents; cat "$HOME/.gemini/config/hooks.json"    # {}
```

Things to look at in the real run: whether the inputs have the keys above, where `transcriptPath` points, and whether the transcript has the output of the commit when `Stop` runs.

## Not done / known gaps

- `scan`: M3-7b has not landed, so its line for Antigravity is still to do.
- FORMATS says that the working directory is the first of `workspacePaths`. Each repository gets the event with its own path, as the packet says. When one repository has had several directories, the drain gives the reader the first by name.
- Two paths in one repository make two events there. Since round 3 they start one drain.
- An edit with a relative path is no evidence for `files`, as with every agent (ARCHITECTURE section 5.2).
- `CURSOR_VERSION` or `GROK_HOOK_EVENT` with a value that is not UTF-8 is not seen, because the host's `env` gives none.
- `doctor/checks.rs` (412 lines) is over the guide of about 400 lines. Round 2 did not touch it.
- A transcript inside the workspace, which the guide's example shows, is refused as outside the agent's folders (decided: it stays so until a real run shows such a path).

## Needs a decision

Nothing blocks. The three questions of round 1 are decided: a flag `outside` makes such a session `mixed` (built in round 2), a transcript inside the workspace stays refused, and several worktrees of one repository are accepted as they are.

`return_to` with its other signature is confirmed (round 3). The question about `import` and `register.exclude` is decided (round 3b).

## Out-of-scope observations

- `scripts/qa/mutants.sh` runs every test program of the crate for each mutant, over two minutes each on this machine today. Passing `--in-diff <file> -- --test <name>` through it made the run possible.
- The hook on commands refuses text that contains a commit command, also when the text is a test file being written. I made that file with the editing tool.

## Round 2

A conversation that had a place outside a repository is now `mixed` in that repository, also when only shell commands ran in the other one.

### What changed

- `crates/core/src/event/mod.rs`: `Session.is_outside`, the key `outside`. It is written only when true, and any other value is refused.
- `crates/core/src/drain/sessions.rs`: the session state has the same key, set by any event and never taken away.
- `crates/core/src/drain/round/{mod,candidates}.rs`, `crates/core/src/capture/prepare.rs`: the flag goes with the question about a transcript to the capture, which then says `mixed`.
- `crates/cli/src/hook/agent.rs`, `crates/cli/src/hook.rs`: the hook finds every repository first and writes the events after that. It still runs Git once for each path.
- `crates/host/src/real.rs`, `crates/cli/src/machine.rs`: `return_to`.
- `crates/cli/src/drain/{look,family}.rs`, `crates/cli/src/import.rs`: pass the flag on. `import` never sets it.
- `crates/cli/src/drain/look/facts.rs` (new): a part of `look.rs`, moved without a change of behaviour. `look.rs` has 363 lines now.
- `crates/cli/src/drain/queue.rs`: one field in a unit test.

**`return_to` differs from what you approved.** It takes the directory, not a `HookPlace`: `return_to(&mut self, directory: &str) -> bool`. `HookPlace` has public fields and a test machine builds one by hand, so its type cannot prove where it came from, and closing it needs files outside my list. Instead the host remembers what its own `discover_for_hook` found, and goes back only to those directories. For any other it says false and changes nothing.

### Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, exit 0, no skips, run after the last change to code and tests)
- tests: `register-core`, `register-host` and `gitregister`: 1852 passed, 0 failed. End-to-end after `cargo build --workspace`: 231 passed.
- red first: with the new vectors and the old code, `every_fold_gives_the_stated_bytes_in_every_order` and `every_accepted_event_says_what_is_stated_and_keeps_its_bytes` failed with `NotExact`. The new core tests did not compile. The command line tests were written after the hook, so the hand breaks below are what shows that they fail without it.
- mutation check, core, the lines changed under `event`, `drain` and `capture` in both rounds: 29 mutants, 20 caught, 9 unviable, 0 missed. Nothing for `verification/mutants-accepted.txt`.
- mutation check by hand, `crates/cli` and `crates/host`: 14 breaks on a copy, all caught. The copy was made before `look/facts.rs` was moved out of `look.rs`. Without the way back (the old order), `a_conversation_in_two_repositories_is_in_both` fails.

The tests that you asked for:

| Case | Test |
|---|---|
| Two repositories, only shell commands in the other: `mixed` in both; each drain ran in its own repository and no event waits | `install::antigravity::a_conversation_in_two_repositories_is_in_both` |
| A `SessionStart` with the flag is drained, a later commit captures the open conversation: `mixed` | `drain::antigravity::a_conversation_that_was_outside_stays_mixed`; in core `a_question_says_what_an_earlier_event_said_of_a_place_outside` |
| Two worktrees of one repository stay `repo` | `install::antigravity::a_conversation_in_two_worktrees_stays_in_the_repository` |
| One path stays `repo` | `install::antigravity::a_commit_in_antigravity_is_linked_to_its_conversation` |
| A ninth path; an item that is no absolute path; no repository; a repository inside this one (made with `git init`) | `hook::antigravity::an_event_says_that_the_conversation_was_outside` |
| Claude Code and Codex never write the key | `hook::antigravity::the_other_agents_say_nothing_of_a_place_outside` |
| An older event and an older state without the key | the vectors of `local.json` without `outside`, read by `event_vectors` and `drain::vectors` |
| `return_to` gives Git and the child the directory and environment of a fresh lookup: two repositories, a linked worktree, a subdirectory, a bare one, with and without `GIT_DIR` | `discover::a_hook_goes_back_to_a_place_that_it_looked_at` (host) |

Cost of the hook, release build, load average 40 to 55:

| Hook | Median | Slowest |
|---|---|---|
| Claude Code, one repository | 12 ms | 255 ms |
| Antigravity, one path | 13 ms | 26 ms |
| Antigravity, eight paths | 97 ms | 273 ms |

Antigravity was not run in this round either. The changes in `docs/spec/` and `scripts/dev/gen-vectors.py` in this copy are yours.

## Round 3

The four items of the audit are done. An agent's hook records only what is in the repository of each path, whatever `GIT_DIR` says.

### What changed

1. **The repository of a path.** A directory that an agent's input names is looked up without the variables of `git rev-parse --local-env-vars` (`crates/host/src/{discover,environment,real}.rs`). Git's own hooks name no directory and find what they found before. `return_to` goes back only to a named directory. The drain that the hook starts gets the `GIT_DIR` and `GIT_WORK_TREE` of that lookup; `spawn_detached` itself did not change.
2. **The scope only goes to `mixed`.** When a hook has said `outside` and a current snapshot that this transcript continues says `repo`, a new `mixed` snapshot replaces it, also when the transcript is the same (`crates/core/src/capture/decide.rs`, `crates/cli/src/drain/look.rs`). A `SessionStart` that says it for a known conversation is enough. A damaged state file counts as `outside` for Antigravity only (`crates/core/src/drain/sessions.rs`, `can_be_outside`).
3. **`register.exclude`.** `LookAt.directories` has every directory of the state, and a relative name is tried from each (`crates/cli/src/import/read.rs`). The hook writes the events of all paths first and then starts one drain for each repository. Otherwise a drain could see the first directory alone and store the conversation.
4. **Requirements.** The tests of links cite REQ-LINK-006, REQ-LINK-007 and REQ-LINK-008. `install::antigravity::a_commit_in_antigravity_has_no_trailer` cites REQ-LINK-005 and says that no trailer is written.

`crates/host/src/environment.rs` and `crates/cli/src/import.rs` (one argument, empty) are not on your list. The first holds the list of variables, the second calls the function that got an argument.

### What else uses the first directory only

`LookAt::directory()` gives it to the reader for a transcript that names no directory. It decides:

- the directory in the header of an Antigravity conversation, and so whether a relative edit counts as outside for the scope;
- the directory of each command, which the link rules use to tell where a commit was made;
- the same two when the facts are read again from the stored transcript (`crates/cli/src/drain/family.rs`).

The candidates of a commit already use every directory.

### Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, exit 0, no skips, run after the last change to code and tests)
- tests: the gate runs every test of the crates. End-to-end after `cargo build --workspace`: 231 passed, 0 failed.
- red first: on the code of round 2, 12 tests failed for the reason they were written for: 10 in `gitregister`, 2 in `register-host`. The tests of the trailer and of `import` passed at once: they guard what was already right. The new core tests use a new field and were not run on the old code. Three tests came later, for survivors of the checks below: `a_longer_transcript_is_read_only_when_it_decides`, `the_drain_is_started_after_the_events_of_all_paths` and `a_conversation_becomes_mixed_while_it_is_captured`.
- both Gits (2.56.1 and 2.34.8): `a_named_directory_is_looked_up_without_the_variables_of_git`, `the_paths_say_where_the_agent_works_and_not_the_environment`, `an_agent_that_git_started_works_on_all_of_its_paths` and `the_worktree_is_the_one_of_the_commit`. The tests of the drain and of `install` run with the Git on `PATH`.
- mutation check, core, the lines of this round: 41 mutants with the programs `drain` and `capture`: 31 caught, 10 unviable, 0 missed. The first run stopped early and had shown one survivor in `to_compare`, which the first of those three tests catches. Nothing for `verification/mutants-accepted.txt`.
- mutation check by hand, `crates/cli` and `crates/host`: 15 breaks on a copy. 13 were caught at once. 2 survived (a drain for each path; an earlier look of the same drain), and the last two tests above catch them now.

| Case | Test |
|---|---|
| `GIT_DIR=a/.git`, with and without `GIT_WORK_TREE`: `[a, b]`, `[a, plain]`, `[b]`, for Antigravity; `cwd` a, b and plain for Claude Code and Codex | `hook::antigravity::the_paths_say_where_the_agent_works_and_not_the_environment` |
| `!` alias and the editor of a commit in a linked worktree: `[wt, z]`, `[z, wt]`, `[wt, b]` | `hook::antigravity::an_agent_that_git_started_works_on_all_of_its_paths` |
| A Git hook in a linked worktree | `hook::git::the_worktree_is_the_one_of_the_commit` |
| The drain gets the repository that was found | `hook::inside::the_drain_works_on_the_repository_of_the_hook` |
| The same with real drains | `install::antigravity::the_environment_of_the_program_does_not_name_its_repositories` |
| Same transcript, `outside` later: `mixed`, and the third drain makes nothing | `drain::antigravity::a_captured_conversation_becomes_mixed_without_growing` |
| Damaged state file | `drain::antigravity::a_damaged_state_counts_as_one_that_said_outside` |
| `[a, a/private]` in both orders | `drain::antigravity::a_relative_name_is_tried_from_every_directory`, `install::antigravity::a_conversation_in_a_directory_and_one_that_is_excluded_is_left_out` |

### Known gaps

- When the transcript is gone, or shorter than or different from the stored `repo` snapshot, that snapshot stays `repo`: replacing it would lose content. Each drain that looks at the session reads the file again.
- A drain that already runs can come between two events of one hook and see one directory. A conversation that is stored stays stored when a later event names an excluded directory.
- A session keeps 64 directories. A name is not tried from a 65th.
- An input of Claude Code or Codex without a usable `cwd` names no path, so the working directory and the environment still decide.

### Needs a decision

Nothing. The question about `import` is decided, see round 3b.

### Observations

- The disk was full once during this round. A first run of the mutants and of the hand breaks stopped for that, and I ran them again.
- `a_commit_in_antigravity_has_no_trailer` was flaky as I first wrote it: 7 of 25 runs hung. Its transcript ended with the commit, and an event waits while an open session does not reach past the second of its commit. The test now writes the last words of the turn, as the other tests do. 40 of 40 runs passed after that. The product did not change.
- In one test run the old Git was missing from the Nix store for a while, and 56 transport tests failed on that check. They pass now. The helper of the hook tests fails when that Git is missing. `processes::gits()` itself does not check it.
- Not measured again: the cost of the hook. It runs Git as often as before.

Antigravity was not run in this round either.

## Round 3b

`gitregister import` tries a relative name from every directory of the session's state too, and one match excludes. Without a state it does what it did.

- `crates/cli/src/import.rs`: `directories` reads `state/sessions/<id>`, only when `register.exclude` has a name. `crates/cli/src/import/read.rs` did not change.
- A damaged state, or one about another session, counts as none, as in the drain.
- When the state cannot be read, or a newer version wrote it, `import` stores nothing and ends with status 2. Nobody knows then whether the session is excluded, and the drain captures nothing either. The decision did not name this case.
- The limit of the file's size is written a second time in `import.rs`, because the drain's constant is private to the drain.

Evidence:

- gate: `RESULT: PASS` (`scripts/gate fast`, exit 0, no skips, after the last change to code and tests)
- red first, on `28dd6cc`: `an_import_tries_every_directory_of_the_state` stored a conversation in `[a, a/private]` that edited `x`, and `an_import_stops_at_a_state_that_it_cannot_read` stored it too. `an_import_without_a_state_tries_the_name_as_it_is` says what stays as it was. All are in `drain::antigravity`.
- one test changed: `import::an_unchanged_file_is_known_by_its_session` lists every file that an unchanged import opens. With `register.exclude` it now has the state file as well.
- hand breaks of the new lines on a copy: 6, all caught. The one that takes the state of another session survived at first, because the test named a directory outside its repository. The test names the right one now.

Known gap: `import` does not drain first, so a directory that only a waiting event names is not tried.

## Round 4

### What changed

Item 1, the snapshot carries the scope on:

- `crates/core/src/capture/decide.rs`: a new snapshot is `mixed` when any current snapshot that it continues says so, also one for which `replaces` has no room. A diverged snapshot that it does not continue changes nothing. `scope_after` says the same to the shell (exported in `capture/mod.rs`).
- `crates/cli/src/import/store.rs` (outside the scope list): `import` printed the scope of the transcript alone, so it would have said nothing about a snapshot that is stored as `mixed`.

Item 2, the names of the events of one hook call. The code did not do this before: each event was written and named before the next one, with a look at the repository between.

- `crates/cli/src/hook/agent.rs`, `crates/cli/src/hook.rs`: the events of all paths are made first and grouped by repository. Each group is queued in one call, and then its drain is started. All events of a call have one time now.
- `crates/host/src/{host,real,fake,files}.rs` (outside the scope list): `create_all_unsynced` writes all contents under temporary names, then links the names one after another, then removes the temporaries. The hook has no other way to the file system. When a content cannot be written, no file gets its name.
- The test hosts in `crates/cli/tests/cli/{machines,disturbed}.rs` and `crates/host/tests/store/watched.rs` have the new method.

### Evidence

- red first on `2684e3c`, item 1: `decide::what_continues_a_mixed_snapshot_is_mixed`, `decide::one_mixed_snapshot_of_several_is_enough`, `decide::the_scope_goes_on_with_other_rules` (core); `drain::antigravity::a_mixed_conversation_stays_mixed_without_its_state` (A); `drain::refused::a_mixed_session_stays_mixed_when_its_places_change` (C, D). The last one stopped at C, so D was seen to fail only in `show.py`.
- item 2, written together with the code and not seen red on the old code: `contract::several_files_are_created_together_or_not_at_all`, `files::files_that_are_created_together_wait_for_nobody`, `hook::inside::an_event_whose_name_is_taken_gets_another`, `hook::inside::the_events_of_one_call_have_one_time`. The hand breaks show that they fail without the code.
- one test changed: `hook::inside::the_drain_is_started_after_the_events_of_all_paths` expects one call that creates all events, where it had one call for each.
- `show.py`: A, C and D stay `mixed`, with the new and the old Git.
- `race.py`, both binaries in turns, 6 runs of 80 each, load average 20 to 51: 24 of 480 excluded conversations stored before, 12 of 480 after. The first runs were 13 of 320 before at load 50 to 63 and 11 of 320 after at about 25; the loads differ, so they are no comparison.
- The time in which a reader sees only some of the names, 150 calls each, median: 1.2 ms before and 0.5 ms after with 2 paths, 5.3 ms and 3.0 ms with 8.
- e2e after `cargo build --workspace`: 231 passed.
- core mutants of the changed lines: 4, of which 1 caught and 3 do not compile. Hand breaks on a copy: 14, all caught (2 core, 2 `import`, 3 host, 7 hook).
- 25 repetitions of the new cli and host tests: none failed.

### Known gaps

- The race is smaller and not closed (M7-5 item 27). A drain can still look between two links, and one link takes about half a millisecond here.
- When the rules of redaction changed and the last capture had something redacted, or `captured/` is lost too, the new snapshot does not continue the `mixed` one but stands beside it. Its scope is then decided on its own.
- When giving a name fails for another reason than that it is taken, the events that have their names stay, and no drain is started.
- No test looks at the time between two links in the real host. That nothing is between them is read from the code.

### Observations

- A capture after a snapshot was removed by a tombstone alone does not continue it, so it does not take its scope either. `scrub` writes a new entry for the old one; its packet should carry `mixed` on.

## Round 4b

The scope is one of the session now: a new snapshot is `mixed` when any current snapshot of the session is, whether it continues that one or stands beside it. This replaces what round 4 says about a diverged snapshot, and closes its gap about other redaction rules and a lost `captured/`.

- `crates/core/src/capture/decide.rs`: `scope_after` looks at the entries of all current snapshots. `import` prints what it gives, so `crates/cli/src/import/` did not change.

### Evidence

- red first on `ec059a1`: `decide::a_capture_beside_a_mixed_snapshot_is_mixed` (something redacted; `captured/` lost; both; each without `outside`), `decide::one_mixed_snapshot_of_several_is_enough` (its last assertion turned around), `drain::antigravity::what_stands_beside_a_mixed_conversation_is_mixed` (the state file deleted, both cases of the gap), `drain::refused::a_mixed_session_stays_mixed_when_its_places_change` (`import` of another transcript of the session).
- not red before, it says what stays: `decide::a_removed_mixed_snapshot_says_nothing_of_the_next`.
- three tests failed under the new rule and were changed: `import::the_scope_does_not_depend_on_the_name_of_a_directory`, `import::a_file_that_was_changed_elsewhere_makes_a_session_mixed`, `scope::a_worktree_in_the_directory_of_an_agent_is_the_repository`. Each imported many places into one session, so the first `mixed` one decided the rest. Each place has a session of its own now. No expected value changed.
- mutants of the changed lines: 2, both do not compile, so they say nothing. Hand breaks: only the first current snapshot counts (caught by `one_mixed_snapshot_of_several_is_enough`); the scope of the capture alone (caught by four tests of `decide`).

### What holds

- **After a tombstone alone removed the `mixed` snapshot:** it is not current, so it does not count, and the next capture says what its state and its places say. That can be `repo`.
- **A session set to `private`:** its `mixed` snapshot counts. `private` writes a state file about sharing and nothing in the ledger, and `decide` does not see it. `unlink` withdraws a link and no snapshot, so it changes nothing here either. The drain test sets `private` before the second capture.
- **Sharing did not depend on this rule.** `crates/core/src/sync/ancestry.rs` holds a session back when any entry of it says `mixed`, current or not, a scrubbed one included (ARCHITECTURE 5.5). So the `repo` snapshot of the gap would have been held back until `allow`. What was wrong is what the snapshot and `import` said. I read this in the code and did not test it.

### Known gaps

- A `repo` snapshot that already stands beside a `mixed` one stays as it is until its transcript changes.
