# Round 3 (2026-12-27): the memory tests in `nix build`

PACKET: M5-11-message-memory
STATUS: done
REQS: REQ-NFR-008

The two memory tests now measure in `nix build` on macOS too, and `nix build -L` is green there. Only `tests/e2e/tests/messages.rs` changed.

## What changed
- **Cause, proved with two small builds.** The `PATH` of the check phase has no `ps`, as you read it. But `/bin/ps` does not help: it runs as root (setuid), and a build by Nix on macOS may not start it ("Operation not permitted", status 126), also with the sandbox off.
- **`meter`** takes the first of these that gives a number for the test's own process: `/proc/<pid>/status`, `ps` on the `PATH`, `/bin/ps`, and `python3` asking macOS (`proc_pidinfo`), which needs no rights. `python3` is in the check inputs already, so `flake.nix` stays. In the dev shell `ps` and `python3` gave the same number for one process.
- **Nothing passes without a measurement.** If none of them gives a number, the test fails, says what it takes, and lists what each one answered. The stand-in writes one line for each Git, and `most_of` refuses an empty file, an empty line, zero and any text.

## Evidence
- `nix build -L --no-link` in `.work/accept-m511`: exit 0, the whole check phase, no test failed.
- gate: `RESULT: PASS` (`scripts/gate fast`, exit 0)
- dev shell, `cargo test -p e2e --test messages`: 4 passed, both Gits. Largest value 22,432 kB.
- tests added: `what_was_not_measured_is_no_number`
- breaks by hand, each put back: without `ps` and `python3` the clone test fails with "nothing here says how much memory a process holds. It takes /proc, or a ps that may run, or python3 on macOS"; with a process that is not there it fails with "[\"log\"] was not measured: after one Git there is no number, but 'ps: process id too large: 999999'". With `python3` as the only way, in the dev shell, it passes with 13,616 to 14,304 kB.
- `ps` elsewhere: no other test of this change uses it. `tests/e2e/tests/monitor.rs` (M3-13) does, but only for the words of a failure, so it passes without.

Your question: 78 to 80 MB for `blame` is over the packet's 64 MB, which is also the bound in the test (62,500 units of 1,024 bytes), but the packet sets that for the four rows of its table and this case, messages of 1 to 10 MB, is none of them; REQ-NFR-008 asks for fixed limits and names no number.

## Not done / known gaps
- Not run on Linux. I ran the shell line that reads `VmHWM` on a made-up status file in `sh`, `dash` and `bash`; the `/proc` of a Linux build I have not seen.
- `nix flake check` was not run; it adds the gate in a build to what `nix build` does.
- A build with the full macOS sandbox was not tried. If that forbids `python3` the question, the test fails with the sentence above.

## Needs a decision
- Whether the `blame` case above should have a bound of its own. I recommend a line in M7-5 beside item 75: it does not grow with the number of commits (60 and 180 gave the same).

## Out-of-scope observations
none

---

PACKET: M5-11-message-memory
STATUS: partial
REQS: REQ-NFR-008, REQ-QUERY-006 (also touched by tests: REQ-QUERY-002, REQ-LINEAGE-002, REQ-NFR-005, REQ-NFR-007, REQ-NFR-009, REQ-SERVE-001)

The code is complete and `scripts/gate fast` passes. It is "partial" because the end-to-end package is red in two older tests that demand what FORMATS section 8 now forbids (a subject over 4,096 bytes printed whole). The packet allows only new tests in `tests/e2e/tests`, so I left them alone. See "Needs a decision", item 1.

## What changed
- `crates/cli/src/code/message.rs` (new): what is kept of a message (`Subject`, `read`) and how commits are grouped by size (`groups`); unit and property tests.
- `crates/cli/src/code/told.rs` (new): reads messages in groups; the reader cuts while it parses, so the Git format is unchanged.
- `crates/cli/src/code/memory.rs` (new): gives the memory of a large answer back to the system on macOS (see "Needs a decision", item 2).
- `crates/cli/src/code.rs`, `code/walk.rs`: sizes from `cat-file --batch-check`; the moved parts removed; a range for `sessions` reads IDs only, no subjects.
- `crates/cli/src/{view,show,blame,resolve,log,sessions}.rs`, `show/page.rs`, `resolve/page.rs`, `log/page.rs`: `subjectIsCut`, the `…`, and a commit whose message cannot be read.
- `crates/cli/src/serve/commits.rs`, `crates/render/src/shown.rs`, `crates/render/src/html/viewer/commit.rs`: the same type is used by the viewer, so it shows both cases too.
- Tests: new `crates/cli/tests/cli/messages.rs`, `tests/e2e/tests/messages.rs`, `crates/cli/tests/json/show-cut.json`; additions in `shapes.rs`, `processes.rs`, `serve/pages.rs`, `crates/render/tests/viewer/commits.rs`.

