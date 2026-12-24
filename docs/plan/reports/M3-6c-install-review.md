PACKET: M3-6c-install-review
STATUS: done
REQS: REQ-INST-001, REQ-INST-002, REQ-INST-003, REQ-INST-004, REQ-STORE-004, REQ-CAPTURE-008, REQ-PRIV-004, REQ-LINK-009, REQ-NFR-004, REQ-NFR-005, REQ-NFR-007

Everything up to "Round 2" is the report of the first round, whose status was `partial` because of the two points below. The architect has accepted both as they are and answered the three questions under "Needs a decision"; see Round 2 at the end.

- **Point 16** is met by another means than the packet asks. The test fails when a scan per pair is put into `commit_sessions`, but it compares times; it does not count visits.
- **Point 17** is measured, and the numbers show that `post-rewrite` as a file does not keep the 20 ms of REQ-NFR-004 on this busy machine. I did not change the hook text.

All of the review's findings that this packet has held. Points 1, 2, 10, 11, 12, 14 and 15 are fixed.

## What changed

New files are not tracked by Git yet. Nix builds see only tracked files, so they need staging: `crates/cli/src/install/git_hooks/setting.rs`, `crates/core/src/install/git/call.rs`, `crates/cli/tests/cli/install/{sections,serial,shared}.rs`, `crates/cli/tests/speed/installed.rs`, `crates/core/tests/install/call.rs`.

| File | Why |
|---|---|
| `crates/cli/src/install.rs`, `init.rs`, `uninstall.rs` | 1: hooks change only under the register's `lock`. 2: `uninstall --shared-hooks` |
| `crates/cli/src/install/git_hooks.rs`, `git_hooks/setting.rs` | 2, 10, 11: whose a section is, key by key removal, the size limit |
| `crates/cli/src/install/agents.rs` | 12: no settings file inside a worktree |
| `crates/cli/src/doctor/hooks.rs` | 1, 10: an event without its command; sections of somebody are ignored |
| `crates/cli/src/named.rs` | 14 |
| `crates/cli/src/table.rs` | 2: the option and its help |
| `crates/core/src/install/git/{mod,way,call}.rs` | 10: the choice of the way. 15: what a call is |
| `crates/core/src/query/tests.rs` | 16 |
| `crates/cli/tests/speed/{main,installed}.rs` | 17 |

**Two changes outside the file list:**

- `crates/cli/src/lib.rs`, one line in `Action::Uninstall`: `shared_hooks: request.has(&table::SHARED_HOOKS)`. The option cannot reach the command without it. The reader wrapper is untouched.
- `crates/host/src/code_commands.rs` now allows `git config --local --unset-all` for `command`, `event` and `enabled` of our four sections. The packet allows host changes only for point 1; this one is for point 10, where the section must stay.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, on the final state)
- e2e suite: 129 passed, 0 failed. After that run only tests changed, no product code.
- tests: the command-line test program has 411 tests, all passing in the gate.

### Per point

| Point | What was wrong | Fix | Tests |
|---|---|---|---|
| 1 | `uninstall` between the two keys left an event without a command, and Git then refused every commit | The lock is taken before the first look at the hooks. A plan takes none. `uninstall` makes no register to get a lock. `doctor` names the key and prints `git config --local --unset-all <key>` | `uninstall_between_the_two_keys_of_a_hook_waits_for_init`, `hooks_are_changed_only_under_the_lock`, `a_lock_that_cannot_be_had_ends_the_command`, `uninstall_creates_nothing_for_a_lock`, `a_register_that_appears_meanwhile_is_waited_for`, `a_register_without_a_store_has_a_lock_too`, `a_register_that_is_deleted_meanwhile_stays_away`, `doctor_names_an_event_without_its_command`, `doctor_names_every_event_without_its_command` |
| 2 | `uninstall` in one repository removed the shared lines of another | Shared lines go only with `--shared-hooks`. Otherwise they are listed, the rest is removed, status 0 | `uninstall_leaves_the_hooks_of_another_repository` |
| 10 | Any `hook.gitregister-<name>` section was replaced or removed whole | A section is ours by its command. One of somebody else makes the configuration way unavailable. Added keys stay | `a_section_with_another_command_is_somebodys`, `no_way_is_left_beside_a_section_and_a_directory_of_somebody`, `a_key_that_was_added_to_a_section_stays`, `a_damaged_section_keeps_the_keys_of_somebody`, `a_section_that_is_put_right_keeps_its_place` |
| 11 | `init` could write a file too large for `uninstall` to read | Over 1 MiB with our lines: left alone, the line to add is printed | `a_hook_stays_as_small_as_what_is_read` |
| 12 | A settings file inside a worktree was changed | Left alone, with the manual lines, by resolved name and for every worktree | `no_settings_file_inside_a_worktree_is_changed`, `handlers_inside_a_worktree_are_removed_by_hand`, `a_directory_beside_a_worktree_is_outside`, `every_worktree_counts_from_wherever_the_command_runs`, `no_option_is_named_that_would_not_help` |
| 14 | "no such session", status 1 | Status 2, "written by a newer gitregister", nothing changed | `a_session_that_only_newer_records_may_know_is_not_unknown` |
| 15 | Two words anywhere in the file counted as a call | Comments are cut, then the command is looked for | `a_comment_is_no_call`, and in core `the_line_to_add_by_hand_is_a_call`, `a_call_is_told_from_a_mention`, `any_file_has_an_answer` |
| 16 | The counter wrapped a helper, not the query | See below | `the_withdrawals_of_a_commit_are_read_once` |
| 17 | Not measured | See below | `the_installed_hooks_return_quickly` |

