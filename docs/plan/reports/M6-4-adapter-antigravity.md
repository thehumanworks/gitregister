PACKET: M6-4-adapter-antigravity
STATUS: done
REQS: REQ-CAPTURE-004, REQ-CAPTURE-003, REQ-CAPTURE-005, REQ-CAPTURE-006, REQ-CAPTURE-010, REQ-LINK-008, REQ-PRIV-004, REQ-REDACT-001, REQ-QUERY-001, REQ-NFR-006, REQ-NFR-008 (each for the new format)

## What changed

The reader, `crates/adapters/src/antigravity/`:
- `mod.rs`: the table of the fields that are read, the assumption about pairs, and the entries.
- `order.rs`: what each line is. Both passes over a file use it, so they cannot disagree.
- `index.rs`: the first pass: title, first prompt, and the line of each result.
- `place.rs`: what the path says: `session_of_path`, `client_of_path`, `full_beside`.

The common interface of `crates/adapters` (`known.rs` is new; `lib.rs`, `format.rs`, `facts.rs`, `error.rs`):
- `Known { session, path, directory }`, each an `Option<&str>`: what is known of a file from outside its bytes. `session` is the native ID.
- `entries_known` and `facts_known` take it. `entries` and `facts` keep their signatures and pass an empty one. The other three formats ignore it.
- `Format::AntigravityJsonl`, and the errors `NoStep`, `NoSession`, `BadSession`.
- `home.rs` and `sub_sessions.rs` got one arm each, because they match on every format: no own directory, no folders to search, no sub-sessions.

`crates/cli`:
- `import.rs`: gives the path to the reader, and takes `transcript_full.jsonl` when it lies beside a named `transcript.jsonl` and is itself recognised as Antigravity.
- `import/read.rs`: `format`, `header_known`, `is_excluded_known`; `facts` turns core's `Given` into `Known`.
- `table.rs`: the help of `import` names the format and says where the ID comes from.

Tests: `crates/adapters/tests/antigravity.rs`, `antigravity_properties.rs`, `fixtures/antigravity/2026-12/` (invented text), `crates/cli/tests/cli/antigravity.rs` (and its line in `main.rs`), one unit test in `import/read.rs`.

### Outside the packet's first list, allowed on 2026-12-24

- `crates/core/src/capture/prepare.rs`: `Given { session, path, directory }`, the new `Reader` signature, and the one call. `directory` is `None` there. The comparison with `source.session` stays.
- `crates/core/src/capture/mod.rs`: the export and two examples in the documentation.
- `crates/core/tests/capture/{world,prepare}.rs`, `crates/core/tests/drain/format.rs`: the signature of the test readers, and one new test.
- `crates/cli/src/content.rs`: gives the session of the manifest to the reader.
- `crates/cli/src/drain/look.rs` was allowed too and did not need a change.

## Evidence

- gate: `RESULT: PASS` (no skips; run after the last change to the code)
- tests added: 26 in `crates/adapters/tests/antigravity.rs`; 4 properties in `antigravity_properties.rs`; 6 in `crates/cli/tests/cli/antigravity.rs`; `import::read::tests::what_is_given_is_in_the_facts`; `prepare::a_reader_is_told_the_session_and_cannot_answer_with_another`.
- Acceptance 3 is `the_entries_are_those_of_a_plain_reading`: 8,000 generated files against a plain reading by lists. It also compares the status of every call and the number of other lines.
- mutation check: 210 mutants tested: 176 caught, 34 unviable, 0 missed, 0 timed out. Files: all of `antigravity/`, `format.rs`, `facts.rs`, `home.rs`, `sub_sessions.rs`, `error.rs` and core's `capture/prepare.rs`. No candidate for `verification/mutants-accepted.txt`.
- by hand, because the mutation script does not cover `crates/cli`: 8 lines broken one at a time in `import.rs`, `import/read.rs`, `content.rs` and core's `prepare.rs`, each restored. 6 were caught at once. `session: Some(given.session.native())` and `directory: given.directory` in `read::facts` survived; the unit test above was written for them and catches both.
- counting run over the two real files of the one conversation on this machine (counts only, no value printed). Both gave the same: 173 lines, all of the four known types; 8 prompts, 9 responses, 81 calls (76 success, 5 failure), 0 unpaired, 1 other line (the `ERROR_MESSAGE`), 51 shell calls, 11 files. Time for the facts: 2.4 ms (415 KiB) and 1.6 ms (266 KiB).
- 30 MiB of invented text, release build, load average about 45. The first file was measured once, the second three or four times:

| File | Facts | Entries | Memory beside the file |
|---|---|---|---|
| 12,518 calls | 0.36 s | 0.22 s | 8 MiB |
| 99,860 calls | 0.32, 0.72, 0.73, 1.54 s | 0.32, 0.33, 1.16 s | 14 to 17 MiB for the facts, 2 MiB for the entries |

## Not done / known gaps

- The bounds are not met on every run of the second file. Its slow runs came under the load of other agents; the fastest are a third of a second. Its memory is up to 1 MiB over 16 MiB. That is the list of calls and edits in `Facts`, which all formats share: the generic reader needs 14 MiB for as many calls. The file has 100,000 calls, the limit.
- The code was written before its tests; the skill asks for the tests first. The mutation run and the lines broken by hand are the check on that.
- The rules were read off one conversation. Nothing here was tried with a file of `antigravity-cli` or `antigravity-ide`.
- The end-to-end tests of `tests/e2e` were not run; they are not in the fast gate.

## Needs a decision

Where the code and the table of FORMATS section 5.5 differ, or the table is silent. Each point says what the code does now.

1. **Arguments as JSON in strings.** `transcript.jsonl` has every argument as JSON in a string (`"\"/work/a\""`); the full file has them plain. The reader decodes `CommandLine` and `Path`. Recommendation: say so in the table.
2. **The tags around a prompt.** All 8 real prompts begin with `<USER_REQUEST>`, and the program adds more tags after it. The title and the first prompt are taken from inside it; the entry keeps the whole text. Without this every session would have no title. Recommendation: add it to the table.
3. **The name of the command.** `CommandLine` is shown as `command` in the arguments of the entry, because `Facts` and the viewers read that name. Recommendation: keep.
4. **"Not higher than the one before it"** is read as "not higher than every earlier line that counted". After a line that goes back, the old order goes on. Recommendation: word it so.
5. **Results.** The text of a failed call is `content`, else the text of `error`. An `error` that is `null` or empty is none. A `GENERIC` line that ends a call is not counted as an other line. Recommendation: add to the table.
6. **One missing result moves all later ones.** With "the oldest call" a single lost result gives every later call the result of its neighbour, and then a failed command can look like a commit that succeeded. In the real file no response or prompt ever came while a call waited (0 of 81). Recommendation: let a new `PLANNER_RESPONSE` or `USER_INPUT` end the waiting of older calls. I did not do it, because the table says otherwise.
7. **Privacy: a relative path of an edit escapes `register.exclude`.** The table drops it as evidence, so the exclusion does not see it, and such a session is recorded. The other readers keep relative paths. All 30 paths in the real file were absolute. Recommendation: keep a relative path in the entry, as the other readers do.
8. **Tokens.** `cache_read_tokens` is higher than `input_tokens` on 81 of 83 lines, so cached tokens cannot be part of `input_tokens` there. The reader does not count them. Recommendation: say in the table that the sum is without them.
9. **An own directory for Antigravity.** Claude Code and Codex have one for the rule of the neutral scope and for the drain. Antigravity has none here, which is the stricter reading. Recommendation: decide in M6-5.

What M6-5 will need:
- `drain::facts::Reader` becomes `fn(format: &str, given: capture::Given<'_>, transcript: &Redacted) -> Option<Stated>`; `SessionFacts::read` passes `given`, and the drain's `stated` calls `facts_known`. Until then the drain cannot read a stored Antigravity session for facts.
- `format_of` in `crates/cli/src/drain/places.rs` has to know `antigravity`.
- `Source` has to carry the directory of the event, so that `prepare` can fill `Given.directory`.
- The drain has to call `header_known` and `is_excluded_known`. With `is_excluded` an Antigravity file is never excluded, because without an ID it cannot be read and the answer is "no".
- The ID and the directory of the hook do not pass through the redaction that the bytes of a file do. Recommendation: accept a `conversationId` only when it is a UUID.