Existing tests that I changed, all in `crates/cli/tests/cli`:
- `log.rs`, `large_messages_are_read_in_parts`: its second half demanded the host's refusal for the whole range, which acceptance 2 forbids. It now demands status 0 and every commit listed.
- `processes.rs`, `show_of_a_range_starts_the_same_for_any_number_of_commits` and `the_log_starts_the_same_for_any_number_of_commits`: one more `cat-file` in the expected list (acceptance 6).

How it behaves:
- A group is weighed at six times the sizes of its commit objects: Git prints the first paragraph twice, and a byte of another encoding becomes at most three. Up to 8 MiB are asked for together; a larger commit is asked for alone.
- A commit whose answer is over the host's 256 MiB is listed as `(its message is too large to be read)`, status 0. In JSON it has `isHere: true`, no `subject`, `mayBeIncomplete: true`. `log --agent-only` names each such commit that it leaves out.
- "The first 64 co-authors" are the first 64 different valid addresses. A repeated or invalid line does not use up a place.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, exit 0, after the last change to code and tests)
- end-to-end package: exit 101. Two tests fail: `a_long_subject_and_a_long_line` (`blame.rs`) and `a_subject_is_escaped_and_whole` (`log.rs`). Every other test passed.

Memory, acceptance 1. Largest resident memory of our process in kB, debug build, macOS. The test puts a stand-in `git` on `PATH` that asks `ps` for our process after each real Git has ended and while we still hold its answer. Git 2.56.1; Git 2.34.8 is within 120 kB in every cell.

| Messages | `log` | `show <range>` | `blame f` | `blame --json f` | `log` before |
|---|---|---|---|---|---|
| 40 short | 7,904 | 8,672 | 9,376 | 9,488 | 7,664 |
| 40 of 160,000 lines | 30,720 | 30,768 | 32,176 | 32,224 | 742,080 |
| 120 of the same, a clone | 31,488 | 31,520 | 33,040 | 33,040 | 2,212,800 |
| 40 with 150,000 co-authors | 29,616 | 29,664 | 30,576 | 30,656 | not reached: the test stopped at the row above |

The stand-in does not see the time after the last Git, so I also sampled our process with `ps` in a loop for whole runs by hand (Git 2.56.1): the second row gave 28,080 to 32,240 kB for these four commands, `show --json` and `resolve`, and 7,712 kB for `sessions`. The build from before gave 745,552 to 1,210,592 kB there. For the co-author row `log` took 29,584 kB (before 746,448) and `blame --json` 30,608 kB (before 747,104).

What a lone commit over the bound costs, sampled the same way in a repository with two messages of 306 MB and one of 198 MB: `log` 276,240 kB, `blame f` 211,680 kB, `show` of a 306 MB one 271,056 kB, `show` of the 198 MB one 202,352 kB. So a lone message can still cost up to about the host's limit of 256 MiB, one at a time.

- Processes, acceptance 6: `log -n 1` and `log -n 1000` start the same Gits, one `cat-file` more than before.
- Tests added: end-to-end `large_messages_are_held_within_a_bound`, `large_messages_of_a_clone_are_held_within_a_bound`, `a_message_that_is_too_large_to_be_read` (both Gits); cli `a_subject_is_shown_up_to_a_limit`, `a_session_is_named_behind_a_long_subject`, `a_message_that_cannot_be_read_is_said_to_be_that`, `a_filter_is_in_doubt_about_a_message_that_cannot_be_read`, `messages_are_asked_for_in_groups`, `a_commit_that_is_gone_is_not_asked_for`, `a_thousand_commits_are_measured_by_one_question`, `the_document_of_a_long_subject_is_that_of_the_example`, `messages_that_are_too_large`; unit and property `a_subject_is_kept_up_to_a_limit`, `every_subject_is_the_whole_one_cut`, `every_message_says_what_it_said_cut`, `the_first_64_co_authors_are_kept`, `commits_are_grouped_by_their_sizes`.
- Seen failing before the code: the three end-to-end tests (Git 2.56.1 only, each stopped at its first failure) and in cli `a_subject_is_shown_up_to_a_limit`, `messages_are_asked_for_in_groups`, `a_message_that_cannot_be_read_is_said_to_be_that`, `a_filter_is_in_doubt_about_a_message_that_cannot_be_read`, `a_thousand_commits_are_measured_by_one_question`, and the three changed tests. Not seen failing first: `a_session_is_named_behind_a_long_subject` (it guards old behaviour and passed), the unit and property tests, and the example, viewer and gone-commit tests, which were written with or after the code.
- mutation check: 18 breaks by hand, each put back. 16 were caught at once. Two survived (`if self.can_fetch` and the comparison of IDs in `told_at_once`, both in `told.rs`); I wrote `a_commit_that_is_gone_is_not_asked_for`, which catches both. Examples: limit 4,096 to 4,097 (`a_subject_is_kept_up_to_a_limit`), 64 to 65 and 1,024 to 1,025 (`the_first_64_co_authors_are_kept`), weight 6 to 1 and 8 to 80 MiB (`messages_are_asked_for_in_groups`), `is_unread` to false (`a_message_that_cannot_be_read_is_said_to_be_that`), the commit found by name (`a_message_that_is_too_large_to_be_read`).
- hand trial: the built binary with `env -i` in `mktemp -d` repositories: `init`, `log`, `log --json`, `log --agent-only`, `show`, `resolve`, `blame` with the 306 MB messages. All answered, and the other commits were there.