### Seen to fail before the fix

- **Point 1**, on the unchanged code: `both keys are there or neither`, left `false` (command), right `true` (event). This is the review's interleaving.
- **Point 2**: `uninstall` in the second repository deleted the first one's lines.
- **Point 14**: `private codex:3` ended with status 1 instead of 2.

On the unchanged code 16 tests failed. Four of those (`no_settings_file_…`, `a_key_that_was_added_…`, `hooks_are_changed_only_…` and `a_lock_that_cannot_…`) also had mistakes of their own that I corrected later, and I did not run the corrected ones on the old code, so their first failure proves less. `uninstall_creates_nothing_for_a_lock` and `a_directory_beside_a_worktree_is_outside` passed before too; they are guards. I wrote six after the fix and did not run them on the old code: `every_worktree_counts_…`, `a_register_without_a_store_…`, `a_register_that_is_deleted_…`, `a_section_that_is_put_right_…`, `no_option_is_named_…` and the speed test.

### Existing tests that I edited

- `somebody::a_shared_directory_is_refused_until_it_is_allowed`: its last `uninstall` is now `uninstall --shared-hooks`. **This is a changed expectation**, and D44 asks for it.
- The same test, `somebody::a_hook_that_mentions_the_program_or_is_long_gets_the_lines` and `ways::init_moves_from_one_way_to_another` held the register's lock while they called `init` or `uninstall`. Those commands now wait for it, so the tests let go first.
- The host's list of refused Git commands grew from 14 to 20.

The byte-for-byte assertions are unchanged.

### Point 16

`commit_sessions` takes the concrete `&Ledger`, so nothing inside it can be counted from `query/tests.rs`. The old counter stays. The test now also holds the whole query against one scan per pair in the same process (least of ten runs each) and wants it to take less than half.

- As it is, measured while I wrote the test: about 6 ms against 61 ms.
- With a scan per pair put in by hand: `87.045208ms, and the scans 64.752458ms`, FAILED, twice out of two. Reverted.

### Point 17

Release build, 200 runs each, all cases taking turns, Git 2.56.1, 28 processors. The machine was never quiet. The table is the run with the lowest load (31 to 32). Times are median / 95th percentile in ms.

| | no hook of ours | own files | configuration | lines in a hook of somebody |
|---|---|---|---|---|
| `git commit` of one file | 13.7 / 29.7 (with that hook of somebody: 26.6 / 56.3) | 41.2 / 88.7 | 46.3 / 94.5 | 41.3 / 80.7 |

| Hook alone | program without a shell | an empty `sh` hook | own files | configuration | lines in a hook |
|---|---|---|---|---|---|
| `prepare-commit-msg` | 2.5 / 5.5 | 5.4 / 13.8 | 9.7 / 21.1 | 9.2 / 21.1 | 9.5 / 21.3 |
| `post-commit` | 12.3 / 28.4 | 5.9 / 13.8 | 21.1 / 48.2 | 20.1 / 44.7 | 20.7 / 42.6 |
| `post-rewrite`, 1,000 pairs | 15.5 / 37.9 | 5.7 / 15.7 | 41.9 / 104.2 | 21.9 / 51.0 | 41.2 / 95.9 |

Two earlier runs, at load 28 to 40 and 33 to 60, had the same shape. In the first, `post-commit` as a file had a 95th percentile of 20.7 ms (the program alone: 12.6).