## Out-of-scope observations

- The program also writes `logs/chunks/transcript/0000000N.jsonl` and `logs/chunks/transcript_full/0000000N.jsonl`. A file from there is refused, because its folder does not name the conversation.
- The scratchpad directory is shared by the agents, and names clash in it. My run overwrote the first 544 bytes of `mut.log` of another agent (reported to the coordinator at once). A folder per packet would prevent it.

# Round 2

Done in `.work/m64-r2`, on dev `8bbc655`. Where this section and the text above differ, this section holds: the nine points above are decided, and FORMATS section 5.5 has the decisions.

## What changed

- `crates/cli/src/content.rs`: the conflict. M2-5c's version stays, with the one change of round 1 (the session of the manifest goes to the reader).
- `crates/adapters/src/antigravity/order.rs`, `index.rs`: a call waits until its result, and no longer than the next `PLANNER_RESPONSE` or `USER_INPUT` line. That holds also for such a line that is no entry itself (`thinking` only), and not for one whose number goes back. Each result is kept with the number of its call.
- `mod.rs`: a relative path of an edit stays as it stands. `args` can be the JSON of an object in a string; anything else gives a call without arguments. The doc comment follows the new table.
- Tests in `crates/adapters/tests/antigravity.rs`, `antigravity_properties.rs`, `crates/cli/tests/cli/antigravity.rs`, `crates/cli/src/import/read.rs`. In `main.facts.json` the relative edit that the fixture always had (`notes.txt`) is now among the edits.
- `capture/prepare.rs` fits what M3-7a did to the drain: `look.rs` still gives `read::facts` to `prepare` and compiles without a change.

## Evidence

- gate: `RESULT: PASS` (no skips; run after the last change to the code)
- The tests of the reader were written first; 7 failed before the code changed, each for its own reason. The two tests of the exclusion were written after it and are checked by a broken line below.
- tests added:
  - `a_response_or_a_prompt_ends_the_waiting`, and a new case in `results_go_to_the_calls_in_their_order`: one missing result moves none of the later ones.
  - `a_failed_commit_after_a_missing_result_is_no_evidence`: asks core's `link::decide`. The failed `git commit` counts only for a commit in the seconds in which it ran, as for every reader, and for none after it.
  - `the_entries_are_those_of_a_plain_reading`: its plain reading follows the new rule.
  - `a_conversation_that_changed_an_excluded_file_is_left_out` (`import`): an absolute path, two relative ones, and a relative one through a link.
  - `a_relative_path_is_excluded_where_it_leads` (`is_excluded_known`): with the directory of a hook, and without one.