## Not done / known gaps
- The two red end-to-end tests above.
- `cargo mutants` was not run on the changed lines: `scripts/qa/mutants.sh` does not cover the `cli` package. The 18 breaks by hand stand in for it.
- Nothing was run on Linux. There the test reads `VmHWM` from `/proc`, a path that I have not seen work.
- The three new end-to-end tests took 430 s together at a load of about 46, with a debug binary.

## Needs a decision
1. Two end-to-end tests contradict FORMATS section 8. `blame.rs` `a_long_subject_and_a_long_line` wants a subject of 20,000 bytes whole, and `log.rs` `a_subject_is_escaped_and_whole` one of 5,003. I recommend subjects within the bound: `"s".repeat(4_096)` in the first (its comment "a subject has no largest length" goes too), `"word ".repeat(800)` in the second. I have not tried these edits. The cut itself is covered by the new tests.
2. `memory.rs` works around the allocator of macOS and is worth a look. With the bounds alone the second row was still at 331,216 kB and the clone at 527,872 kB, because that allocator keeps freed large blocks. In a small program of mine, 128 untouched blocks of 16 MiB, reserved and freed, pushed them out in about a millisecond a time; that is what the module does after an answer of 1 MiB or more, on macOS only. It rests on observed behaviour, not on a documented promise. The alternative is a buffer of the right size from the start, which belongs in `crates/host/src/process.rs`, closed to this packet. I recommend keeping it now and moving to that later.
3. The words and the JSON of a commit whose message cannot be read are mine; the packet left them open. FORMATS section 8 should say that `subject` can be absent while `isHere` is true.

## Out-of-scope observations
- `git blame --porcelain` repeats the first line of each message. With 40 messages of one 4 MB line, `blame` holds 188,512 kB (before 905,984), over 64 MB. The table has no such row. The answer comes from the `blame` form that the packet does not let me change.
- The drain reads no messages with `%B`, but it reads up to 10,000 reflog entries with `%gs`, and Git writes the whole first line of a message there: one commit with a line of 3 MB made a reflog of 3 MB. I read the code and did not measure the drain.
- The bound for co-authors is applied in `cli` by reading each line through `core`, which repeats the limit of 64 sessions; a property test holds the two together. `core::message::read` could take the bound itself; `crates/core` was not in the file list.
- `git rev-parse` and `git rev-list` for `main~39..main` themselves took 180 to 185 MB on the second row. That is Git's memory, not ours.

---

# Round 2 (2026-12-27)

PACKET: M5-11-message-memory
STATUS: done
REQS: REQ-NFR-008, REQ-QUERY-006 (also touched by tests: REQ-QUERY-002, REQ-QUERY-003, REQ-LINEAGE-002, REQ-NFR-005, REQ-NFR-007, REQ-NFR-009, REQ-SERVE-001)

Round 2. `memory.rs` is gone, every row of the table is now under 18 MB without it, and the fast gate and the whole end-to-end package pass.

## What changed
Since the first report:
- `crates/cli/src/code/memory.rs`: deleted. It is still in the index of the copy ("AD" in `git status`), because I do not touch the index; the patch has to leave it out.
- `crates/host/src/host.rs`: one new call, `Host::git_into(repo, args, stdin, &mut Vec<u8>) -> Result<i32, HostError>`. What Git prints takes the place of what is in the buffer, whose memory is used again. It gives the exit status; what Git prints as errors is lost. It has a default that goes through `git`, so the hosts in memory needed no change.
- `crates/host/src/process.rs`, `real.rs`: `git` and `git_into` share one way of running Git, which reads into a buffer. The limit, the threads, the rules for commands and the results of `git` are the same. Questions to the Git that is kept open for the store (`reader.rs`) still answer in memory of their own; `git_into` hands that on.
- `crates/cli/src/code.rs`, `code/told.rs`, `code/message.rs`: `Code` owns the buffer for the whole command. It gets room for the weight of the group before Git starts, at most the host's limit and one byte, and goes back to nothing after an answer that needed more than 8 MiB.
- `tests/e2e/tests/blame.rs`, `a_long_subject_and_a_long_line`: keeps its 20,000 bytes and demands 4,096 bytes with `subjectIsCut` in the document, and the `…` in `show`, because `blame` prints no subject as text. The comment about no largest length is gone.
- `tests/e2e/tests/log.rs`, `a_subject_is_escaped_and_whole`: a subject of 4,003 bytes.
- Test support: `crates/cli/tests/cli/machines.rs` notes the buffers, and `hook/inside.rs` fills the new field.