**The wrapper costs more than 5 ms.** Where it goes, by median:

- `prepare-commit-msg` and `post-commit`: 7 to 9 ms, of which 5 to 6 ms is starting `sh` at all. The text itself is about 2 to 3 ms.
- `post-rewrite` in the configuration: 6 ms, the same.
- `post-rewrite` in a file: 26 ms. It keeps Git's input for the lines after ours, with `mktemp`, `tee` and `rm`. Measured step by step at load 64: `sh` 11.9 ms, the look for the program +0.6, `mktemp` +10, `tee` +18, `rm` +10.

With the strict setting the new test fails on this machine, and so does the existing one, which runs the program without a shell. So the 95th percentiles say as much about the load as about the hooks. The medians of `post-rewrite` in a file are over 20 ms all the same.

### Tried by hand

Release build, scratch `HOME`, explicit environment. `T` is the scratch directory. Each repository had an empty `.git/rebase-merge`, so that the drain leaves the events to be counted. Lines that repeat for the other three hooks, and the "Next" lines, are cut (`…`). The whole output is in `.work/m36c-mut/trial.log`, the script in `trial.sh` beside it.

```
$ git config --global core.hooksPath T/shared
$ gitregister -C a init --hooks files --shared-hooks --no-agents
  created      T/shared/prepare-commit-msg
  …
$ gitregister -C b init --no-agents
Git hooks, in the configuration of this repository, where a Git client older than 2.54 does not run them:
  added to     T/b/.git/config [hook.gitregister-prepare-commit-msg]
  left         T/shared/prepare-commit-msg: it has lines of gitregister that other repositories use too; delete them by hand when no repository needs them
  …
$ gitregister -C b uninstall
Git hooks:
  removed from T/b/.git/config [hook.gitregister-prepare-commit-msg]
  left         T/shared/prepare-commit-msg: it has lines of gitregister that other repositories may use too; 'gitregister uninstall --shared-hooks' removes them
  …
  Commits here are still noted there, by the hooks that were left; 'gitregister pause' stops that.
[status 0]
$ git -C a commit -q --allow-empty -m one
events in a: 1
$ gitregister -C b uninstall --shared-hooks
  deleted      T/shared/prepare-commit-msg
  …
[status 0]                                   (files left in T/shared: 0)

$ gitregister -C b init --hooks config --no-agents
$ git -C b config hook.gitregister-pre-push.note mine
$ gitregister -C b uninstall
  removed from T/b/.git/config [hook.gitregister-pre-push]
  …
$ tail -2 b/.git/config
[hook "gitregister-pre-push"]
	note = mine

$ git -C b config hook.gitregister-post-commit.command 'echo theirs; :'
$ git -C b config hook.gitregister-post-commit.event post-commit
$ gitregister -C b init --hooks config --no-agents
gitregister: no hook was installed: the configuration has a section that init would write, with a command that is not of gitregister; use --hooks files, or give that section another name (with 'gitregister init'). In T/b/.git/config a command of somebody else is in hook.gitregister-post-commit.
[status 2]
$ gitregister -C b init --no-agents
  created      T/b/.git/hooks/post-commit
  left         T/b/.git/config [hook.gitregister-post-commit]: it has a command that is not of gitregister, so it is somebody else's
  …
[status 0]
$ git -C b commit -q --allow-empty -m two
theirs
events in b: 1
$ gitregister -C b uninstall
$ tail -3 b/.git/config
[hook "gitregister-post-commit"]
	command = "echo theirs; :"
	event = post-commit

$ git -C a config --unset hook.gitregister-post-commit.command      (after init --hooks config in a)
$ git -C a commit -q --allow-empty -m three
fatal: 'hook.gitregister-post-commit.command' must be configured or 'hook.gitregister-post-commit.event' must be removed; aborting.
[status 128]
$ gitregister -C a doctor
fail  git hooks    hook.gitregister-post-commit.event is set in T/a/.git/config without the command that belongs to it, and Git 2.54 and later refuses every commit and push because of that
      fix: git config --local --unset-all hook.gitregister-post-commit.event
$ git -C a config --local --unset-all hook.gitregister-post-commit.event
$ git -C a commit -q --allow-empty -m three
[status 0]
```

### Mutation check

`cargo mutants` on the changed lines of core, host and cli: 182 mutants, 27 did not compile, and each of the other 155 was caught by a test. Core and host were clean at once. For the command line I ran only the test groups that belong to each file, which first left 11 uncaught. Four of them are caught by tests outside those groups; for the other seven I added tests:

| Line | Broken how | Caught by |
|---|---|---|
| `install.rs:174` | the check for a deleted register, three ways | `a_register_without_a_store_has_a_lock_too`, `a_register_that_is_deleted_meanwhile_stays_away` |
| `git_hooks/setting.rs:72` | `>` to `>=` | `a_section_that_is_put_right_keeps_its_place` |
| `init.rs:343` | guard to `false` | `no_option_is_named_that_would_not_help` |
| `init.rs:375` | `&&` to `\|\|` | a new assertion in `no_way_is_left_beside_a_section_and_a_directory_of_somebody` |
| `git_hooks.rs:168` | always `true` | a new assertion in `uninstall_leaves_the_hooks_of_another_repository` |

## Not done / known gaps

- Point 16: no visit counter (above).
- Point 17: not measured on a quiet machine, and only on macOS.
- `scripts/gate full`, Linux, and Git older than 2.54 were not run.
- A call by hand is recognised by its words, so `echo gitregister hook post-commit` still counts as one.
- A comment in a section that has only our keys goes with the section.
- If somebody adds a second `command` or `event` to a section of ours, it goes with ours. An existing test wants that of `init`.
- A hook over 1 MiB to which somebody added our line by hand is still unreadable for `doctor`.
- An agent's settings file inside a worktree gives `init` status 1, as for every file it leaves alone.

## Needs a decision

1. **Should `init` also need `--shared-hooks` before it removes shared lines?** When `core.hooksPath` is set in the repository's own configuration, a plain `init` that moves to the configuration still deletes the shared lines, and with them another repository's capture. This is finding 2 by another door. Seen by hand: `gitregister -C b init --no-agents` deleted all four files that `a` relied on. I left it, because the packet and 5.9 name only `uninstall` and an existing test expects it. I recommend the same rule for `init`.
2. **What should `post-rewrite` in a file cost?** It is about 26 ms over the program alone here. Either REQ-NFR-004 excepts it (it runs once per amend or rebase, not per commit), or a packet makes the copy cheaper, for example by letting the program itself pass the input on when nothing follows our lines. I recommend the packet.
3. **Is the timing comparison enough for point 16?** A real counter needs `commit_sessions` to read through something a test can wrap, which is a change in `crates/core/src/query.rs`. I recommend keeping the comparison unless it proves unsteady.

## Out-of-scope observations

- Nothing was needed in the drain's files.
- `crates/cli/src/install/git_hooks.rs` is 466 lines (532 before), still over the guideline of about 400.
- Two departures from the instructions. The hand trial's repositories were in a `mktemp -d` directory, because the hook refuses `git commit` anywhere else; it is deleted and the log is kept in `m36c-mut`. And I once ran `git checkout` on `crates/core/src/query/tests.rs` to drop my own first draft of point 16; nothing else was in that file.

# Round 2

## What changed

**Decision 1: `init` leaves shared lines too.** Without `--shared-hooks`, an `init` that would use the configuration looks at each hook in the directory that `core.hooksPath` names:

| What is there | What `init` does |
|---|---|
| Lines that work | Leaves them, puts nothing beside them, takes away this repository's own section for that hook if it has one, says where they are and which program they run. Status 0 |
| A call that a person added | The same, also with `--shared-hooks`, because `init` cannot take that call away |
| Damaged lines, or lines whose program is gone | "not possible", status 1, with the command that writes them again. Nothing is put beside them. If the hook is in this repository's configuration already, it stays there |
| No lines, or a file that is not executable, which Git does not run | Uses the configuration for that hook |

The rule is **per hook**, not for the whole repository. If the shared directory has only three of the four hooks, the fourth goes into the configuration, so nothing is missed and nothing is noted twice. 5.9 speaks of "this repository's way" as one; please say if you want it for all four at once.

| File | Why |
|---|---|
| `crates/cli/src/install/git_hooks/kept.rs` (new, to be staged) | The rule |
| `crates/cli/src/install/git_hooks.rs` | Uses it. `core.hooksPath` is no longer asked for its scope, which nothing needs now |
| `crates/cli/src/init.rs` | Says "lines" and not "configuration" when all four hooks stay |
| `crates/cli/src/doctor/hooks.rs`, `crates/cli/src/install.rs` | Where a plain `init` would change nothing, `doctor` now names `gitregister init --hooks files --shared-hooks` |
| `crates/cli/tests/cli/install/{shared,somebody,mod}.rs`, `crates/cli/tests/cli/{main,doctor}.rs` | Tests and fixtures |