- mutation check (`index.rs`, `mod.rs`, `order.rs`): 62 mutants tested: 50 caught, 12 unviable, 0 missed, 0 timed out.
- by hand, in a copy: the line that ends the waiting removed; only responses, and only prompts, ending it; relative paths dropped again (caught by the reader's tests, and by both tests of the exclusion); a text as arguments. Each was caught.
- counting run over the two real files: the same counts as in round 1.
- end-to-end tests, both Gits (2.34.8 through `GITREGISTER_TEST_OLD_GIT`): 219 of 220 passed. `fact_05_one_of_two_ledger_pushes_wins_and_the_other_merges` in `transport_spike.rs` failed: one `git fetch` with Git 2.34.8 did not end within 120 s, at a load of 50 to 65. Nothing of gitregister runs in that file. Alone it passed three times out of three, in 212 to 230 s.

**What `files:` evidence does with a relative path:** nothing, as for the other readers. The drain keeps only absolute paths as edits (`is_place` in `crates/core/src/drain/facts.rs`; ARCHITECTURE section 5.2: "A path that is relative or has a `..` component is no evidence"). The path is seen by `register.exclude` and by the decision about the scope.

## Not done / known gaps

- The bounds of 1 second and 16 MiB are to be measured again on a quiet machine (M7-1). Now: 0.33 s three times for the 30 MiB with 99,860 calls, and 17 MiB beside the file.
- A file that is imported has no directory, so a relative path is taken from the top of the worktree. An edit of `x` made from inside `private/` is not seen as `private/x`. With the directory of a hook it is.

## Needs a decision

1. **The wording of the row on `args` in FORMATS section 5.5.** It says that the cut file has `args` as a string that holds the JSON of an object. By a count over the real files `args` is an object in both, all 81 times; in the cut file it is each value inside it that is JSON in a string (`{"CommandLine":"\"ls\""}`). The code reads both forms. Recommendation: say that the values are JSON in strings, and that `CommandLine` and `Path` are decoded.
2. **An edit whose result has `status` `ERROR` and no `error`.** The row on `Path` says "when the result has no `error`"; the row on `GENERIC` calls such a call a failure. The code takes a file only from a call that is a success. The other readers take none from a call that failed either. Recommendation: write "when the call is a success".

## Out-of-scope observations

- `fact_05_one_of_two_ledger_pushes_wins_and_the_other_merges` makes 50 rounds with each Git and needs over 200 s under this load. Its limit of 120 s for one command of Git can fail again on a busy machine.

# Round 3

Done in `.work/m64-r2`, by FORMATS sections 5 and 5.5 of commit `98bb429`. Where this section and the text above differ, this section holds.

## What changed

- `crates/adapters/src/antigravity/waiting.rs` (new; replaces the list of results in `index.rs`): for a response with calls the reader looks ahead, up to the next `PLANNER_RESPONSE` or `USER_INPUT` line that counts. A result for each call: they go to the calls in order. Fewer: all calls of the line are `unknown`, end at the time of the line that ended the waiting (no end at the end of the file), and the results that came are other lines.
- `call.rs` (new): an item of `tool_calls` that is no object with a string `name` is no call. A path that begins with `"` and is not the JSON of a string loses that character.
- `index.rs`, `error.rs`: prompts, responses and calls count against the limit on lines. A file over it is refused with the new `AdapterError::TooManyEntries`; `import` says so and ends with status 2.
- `order.rs`: only `USER_INPUT`, `PLANNER_RESPONSE` and `GENERIC` lines have a place in the order.
- `format.rs`: `tried_files` gives the files that a call wrote or tried to write, for the exclusion; `Entry::files` stays what is evidence. For the other formats the two are the same. `Format::states_session`.
- `facts.rs`: the tokens of a response with neither text nor call count for the session.
- `place.rs`: the ID of a folder is taken in lower case.
- `crates/core/src/capture/prepare.rs`: `Facts::is_session_given`. An ID that did not come from the file is put through the same redaction, and refused when that would change it (`Refusal::NameRedacted`, whose text now also names the folder).
- `crates/cli/src/import.rs`, `import/read.rs`: the full file is read only when it is a regular file in that folder; `is_excluded_known` asks `tried_files`.
- `mod.rs`: the doc comment follows 5.5.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, no skips, after the last change to code and tests). It took four runs:
  1. FAIL: `partial::a_push_from_another_clone_has_no_lock` (`crates/host/tests/transport/partial.rs`) found the lock still held after its 20 s, at a load of 57. This was before the process table was full. This packet changes nothing in `crates/host`. Alone the test passed three times out of three, in 12 to 27 s. I did not find out what held the lock.
  2. PASS on the same code.
  3. FAIL after two more tests: 15 store tests of `crates/host` could not start Git, because the process table was full (the fault of the machine from 22:54 to 23:40).
  4. PASS on the same code, after that time.