The rest is as in the first report.

## Evidence
- gate: `RESULT: PASS` (`scripts/gate fast`, exit 0, after the last change to code and tests)
- end-to-end package: exit 0, no test failed.

Memory, acceptance 1. Largest resident memory of our process in kB, debug build, macOS. "Test" is the end-to-end test with its stand-in `git` (Git 2.56.1; Git 2.34.8 is within 100 kB in every cell). "Run" is my own sampling with `ps` in a loop over the whole run (Git 2.56.1).

| Messages | | `log` | `show <range>` | `blame f` | `blame --json f` |
|---|---|---|---|---|---|
| 40 short | test | 4,544 | 4,736 | 4,880 | 4,976 |
| | run | 4,496 | 4,640 | 4,800 | 4,992 |
| 40 of 160,000 lines | test | 12,960 | 13,136 | 13,264 | 13,360 |
| | run | 12,864 | 13,088 | 13,216 | 13,360 |
| 120 of the same, a clone | test | 13,728 | 13,888 | 14,176 | 14,304 |
| | run | 13,680 | 15,360 | 14,192 | 14,336 |
| 40 with 150,000 co-authors | test | 11,280 | 11,440 | 17,632 | 17,712 |
| | run | 11,232 | 11,456 | 17,616 | 17,680 |

With the module, the largest cell was 33,056 kB (Git 2.34.8).

Beside the table, sampled over whole runs:
- Messages of different sizes, 1 to 10 MB, each read alone: `log` 48,368 kB and `blame f` 78,064 kB for 60 commits, 49,984 and 80,112 kB for 180. So `blame` goes over 64 MB there, but it does not grow with the number of commits. No row of the table is like this. I did not find out what holds the difference between `log` and `blame`.
- `show` with 40 IDs as arguments, where no size is asked first: 15,136 kB for the second row, 13,472 kB for the co-authors.
- A lone commit over the bound: `show` 268,480 kB for a message of 306 MB, which cannot be read, and 199,600 kB for one of 198 MB. `log` over both kinds took 266,672 kB. That is one answer of at most 256 MiB, as before.

- tests added in this round: host `an_answer_is_put_into_the_buffer_of_the_caller`, `an_answer_in_the_buffer_of_the_caller_has_a_limit`; unit `a_buffer_is_used_again`; `messages_are_asked_for_in_groups` also checks the room of each buffer, and `commits_are_grouped_by_their_sizes` the weights.
- seen failing before the code: `an_answer_is_put_into_the_buffer_of_the_caller` and `messages_are_asked_for_in_groups`. The limit test passed already with the default form. `a_buffer_is_used_again` was written with the code. The two end-to-end tests failed in their old form; I did not see their new form fail.
- mutation check: 8 more breaks by hand, each put back.
  - Host form: the buffer not emptied, and a new buffer in the place of the caller's (both `an_answer_is_put_into_the_buffer_of_the_caller`); the limit one byte higher (`an_answer_in_the_buffer_of_the_caller_has_a_limit`).
  - Reader: room for 0 bytes (`messages_are_asked_for_in_groups`); always a new buffer, and not emptied (`a_buffer_is_used_again`); a wrong weight (`commits_are_grouped_by_their_sizes`).
  - Leaving out the call that makes the buffer small survived. I made `messages_are_asked_for_in_groups` stricter, and it catches it now.
- hand trial: the built binary with `env -i` in `mktemp -d` repositories: `log`, `log --agent-only`, `show`, `show --json`, `blame`, with the 306 MB messages. All answered as FORMATS section 8 says.

## Not done / known gaps
- Nothing was run on Linux.
- The breaks by hand of the first round were not repeated; the lines they broke in `message.rs` (`groups`) and `told.rs` changed in part, and the tests that caught them are still there and pass.
- The three memory tests took 204 s together at a load of about 43, with a debug binary.

## Needs a decision
none

## Out-of-scope observations
none beyond M7-5 items 75 to 77