**Point a.** The two fixtures that the install tests use (`World` and `Fixture`) now set `gc.auto=0` and `maintenance.auto=false` in their repositories. I did not reproduce the failure of `a_wrong_choice_stops_everything`. I checked the cause: with Git's trace on, a commit starts `git maintenance` once without the two settings and not at all with them.

**Point b, for the documentation.** With `echo gitregister hook post-commit` in the `post-commit` hook and the other three installed as files, `doctor` says `ok    git hooks    all 4 in <directory>`, although that hook notes no commit.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, on the final code)
- e2e suite: 129 passed, 0 failed, on the final code
- the command-line test program has 417 tests

**Tests added**, all in `install::shared`:

- `init_keeps_the_lines_that_another_repository_uses`
- `init_says_when_the_shared_lines_do_not_work`
- `a_shared_hook_that_git_does_not_run_is_no_way`
- `nothing_is_put_beside_a_shared_call_that_was_added_by_hand`
- `a_hook_that_the_shared_directory_lacks_goes_into_the_configuration`
- `shared_lines_that_run_the_program_on_the_path_are_a_way`

**Seen to fail before the fix:**

- `init_keeps_the_lines_…`, run once with each scope first. With `--local` the shared directory was empty afterwards. With `--global` four sections stood beside the four shared lines, so every event would have come twice.
- `init_says_when_…` failed too. Its later part, `doctor` for a hook that is there twice, was also seen to fail before its own fix.
- `a_shared_hook_that_git_does_not_run_…` and the test for a call by hand failed on the old code as well, but both then lacked a setting that silences a hint of Git, so their failure proves less.
- The last two in the list were written after the fix and not run on the old code.

**Changed expectations in existing tests:**

- `install::somebody::a_shared_directory_is_refused_until_it_is_allowed`: a plain `init --hooks config` now leaves four hooks with a `--local` setting too. It expected none.
- A test in `doctor.rs` names the Git question about `core.hooksPath` word for word, and that lost `--show-scope`.

**Mutation check** on the lines of this round: 48 mutants, 8 did not compile, 39 were caught and 1 was not (`doctor/hooks.rs:155`, a deleted `!`). `a_hook_that_the_shared_directory_lacks_…` now catches it. I then changed `doctor/hooks.rs` once more and ran its 14 mutants again: 11 caught, 3 did not compile.

**Tried by hand**, release build. `a` and `b` have `core.hooksPath` set to one directory in their own configuration, and `a` has its lines there. Repeated lines are cut; all of it is in `.work/m36c-mut/r2/trial.log`.

```
$ gitregister -C b init --no-agents
Hooks that init writes run T/gitregister, or if it is gone the gitregister on PATH.
Git hooks, as files and as lines in the hooks that are there:
  left         T/shared/prepare-commit-msg: its lines run T/gitregister for this repository too, so nothing is put beside them; 'gitregister init --hooks config --shared-hooks' takes them away from every repository that uses the directory
  …
[status 0]
files in shared: 4
$ git -C a commit -q --allow-empty -m one
$ git -C b commit -q --allow-empty -m one
events in a: 1, in b: 1
$ gitregister -C b doctor
ok    git hooks    all 4 in T/shared
$ gitregister -C b init --no-agents --shared-hooks
  added to     T/b/.git/config [hook.gitregister-prepare-commit-msg]
  deleted      T/shared/prepare-commit-msg
  …
[status 0]
files in shared: 0
$ git -C b commit -q --allow-empty -m two
events in b: 2                              (one more)
```

## Not done / known gaps

- `init --hooks config` without `--shared-hooks` also ends with status 0 when it leaves the lines, although the person asked for the configuration by name. It says so in each line.
- Without `--shared-hooks`, `init --hooks files`, and a plain `init` with a Git older than 2.54, are still refused with status 2, also when working shared lines are there already. Nothing moves away in that case, so I left it.

## Needs a decision

**Should `init` also put nothing beside a call by hand in the repository's own hooks directory?** Today a plain `init` there uses the configuration for all four, and a commit is noted twice (tried: 2 events for one commit). `doctor` says "installed twice" and offers `gitregister init`, which does not change it. The same rule would fix it, but then a script with only `echo gitregister hook post-commit` would lose the capture that the configuration gives it today (tried: 1 event). I recommend doing both together: tell an `echo` from a call first, then apply the rule. The double event is older than this packet, so I left it.

## Out-of-scope observations

- `crates/cli/src/install/git_hooks.rs` is 471 lines.
- The speed tests were not run again in release mode. The hook texts are unchanged.