- mutation check (`antigravity/*.rs`, `format.rs`, `facts.rs`, `error.rs`, core's `capture/prepare.rs`): 214 mutants tested: 180 caught, 34 unviable, 0 missed, 0 timed out. This is the second whole run. The first overlapped the time when the process table was full, where a mutant can look caught because its tests cannot start, so I repeated all of it. The first had 3 missed, and they were real: `states_session` both ways (only tests of `cli` saw it, which this run leaves out) and the limit on bytes for the check of a given ID. Added for them: `only_this_format_does_not_state_its_session`, and a case with a long ID in `a_session_that_is_given_passes_the_rules_too`.
- tests, by the points of the audit:
  - Major: `a_file_with_too_many_entries_is_refused` (three lines of 8 MiB of `0`: no entry; the limit at its edge; three such lines of `{"name":""}`: refused), `a_conversation_with_too_many_calls_is_refused` (`import`), `no_bytes_make_it_panic` (never more entries than the limit).
  - S1: `an_edit_is_excluded_whatever_became_of_it` (the four cases, and the cut path), `every_edit_is_looked_at_for_the_exclusion`, `a_conversation_that_changed_an_excluded_file_is_left_out` (`import`).
  - S2: `a_commit_without_a_result_ends_with_the_next_response` (through `link::decide`: linked at 3, not at 100 and 600), `a_response_or_a_prompt_ends_the_waiting`.
  - S3: `results_go_to_the_calls_in_their_order`, and the property `the_entries_are_those_of_a_plain_reading`.
  - `a_full_file_that_is_a_link_is_not_read`; `a_folder_whose_name_is_a_secret_is_refused` and `a_session_that_is_given_passes_the_rules_too`; `a_call_ends_as_its_result_says` (empty `content` with an `error`); `a_line_that_goes_back_is_no_entry` (an `ERROR_MESSAGE` with the highest number, a negative number, one of more than 64 bits); `the_tokens_stand_on_the_first_entry_of_their_line` (`thinking` alone); `the_id_is_in_lower_case`.
  - The property gives every result its own text and compares texts, end times and the sum of the tokens.
- **The tests were written before the code, but I did not run them against the old code.** I wrote the code directly after them and saw them pass. In place of that I broke the new rules one by one in a copy, 14 breaks that compile and count: partial results kept; no end when the waiting ends; items without a name as calls; no limit on entries; the limit off by one; unread types in the order; empty `content` as the text; the tokens of `thinking` alone lost; the ID as the folder is written; the cut path with its quote; the exclusion by successes only; a link and a folder taken as the full file; the given ID not checked in core; not said by `import`. Each was caught.
- not caught alone: for a link beside the named file there are two checks, one before the file is read and one after it. Either is enough for a link that is there from the start, so a test fails only when both are gone (I checked that). The second is there for a file that becomes a link in between, and no test covers that moment: the fake host cannot change a file into a link.
- counting run over the two real files (counts only): the same as in rounds 1 and 2: 8 prompts, 9 responses, 76 calls with success, 5 with failure, 1 other line.

Time of `facts` for the worst files, release build, at a load of about 60. "Live" is what the program holds beside the file at its peak, by a counting allocator:

| File | Result | Time | Live |
|---|---|---|---|
| 24 MiB, three lines of `0` items (the file of the audit) | 0 entries | 1.4 and 2.7 s | 194 MiB |
| 11 MiB, exactly 1,000,000 calls in two lines | read | 1.0 and 1.2 s | 154 MiB |
| the same with one call more | refused | 0.2 and 0.3 s | 126 MiB |
| 127 MiB, 349,047 calls, each with its result | read | 2.4 and 3.8 s | 11 MiB |
| 111 MiB, 14 results that each hold 4 million zeros | 14 calls | 11.5 and 12.6 s | 194 MiB |

The last one is the slowest I found within the default limits. The generic reader needs 4.2 s for lines of that shape. This reader parses a line three times and a result a fourth time, which is the price for keeping nothing. The 194 MiB are one parsed line of 8 MiB, the same in both readers.

## Not done / known gaps

- `import` goes over the file more often than `facts` does once (header, exclusion, redaction, facts), so it takes longer than the table says for such a file. I did not measure it.
- The time was measured on a busy machine; M7-1 measures again.
- The end-to-end tests were not run again in this round.

## Needs a decision

Nothing for this packet. For M6-5:

- `TooManyEntries` has to reach the drain as a file with too many lines. `read::facts` gives `None` for it, which `prepare` would call `NameRedacted`; `import` is not touched by this, because it calls `header_known` first.
- The ID of a hook is not brought into lower case here. The drain has to do that, or one conversation gets two keys. The check of the ID against redaction is in `prepare` and holds for the drain too.
- The drain has to use `header_known` and `is_excluded_known`.

# Round 4

The three points of the second audit, by FORMATS section 5.5 of the main tree. Where this section and the text above differ, this section holds.

## What changed

- `antigravity/times.rs` (new), `waiting.rs`, `order.rs`: a call whose ending line has no time ends at the time of the next line that has one, or else at the last time before it. The search for the next time goes over the file once in all, however many such lines there are, and not at all in a file without one.
- `call.rs`, `format.rs`, `crates/cli/src/import/read.rs`: `tried_files` now takes the file and not an entry, because a line whose number goes back has no entry. It gives the path of every edit with the directory that a relative one is in. Such a line stays an other line: no entry, no tokens, no link evidence.
- `antigravity/escapes.rs` (new): the escapes of a `Path` that the cut file cut. One that the cut broke is left away.
- `format.rs`: the reader of Antigravity is boxed in the `enum Reader`, because it grew and clippy asks for that.

## How I read three places

- **"The next line that has one"** is the next line that *counts*. An `ERROR_MESSAGE`, or a line whose number goes back, is not asked for its time, because the table says that nothing of it is read. So a call that ended on a line without a time can end later than an `ERROR_MESSAGE` that stands between. A time that no record can hold (after the year 5138) counts as none, as in `Facts`.
- **A line without a valid number.** The exclusion looks at the edits of every `PLANNER_RESPONSE` line, so also at one whose number is negative or missing. The sentence names only a number that goes back; the reason it gives holds for these too.
- **Half of a surrogate pair** is left away wherever it stands, not only at the cut, because it is no character. What stands after it is read. A backslash before a character that is no escape of JSON (`\x`) stays as it stands.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, no skips, after the last change to code and tests). It ran twice and passed both times; the second run was needed because two tests came after the first.
- mutation check: `antigravity/*.rs`: 130 mutants tested: 108 caught, 19 unviable, 3 missed. `tried_files` in `format.rs`: 9 mutants tested: 5 caught, 4 unviable. The 3 missed were in `times.rs`: no test had a time past the limit on lines, and none asked about a line that has a time itself. Added: a case in `an_end_without_a_time_is_the_next_time_there_is`, and `the_next_time_is_that_of_a_later_line` in `times.rs`. After that, `times.rs` alone: 10 mutants tested: 9 caught, 1 unviable, 0 missed. The code did not change in between.
- tests first: this time I ran them against the unchanged code. `a_call_that_ended_without_a_time_does_not_claim_the_rest`, `an_end_without_a_time_is_the_next_time_there_is`, `a_response_or_a_prompt_ends_the_waiting`, `an_edit_wrote_its_file_when_it_succeeded`, `the_entries_are_those_of_a_plain_reading` and `an_edit_is_excluded_whatever_became_of_it` failed, each for its own reason. The first one showed the links of the audit (9, 20, 100 and 600).
- tests by point:
  1. `a_call_that_ended_without_a_time_does_not_claim_the_rest` (through `link::decide`: the response, the prompt, and a successful result without a time), `an_end_without_a_time_is_the_next_time_there_is`, the changed case in `a_response_or_a_prompt_ends_the_waiting`. The property has lines without a time now.
  2. `an_edit_is_excluded_whatever_became_of_it` (step 5, then step 3), `every_edit_is_looked_at_for_the_exclusion`, `an_edit_on_a_line_that_goes_back_is_no_evidence`. The last one was written after the code, because it needs the new `tried_files`.
  3. `an_edit_wrote_its_file_when_it_succeeded` (a table of escapes, whole and broken), and `privé` in `an_edit_is_excluded_whatever_became_of_it`.
- two older tests changed because the rule did: `a_call_ends_as_its_result_says` said that a result without a time gives no end. `what_is_read_stays_when_the_file_grows` now lets the end of a call move when the file grows, and only in a file that has a line without a time; that follows from "the next line that has one".
- by hand, on a copy, each caught: no next time; no last time; the two in the other order; a year past the records as a time; edits of lines of any type; the exclusion by entries only; a cut path without its escapes.
- time of `facts` at a load of 95: 1,000,000 lines of which none has a time, 123 MiB: 4.0 s and 21 MiB beside the file.

## Not done / known gaps

- The end-to-end tests were not run.

## Needs a decision

Nothing that blocks. If the time of an `ERROR_MESSAGE` should count as "the next line that has one", the sentence should say so; I recommend to leave it.

For M6-5: `tried_files` and so `is_excluded_known` have a new inside, but `is_excluded_known` is called as before.
