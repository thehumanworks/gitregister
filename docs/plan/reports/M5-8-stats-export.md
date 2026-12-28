PACKET: M5-8-stats-export
STATUS: partial
REQS: REQ-QUERY-007, REQ-QUERY-008, REQ-PRIV-004, REQ-PRIV-005 (also touched: REQ-CAPTURE-010, REQ-LEDGER-002, REQ-QUERY-004, REQ-QUERY-006, REQ-NFR-005, REQ-NFR-007, REQ-NFR-008, REQ-NFR-009, REQ-STORE-004)

# Round 3 (2026-12-28)

Points 1 to 7 and 9 are built, but for one attribute case that cannot be closed inside the file list (first item under "Not done"). Rounds 2 and 1 follow below; where they differ, this part counts.

## State at the pause (2026-12-28)

**Finished and checked.** Points 1 to 7 and 9 of round 3: code, tests and mutation check. One attribute case cannot be closed inside the file list (first item under "Not done"). Checked, each started after the last edit of code or tests unless said otherwise:
- gate on macOS: `RESULT: PASS`; gate on Linux: `RESULT: PASS` (ended 02:08);
- the whole end-to-end package on macOS with both Gits: 453 passed, 0 failed. It ran before the last edit, which changed one host test (`crates/host/tests/transport/environment.rs`) and no product code.

**Changed and not yet checked.** The whole end-to-end package has not run on Linux in round 3. Nothing else is open.

**Half done.** Nothing. No file is half written.

**What was running when I stopped.** `scripts/remote` with the end-to-end package, started 02:08. At 02:34 it was still waiting for its turn on the build machine: no test had begun. I stopped my local process (55262) with `kill`; the script said that the command on the build machine was stopped too. Nothing of mine runs any more.

**The next three steps for a fresh agent:**
1. Run the end-to-end package on Linux from this copy, alone: `scripts/remote -- nix develop -c bash -c 'cargo build -q --workspace && GITREGISTER_TEST_OLD_GIT=$GITREGISTER_OLD_GIT cargo test -p e2e --no-fail-fast'`. 453 tests are expected to pass. Write the result into the table of runs below and set STATUS to `done`.
2. Get the architect's answer to the first item under "Not done" (`info/attributes` inside the store) and to "Decisions I took".
3. The architect stages the three new files (named under "What changed"), puts the fourth command into ARCHITECTURE §7.1, and has the round audited again.

## What changed

1. **Binary by content.** The patch is asked of the store, which sees the objects of the code repository for these exact arguments. The host refuses the form on the code repository now. `GIT_ATTR_NOSYSTEM=1` is set for every command on the store.
2. **Failures in a row.** A success starts the count of 200 again. `export` and `stats` each say in one sentence what Git could not give, in another what it was not asked for any more, and in a third where a shallow clone ends.
3. **A true root** is compared with nothing. The clone's own list (`shallow`) also has a true root when that is exactly as deep as the clone (seen with both Gits), so a listed commit counts as an end only when its object names a parent.
4. **`GIT_DIFF_OPTS`** is taken out for every command on the code repository, so it cannot change the patches of `resolve` either.
5. **A register over its limit** is tried whole once a run, and the old one is given back before a new one is read.
7. **Private sessions** are left out (`crates/cli/src/export/private.rs`): the marks come from `sync::there::states`, the answer from `register_core::sync::effective`, both called. What a private session started is not reached through it.
9. `Run::states` calls the new free function `states`; nothing else changed in `sync`, and none of its tests did.

`export.rs` had 419 lines and has 364: looking at the sessions moved to `export/looked.rs`.

**To stage for Nix (new files):** `crates/cli/src/export/looked.rs`, `crates/cli/src/export/private.rs`, `crates/cli/tests/cli/exported.rs`. `scripts/remote` shows as changed because you replaced it.

**For ARCHITECTURE §7.1, the fourth command that sees both,** on the store with `GIT_ALTERNATE_OBJECT_DIRECTORIES` naming the code repository's objects, and only with these arguments in this order:

```
-c core.attributesFile=/dev/null -c attr.tree= diff-tree --stdin --root -r -p --unified=0 --inter-hunk-context=0 --find-renames=50% -l1000 --diff-algorithm=myers --indent-heuristic --no-ext-diff --no-textconv --no-color --no-relative --src-prefix=a/ --dst-prefix=b/ --submodule=short --ignore-submodules=none
```

`attr.tree=` is one setting more than you approved. Without it Git 2.56 follows an `attr.tree` in the store's own configuration (break N4). The code repository's list of allowed `diff-tree` forms is back to three.

## Evidence

| Run | Result |
|---|---|
| gate on Linux, first (started 00:01) | `RESULT: FAIL`: `environment::only_transport_commands_reach_the_objects_of_both` in `crates/host/tests/transport/environment.rs`. My fault: that test lists the exact variables of the commands on the store, and `GIT_ATTR_NOSYSTEM` was new. The test expects it now for the store and still not for the code repository |
| gate on macOS, after that edit | `RESULT: PASS` |
| gate on Linux, after that edit (ended 02:08) | `RESULT: PASS` |
| end-to-end package, macOS, both Gits, before that edit | 453 passed, 0 failed |
| end-to-end package, Linux | not run: stopped at the pause while it waited |

The two tests outside the packet that failed on Linux in round 2 passed in the green Linux gate. I did not look for the cause of either.

**Attributes.** e2e `binary_is_what_the_content_says`, each case with Git 2.56.1 and 2.34.8, SHA-1 and SHA-256. The commit has a text file, a file with a NUL byte now, and one with a NUL byte before. In each case the output is the same in every byte as without the case, and `why` names the same session:

| Case | Result |
|---|---|
| `*.lock -diff` or `binary`, with `*.dat diff`, in: an uncommitted `.gitattributes`, `info/attributes`, `core.attributesFile` | no change |
| the same, committed later (the auditor's trial, with `-diff`) | no change |
| a driver with `diff.<name>.binary` true, and false | no change |
| `core.bigFileThreshold=5`; `GIT_DIFF_OPTS=-u3` | no change |
| `attr.tree` in the user's configuration; `GIT_ATTR_SOURCE` | no change |
| `.gitattributes` in the tree that the store's `HEAD` names; the store's own `attr.tree` | no change |
| `info/attributes` inside the store | **changes the record: not closed** |

**Clones after the move to the store:**
- A clone with `--filter=blob:limit=1k` of 220 commits, every second one unreadable: exactly those 110 have `patchNotRead`. Git asked no remote: the clone's `uploadpack` program leaves a mark, there was none after `export`, and a plain `git cat-file` afterwards did leave one.
- With `--filter=blob:none` nothing can be read: 194 commits "could not be read" and 26 "not asked any more", after 200 failures.
- Shallow, with an orphan root merged, at the depth of the root and one deeper: only the real end has `patchNotRead`, for `export` and `stats`, and the note has no `git show`.

A partial clone needs the newer Git; the old one is refused there, as before.

**Measurement of point 5** (Mac, release builds, 1,000,004 files in the ledger). I built the code of round 2 again and ran both on one fixture, twice each, in turns. The machine was not idle: others kept the load between 21 and 32 on 28 cores.

| Linked commits | Round 2 | Now |
|---|---|---|
| 50 | 7.1 and 7.5 s, 909 and 1,027 MB | 6.8 and 8.2 s, 840 and 874 MB |
| 500 | 33.7 and 37.3 s, 1,682 and 1,625 MB | 16.2 and 15.3 s, 870 and 892 MB |

The output is the same in every byte. Memory no longer grows with the range. The auditor saw 548 MB for 50 commits; on my fixture the old code takes more too, and I did not look for the reason.

**The ten breaks of the audit,** put back with the auditor's own edit, one at a time, and restored:

| Break | Fails now |
|---|---|
| 07 a run not looked at in every call | core `a_run_that_was_not_looked_for_everywhere` |
| 15 no note for newer records | cli `exported::a_commit_with_a_newer_link` |
| 17 no note for a shallow clone | e2e `where_the_history_of_a_clone_ends` |
| 18 no note when the search was ended; 20 one question of names | cli `exported::many_long_names` |
| 19 a patch over 64 MiB is read | cli `exported::a_patch_that_is_too_large` (64 MiB is read, one byte more is not) |
| 21 `stats`: unreadable author | cli `exported::a_commit_that_says_nothing` |
| 22 `stats`: unknown classes | cli `exported::a_class_that_is_not_known` |
| 24 a newer transcript counts as damaged | cli `exported::a_transcript_of_a_newer_version` |
| 28 the tip taken anew in each piece | cli `exported::the_first_commit_of_a_long_range` |

None needed a hook in the code.

**Mutation check of the new code,** 19 breaks by hand; all are caught now:

| Break | Fails |
|---|---|
| `GIT_ATTR_NOSYSTEM` not set; `GIT_DIFF_OPTS` let through | host `no_variable_changes_a_patch` |
| every `diff-tree` on the store sees both | host `the_lines_of_commits_are_asked_of_the_store` |
| no `attr.tree=` | e2e `binary_is_what_the_content_says` |
| a success does not start the count again | cli `a_success_starts_the_count_again`, e2e `many_commits_without_their_lines` |
| every listed commit is an end; none is | e2e `where_the_history_of_a_clone_ends` |
| a register that is too large is tried again | cli `a_register_that_is_too_large_is_tried_once` |
| only a session's own mark counts; nothing above is read of a large register; no limit of what is above; one more | cli `a_mark_above_a_session` |
| a private started session is reached; a private linked one stays; a commit without a link has a record | e2e `a_private_session_is_not_exported` |
| an unreadable mark is none | e2e `a_mark_that_cannot_be_read_is_one` |
| "not asked" said as "not given", in `export` and in `stats` | e2e `many_commits_without_their_lines`, cli `git_can_fail_so_often` |

Three were not caught at first. The two about the limit led to a case in the test (one session that states 101 parents). The third, a second condition in `looked_at`, could never be reached, so I took the condition out.

**Seen failing before the code:** the seven new or changed tests of `tests/e2e/tests/export.rs`. The tests in `exported.rs` and the new host and core tests were written after the code; the breaks stand in for that.

**One old test changed:** `changes::git_can_fail_so_often` expected "1,500 commits could not be compared". It now expects 191 that could not be and 1,309 that were not asked for. That is D97 point 2, not a weaker test: the 200 calls are still counted.

## Not done / known gaps

- **`info/attributes` inside the store changes a record.** Trial with both Gits: `*.lock -diff` in `.git/register/store.git/info/attributes`, and the file is gone from the record. Git reads that file before all others and has no option against it. The store is made without the file, and no fetch or push writes it, so only somebody who works inside `.git/register` can put it there.
- **A text file of more than 512 MiB** should still be called binary, by its size: that is Git's own default for `core.bigFileThreshold`. Not tried. Its commit then has a record without the file and without a note.
- **Git 2.43 to 2.45**, where I expect attributes to be read from the `HEAD` of a bare repository, was not run: neither is on this machine. `-c attr.tree=` is meant for them; I tested it with 2.34.8 and 2.56.1 only.

## Decisions I took, for you to confirm

- **A session with its own `allow` below a private one** follows `effective`: with a link of its own it is exported, and the private session is not named. Without a link of its own it is left out, because its record would have to say which session started it.
- **More than 100 sessions above one, or 100 levels,** count as private. It bounds the work for a hostile register, and applies only when this clone has a mark.
- **The sentence about private sessions** is: "3 sessions were left out, with their links: they are private here, or one that is started them. 'gitregister allow <session>' brings one back." The help of `export` says: "What 'private' marked is left out, with what it started."

## Out-of-scope observations

None new.

# Round 2 (2026-12-27)

The decisions of "After round 1" are built. The first round's text follows below under "Round 1"; where the two differ, this part counts.

## What changed

- **Decision 1:** `tests/e2e/tests/commands.rs`, the one line.
- **Decision 2, sub-agents:** a session that a linked one started owns its runs, with its own `url` and model, and `metadata.gitregister.startedSessions` names it with `of`.
  - `crates/cli/src/why/sessions.rs` (new): which sessions are looked at for a commit, what the store has of them, and the entries of a transcript. The code came out of `why.rs` and `why/search.rs`, and both commands use it. Nothing of it is copied.
  - `crates/cli/src/why/tree.rs`: `ask` takes several files at once; `why` asks about one, `export` about many. My second tree parser and `export/transcripts.rs` are gone.
  - `crates/cli/src/export.rs`, `export/notes.rs` (new, the sentences on standard error); `crates/core/src/agent_trace.rs`: a session is tied to the commit by links or by the session that started it.
  - `crates/cli/src/table.rs`: the help of `export` says "of a linked session, or of one that it started".
- **A fault of round 1, found with a new test and fixed:** a capture that replaced a snapshot after the store was looked at and before the transcript was read made that session's lines `unknown`, with the note that there is no transcript. It is read again now, up to three times, as in `why`.

What `why` prints did not change: none of its tests was touched, and all pass.

**To stage for Nix:** `crates/cli/src/why/sessions.rs` and `crates/cli/src/export/notes.rs` are untracked; `crates/cli/src/export/transcripts.rs` is deleted but still in the index from your `git add -A`.

## Evidence

All of these started after the last edit of code or tests.

| Run | Result |
|---|---|
| gate on Linux, first | `RESULT: FAIL`: `install::rewritten::commits_that_wait_for_a_transcript_pass_the_session_on` (`rewritten.rs:125`, 6 commits still waiting instead of 0); 1042 others of that target passed |
| gate on Linux, repeated on the same code | `RESULT: FAIL`: `sync::went::a_sync_whose_register_goes_says_that_there_is_none` (`went.rs:189`); 1042 others passed, the first run's test among them |
| gate on macOS | `RESULT: PASS` (ended 20:53) |
| Linux, what the gate had not reached | all pass: every other package but `e2e`, and the unit tests of the CLI |
| end-to-end package with the old Git as well | macOS 447 passed, 0 failed; Linux 447 passed, 0 failed |

**The Linux gate is not green, and I have not made it so.** What I know of the two failures:
- `commits_that_wait_for_a_transcript_pass_the_session_on` is one of the three hook tests that M4-4a, round 6 point 8, lists as failing now and then on Linux. Run with only the other test beside it, it failed there in 1 of 2 runs, and on macOS in 0 of 6. My diff touches no hook or drain code.
- `a_sync_whose_register_goes_says_that_there_is_none` is in no list that I found. It failed once, and passed in the first gate and in both runs of the two tests alone. At call 209 of 442 of `sync origin`, `git fast-import` ended with status 128 and `sync` said so, instead of "this repository has no register yet". **I do not know the cause.** The machine had a load of about 30 and, a little later, 5 GB of disk left (99% full). That can be the reason, but I did not show it. My diff changes no code of `sync`. I did not run the test on `dev` without my changes.
- `scripts/qa/test.sh fast` stops at the first target that fails, so neither Linux gate reached `core`, `host`, `kernel` and the others. That is why I ran them on their own.

**The full disk of the Mac:** the macOS gate that round 1 names ended at 16:26, inside the window, so it does not count. I began it again at 16:40 and stopped it when round 2 came. The macOS gate above replaces it.

| What | Test | Result |
|---|---|---|
| A sub-agent's lines are `ai` with its `url` and model, `startedSessions` has it, `why` names the same session for each line; a withdrawn pair stands; a missing transcript is said | e2e `the_lines_of_a_sub_agent` | pass |
| The reference records, now with a commit that has lines of a sub-agent and of one that this one started | e2e `the_records_are_those_of_the_example` | pass |
| Order, `of`, no part in `tool` or `timestamp`, place among the keys | core `a_session_that_a_linked_one_started` | pass |
| Three levels and no more; sessions of one commit are not looked at for another | cli `whose_sub_agents_are_looked_at` | pass |
| The ledger is read whole once for 120 commits | cli `the_register_is_read_once` | pass |
| A register that is too large, or has records of a newer version | cli `a_sub_agent_that_may_be_missing`, `a_large_register_is_read_in_parts` | pass |
| A capture or a withdrawal at any point meanwhile | cli `a_capture_during_the_export_is_waited_out`, `a_link_that_is_withdrawn_meanwhile` | pass |

**The reference files** come from my Python script, which knows the words of FORMATS §9 and takes only commit IDs. I added the record of the new commit from your new text (each file has four records now). The SHA-1 file was written before the code for it existed, and the program's output agreed with it in every byte at the first comparison. The SHA-256 file is the same script with the other commit IDs, which I took from the failing test's output.

**Seen failing before the code:** core `a_session_that_a_linked_one_started`, e2e `the_lines_of_a_sub_agent` and the reference records, cli `a_capture_during_the_export_is_waited_out`. The other cli tests of the table were written after the code; the breaks stand in for that.

**Mutation check.** `cargo mutants` on the changed functions of `agent_trace.rs`: 15 mutants, 9 caught, 6 do not compile, none missed. By hand, from a green baseline, each put back (checksums compared):

| Break | Red |
|---|---|
| a withdrawn pair is looked at all the same | e2e `the_lines_of_a_sub_agent` |
| no limit of levels; no started session at all | cli `whose_sub_agents_are_looked_at` |
| the ledger read for every hundred commits | cli `the_register_is_read_once` |
| sessions not ordered by their start | cli `the_session_that_is_named` |
| a link withdrawn meanwhile loses its session | cli `a_link_that_is_withdrawn_meanwhile` |
| a started session counted as a linked one in the note | e2e `the_lines_of_a_sub_agent` |
| no note for a register that is too large; none for newer records | cli `a_sub_agent_that_may_be_missing` |
| not looked at again after a capture, at either of the two places | cli `a_capture_during_the_export_is_waited_out` |
| a part of a large ledger used for other commits | cli `a_large_register_is_read_in_parts` (written after this break was not caught) |
| the tool taken from started sessions too; `startedSessions` ordered by `of` | core `a_session_that_a_linked_one_started` (made stricter after the second was not caught) |
| a name asked of Git twice | **nothing**: the answer is the same, only the command is longer |

## The code against FORMATS §9 as you wrote it

I found no difference in the bytes. Four places where the text leaves room, with what the code does:
- **"the first commit of the range"** is the first that `rev-list` gives, so the newest one, as in `why`.
- **`of`** can name a session that is nowhere else in the record: when a started session that owns no run started the one that does. The record then does not show how that one hangs on a link.
- **`patchNotRead`** also stands for a commit at which a shallow clone's history ends, because Git would show its whole tree as added.
- **`tool`** is left out when one linked session has a version and another has none: they do not agree.

ARCHITECTURE §5.7 `export` still says "a writing call of a linked session"; it needs "or of one that it started".

## New limits that a person can meet

- "of the sessions that the linked ones started, 1 has no transcript here that can be read, so no line is said to be its own."
- "the register is too large to be read whole, so the sessions that the linked ones started were not looked at."
- "The register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything." `export` says it now wherever `why` would.
- `export` reads the whole ledger once and holds it to its end, as `why` does for its one answer. I did not measure this on a large register.

## The two `diff-tree` forms for ARCHITECTURE §7.1

- `stats`: `git -c core.fsmonitor=false diff-tree --stdin --root -z --name-status --no-renames --ignore-submodules=none`, with a commit ID on each line
- `export`: `git -c core.fsmonitor=false diff-tree --stdin --root -r -p --unified=0 --inter-hunk-context=0 --find-renames=50% -l1000 --diff-algorithm=myers --indent-heuristic --no-ext-diff --no-textconv --no-color --no-relative --src-prefix=a/ --dst-prefix=b/ --submodule=short --ignore-submodules=none`, with a commit ID and that of its first parent on each line (a root commit: its ID alone)

## Not done / known gaps

- A green gate on Linux (see Evidence).
- `crates/cli/src/export.rs` has 419 lines, a little over the 400 of the skill.
- Not verified, as in round 1: speed and memory on a large history, another program that reads the records, a real transcript, `scripts/gate full`, `nix build`.

## Needs a decision

1. **The Linux gate.** Is the packet taken with the two failures above, or should it wait? I recommend taking the hook test as M4-4a's, and running `sync::went` on `dev` alone on a Linux machine with free disk before anybody calls it chance.
2. The three sentences above for FORMATS §9 (`the first commit of the range`, `of`, the shallow end) and the one for ARCHITECTURE §5.7 are proposals.

## Out-of-scope observations

- The unquoting of a path in `core::patch` still repeats that of `core::blame`, which is not on the list.

# Round 1

`stats` and `export --format agent-trace` are built as designed and their own tests pass. The status is `partial` for one reason: one test of the end-to-end package is red, `an_unknown_command_or_option_is_refused_with_the_nearest_name`, and its file is not on the packet's list ("Needs a decision", 1).

## What changed

Core (pure):
- `crates/core/src/patch.rs`: reads what `diff-tree -p` prints. It gives runs of added lines or refuses the patch with a line number.
- `crates/core/src/stats.rs`: the counting and its order.
- `crates/core/src/agent_trace.rs`, `agent_trace/search.rs`: writes a record; finds the session of every run of a commit with the rules of `core::written`.

Host:
- `crates/host/src/code_commands.rs`: two exact forms of `diff-tree` are allowed, names of the top directory and added lines. Nothing else was opened.

CLI:
- `crates/cli/src/stats.rs`, `export.rs`, `export/transcripts.rs`, `export/tree.rs`, `code/changes.rs`, and the wiring in `code.rs`, `lib.rs`, `table.rs`. Both commands stand after `why` in the help.

Tests: `crates/core/tests/{patch,stats,agent_trace}.rs`, `crates/cli/tests/cli/changes.rs`, `crates/cli/tests/json/stats.json`, `tests/e2e/tests/{stats,export}.rs`, `tests/e2e/fixtures/agent-trace-{sha1,sha256}.jsonl`. Existing tests changed because there are two more commands: `table.rs`, `ranges.rs`, `went.rs`, `went/history.rs`, `shapes.rs`, `outcome.rs` (it used `stats` as a word that is no command; now `statuz`). `machines.rs` got one more way for Git to answer, so `hook/inside.rs` names the field.

New files that are not literally on the list, each a submodule of a listed one: `agent_trace/search.rs`, `code/changes.rs`, `export/transcripts.rs`, `export/tree.rs`. `scripts/remote` in the diff is the architect's.

**To stage for Nix** (untracked): `crates/cli/src/{export.rs,stats.rs,export/,code/changes.rs}`, `crates/core/src/{agent_trace.rs,agent_trace/,patch.rs,stats.rs}`, and the new test files and fixtures above. I did not run `nix build` or `nix flake check`.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`), on Linux and on macOS, each started after the last edit of code or tests. An earlier Linux run of the same day also passed; it began before some tests were added and with the old `scripts/remote`, so it is not the one that counts
- end-to-end package on macOS, with the old Git as well: 445 passed, 1 failed (the test above)
- end-to-end package on Linux, with the old Git as well: 445 passed, 1 failed (the same)

| Acceptance | Test | Result |
|---|---|---|
| 1. Reference record | e2e `the_records_are_those_of_the_example`, SHA-1 and SHA-256. The files were made by a Python script from the words of FORMATS §9; it took only the commit IDs from the repository. The first comparison agreed in every byte, for both. `id` is recomputed in the test | pass |
| 2. `ai`, `unknown`, no transcript, no `human`, no prompt or title | e2e `who_wrote_the_lines` | pass |
| 3. Binary, deletion, rename, root, merge, no final line end | e2e `every_kind_of_change` | pass |
| 4. Patch parser | core `any_bytes_are_read_or_refused`, `any_patch_gives_its_lines`, `every_kind_of_change`, `what_is_no_patch_is_refused`, `a_patch_has_a_most_of_runs` | pass. The suite has no patch fixtures of its own; the cases are patches that Git 2.56.1 printed, and the e2e tests run the parser on real output |
| 5. `stats` whole, text and `--json` | e2e `the_numbers_of_a_history` (two authors, two agents, a merge, 25 directories) | pass |
| 6. Footprint | every run in both e2e files goes through `register_watched` | pass |
| 6. e2e package | all but one test, see above | **red** |

Seen failing before the code: the tests of core against stubs (all but the any-bytes test, which a stub that refuses everything passes), the host test. **Not seen failing first:** the tests in `cli/changes.rs` and the e2e tests were first run after the product code was written; the breaks below stand in for that. One of them did find a fault: a patch of a commit that nobody asked about was passed over in silence, and is now an error.

### Mutation check
`cargo mutants` on the four new core files: 242 mutants, 151 caught, 74 do not compile, 17 missed. I added tests for 15 of them and ran those functions again: 47 mutants, 41 caught, 4 do not compile, 2 missed. The two are equivalent in what they answer, for `verification/mutants-accepted.txt` if you agree; they only skip work, and `written` decides afterwards:
- `crates/core/src/agent_trace/search.rs:216:24: replace && with || in Texts<'j>::have_start`
- `crates/core/src/agent_trace/search.rs:216:20: replace > with >= in Texts<'j>::have_start`

Breaks by hand in the CLI, each put back (checksums compared):

| Break | Red |
|---|---|
| sessions ordered by name and not by start | cli `the_session_that_is_named` |
| the tree of the range's first commit not asked | the same |
| a patch of another commit passed over | cli `an_answer_that_is_none` |
| a transcript read for a commit without added lines | cli `a_transcript_is_read_once` |
| an unreadable patch blamed on all commits asked with it | cli `a_patch_that_cannot_be_read_spoils_no_other` |
| the commit's time ignored; the call's time ignored; a failed call taken | cli `a_call_that_failed_or_came_too_late` |
| the end of a shallow history taken for a root commit, in `export` and in `stats` | e2e `a_clone_without_the_lines`, `what_may_be_missing_is_said` |
| a symbolic link taken for a file | unit `what_git_prints_of_a_tree` |
| no end to Git's failures | cli `git_can_fail_so_often` |
| the question not halved | the run did not end well (no test named; it goes round for ever) |
| commits that only name a session not counted | e2e `the_numbers_of_a_history` |
| merges given to `diff-tree` in `stats` | **nothing**: Git prints nothing for a merge there, so the answer is the same |

In my first round of breaks a wrong setting of mine made three e2e tests fail always, so its results counted for nothing. I repeated them against a green baseline; four breaks were then not caught, and `a_patch_that_cannot_be_read_spoils_no_other` and `a_call_that_failed_or_came_too_late` were written for them.

## Limits that a person can meet

- `export`, a commit whose patch is over 64 MiB, has over 1,048,576 runs, or cannot be made: a record with `files` empty and `patchNotRead`, and "the lines of 1 commit could not be read here, so its record has no files and 'patchNotRead'. 'git show <id>' says more."
- `export`, over 4 GiB of comparisons or over 64 questions about paths for one commit: "the search for who wrote the lines of 1 commit was too long and was ended, so more of them are 'unknown' than have to be. The first is <id>."
- `export`, no transcript: "1 linked session has no transcript here that can be read, so no line is said to be its own. 'gitregister show <commit>' says why."
- `stats`, over 16 MiB of different names: status 2, "the authors and the directories of '<range>' have too many different names: more than 16.0 MiB. Name a shorter range."
- `stats`, a commit that Git cannot compare: "1 commit could not be compared with the one before, so its paths are not counted. 'git show' of one of them says why."
- `stats`, a shallow clone: "This shallow clone does not have what 1 commit was made from, so its paths are not counted."
- Both: after 200 failures Git is not asked again in this run, and the rest counts as not read.
- Both, in a partial clone with a Git that cannot be told not to fetch: status 2.
- The limits of the walk are those of `log`.

The packet says "at most the host's answer limit" for a patch. I took 64 MiB, which is lower, because what is kept of a patch takes more memory than the patch.

## Not done / known gaps

- The red test above.
- A run that two calls wrote together, or that a person changed in one line, is `unknown` as a whole, since FORMATS §9 has the run as its unit. New files written by one call and edited by a second one before the commit are the common case of this.
- In a clone without blobs a commit that only deletes a file gets `patchNotRead`, because Git needs the old blob.

Not verified: speed and memory on a large history (nothing was measured); that another program reads the records; a real transcript of an agent; `scripts/gate full`.

## Needs a decision

1. **`tests/e2e/tests/commands.rs`, line 167**: `statsu` is now nearest to `stats`, which is right, and the test expects `status`. Changing `(&["statsu"], "status")` to `(&["statsu"], "stats")` makes the package green. The file is not on my list, so I left it.
2. **Sub-agents.** FORMATS §9 names a commit's linked sessions only. `why` also looks at the sessions that these started. I built §9 as written, so lines of a sub-agent without a link of its own are `unknown` in an export while `why` names the session. Recommendation: let §9 follow `why`; it needs a rule for the `metadata.links` of such a session.
3. **Proposals for FORMATS §9:**
   - `metadata.gitregister.patchNotRead`: `true`, after `links`, only when the added lines could not be read; `files` is empty then.
   - `metadata.gitregister.pathNotUtf8`: `true`, at the same place, only when a path in `files` is not UTF-8 and has the replacement character. The two never stand together.
   - `tool` without `version` when no session's entry has one.
   - Of several sessions with a call that holds a run, the one that began last owns it, as in `why`.
   - A path of a call is compared with the files of the commit and of the first commit of the range.
4. **ARCHITECTURE**: §7.1 needs the two forms of `diff-tree` (`TOP_PATHS` and `ADDED_LINES` in `crates/cli/src/code/changes.rs`), §7.5 the two commands.

## Out-of-scope observations

- `export/tree.rs` and `export/transcripts.rs` repeat parts of `why`, and the unquoting of a path in `core::patch` repeats that of `core::blame`. Those files were not on my list; a small packet could join them.

Round 2 ended with a red gate on Linux: the gate on Linux failed twice on the same code, each time in one test outside this packet (`install::rewritten::commits_that_wait_for_a_transcript_pass_the_session_on`, known from M4-4a; `sync::went::a_sync_whose_register_goes_says_that_there_is_none`, cause unknown). It passes on macOS.

GATE-BLOCKED: paused by the owner before the gate
