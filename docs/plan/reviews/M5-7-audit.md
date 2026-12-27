AUDIT: M5-7-why, rounds 1 and 2 (scratch commit dc82e0e on dev 6fe9768)
VERDICT: BLOCK

There are two reasons:
- **F1:** the commit's `cli` test target does not compile. This is a one-digit fix.
- **F2:** `why` says `exact` for the text of a file that a Codex call deleted. That is text a call takes away, and D74 wrongly says patches need no rule for it.

F3 to F5 are also wrong `exact` answers, but there the code does what §5.7 says. They need your decision, preferably before M5-8, because `export` uses the same function. The rest of the packet is well built and well tested.

| Requirement | Met | Tested | Evidence |
|---|---|---|---|
| REQ-QUERY-004 | Partly. The table of §5.7 and all ten reasons of FORMATS §8 come out as written. "Never more certain than the evidence" fails in F2 to F5 | Yes for the contract, no for F2 to F5 | `every_answer_and_every_reason` (tests/e2e/tests/why.rs:116), text and `--json` compared whole. Hand breaks go red (Q8) |
| REQ-CAPTURE-010 | Yes | Yes | page.rs:105 (text), page.rs:216-227 (`--json`). Dropping `parent` turns `a_line_of_a_sub_agent` and `the_document_of_why_is_that_of_the_example` red |
| REQ-QUERY-006 | Yes, with small note F8 | Yes, once F1 is fixed | crates/cli/tests/json/why.json |
| REQ-NFR-008 | Escaping and depth: yes. Size: F7 | Escaping and depth: yes. Size of name and summary: no | See Q3 and Q5 |

**What I ran, in a scratch copy**
- core `written`: 15 passed.
- e2e: `why` 11, `blame` 16 and `footprint` 9, all passed.
- cli, only after correcting F1 in the copy: `why` 11, `blame` 12, `table` 16, `shapes` 2, `went` 21 and `ranges` 5, all passed.

## Findings (most severe first)

**F1 (blocks): the `cli` test target does not compile.**
- `crates/cli/tests/cli/table.rs:61` declares `[(&str, u8); 28]`, and the array now has 29 entries (error E0308).
- `HEAD~1` already has 28 entries, including `forge`. The packet adds `why` but the length stayed at 28. It looks like a merge that raised no conflict: both sides had 28 for different reasons.
- Reproduce: `nix develop -c cargo test -p gitregister --test cli why`.
- With 29 the filters above pass. The report's "gate PASS" cannot hold for this tree.

**F2 (blocks): a Codex deletion is named as the writer.**
- The Codex reader puts deleted paths into `files` (crates/adapters/src/codex/item.rs:114-123). The call's argument is `{"type":"delete","content":"<whole old file>"}`, as in fixture `codex/0.179/main.jsonl:14`.
- `Call::wrote` (crates/core/src/written.rs:89) therefore finds the old text under the key `content`.
- Both cases were reproduced with the built binary:
  - Call 1 adds `f.txt`, it is committed, and call 2 deletes it an hour later. `why HEAD f.txt:1` names the deletion (`entry 2, ID exec-del`), because the last call wins.
  - The session holds only the deletion and a person's file is committed. The answer is still `exact`.
- D74's sentence "a patch needs none" overlooks this form. It needs a sentence in the specification, then code and a test.

**F3 (decision): a file with the same path ending in another directory counts as the file.**
- `is_file` (written.rs:126-130) follows §5.7 ("ends with `/` and the path").
- Reproduced: a call wrote `<repo>/docs/README.md`, and a person wrote the same line in the root `README.md`. `why README.md:1` says `exact` and names that call.
- Every file in the root is exposed (`README.md`, `package.json`, `Cargo.toml`), and so is the same path in another repository.
- `a_call_that_wrote_another_file` has no such case.
- `crates/core/src/link/place.rs` already places paths by worktree, which may be a base for a stricter rule.

**F4 (decision): one call that writes several files.**
- Any argument counts for every file of the call. Codex keys its `changes` by path, so the evidence of which file got the text is there and is ignored.
- Reproduced: the patch adds the line to `other.rs` and changes something else in `person.rs`. `why person.rs:1` says `exact`.
- By reading only: a Bash call that changed several files has the same problem.

**F5 (decision): a call made after the commit can be the "writer".**
- Reproduced: commit dated 2026-01-01, whole-file `Write` that repeats the line on 2026-01-05. The answer is `exact`, with the later call and its prompt.
- Because the last call wins, any later whole-file rewrite in the same session takes over older lines.
- The call's time and the commit's time are both known. A rule has to allow for amend and rebase.

**F6 (low to medium): `exact` does not say that a linked session was missing.**
- With a second linked session that was never captured, the text says nothing and `mayBeIncomplete` is false. Only `sessions[].state` in `--json` shows it.
- The table does not ask for it, but REQ-NFR-009 says a command says what was missing. The missing session could hold the last writing call.

**F7 (low to medium): tool name and summary are printed uncut.**
- page.rs:128 and 137. A generic transcript with a 3 MB name and a 3 MB summary put 6,000,307 bytes on the terminal. All of it was escaped.
- The specification cuts only the prompt.

**F8 (low): smaller points.**
- A short line is answered without opening the transcript. With a damaged transcript it says `candidate`, `line too short`, while a long line in the same session says `unavailable`, `damaged`.
- `tool.at` has fractions (`…30.500Z`), and FORMATS §8 gives the form without them.
- More wrong `exact` answers, all reproduced:
  - A patch context line equals a file line that has one more leading blank.
  - An edit's partial line equals a whole line of the file.
  - The SEARCH half of a one-string diff counts as written. §5.7's stated limit speaks of names, not of this form.
- A sub-agent session that a person unlinked is still `exact` through its parent. The report discloses this.
- A generic call with status `failure` and `files` is `exact`. The report discloses this too.

## The eight questions

**1. Table, reasons and wrong `exact`.**
- All rows and reasons are right and tested. Breaking the order of the reasons turns `several_sessions_have_one_reason` red.
- These cases are handled and tested: text split over arguments, a short block, neighbours of another commit, a redacted line, a session without a link, the fourth level, and a ledger that was not read whole.
- D74's four keys are handled in every spelling the text names, at any depth, and in arrays of edits.
- What remains wrong is F2 to F5 and the F8 cases.

**2. The three readings of D74.** All three are the careful ones.
- *Everything below an old name is old:* the text leaves this open. The other reading could give a wrong `exact`.
- *Taken away and put in by one call:* this is literally what §5.7 step 3 says. The cost is that a moved line is not credited to that call.
- *Old text compared like any argument, `+` included:* the text leaves this open. It can only refuse more calls.

**3. The matcher.** I found no input that breaks it.
- *Depth:* it walks with an explicit list, not recursion. A test goes 5,000 levels deep.
- *Panic:* I saw no indexing or unchecked arithmetic.
- *Time:* each line start is compared with at most the block's lines, in two readings. A 28 MB transcript of blank lines with a five-line block took 0.24 s in a debug build.
- *Second implementation:* it is independent enough for coding errors, since it uses recursion, windows and its own name folding. It shares the author's readings and always uses the matching file, so it cannot find F2 to F4.

**4. Sub-agents.** I found no output that shows one alone. The text says `started by`, and `--json` has `parent` in `session`, in `sessions`, and in the `commit` document. Not verified: a directly linked sub-agent while the ledger is over its limits.

**5. Terminal.**
- Every line goes through `Safe::escape`. ESC, BEL, C1 and U+202E in the prompt, plus ESC in the name and summary, gave no raw escape byte.
- The prompt is cut to 3 lines and 240 bytes. Name and summary are not cut (F7).
- By reading, no transcript text reaches an error message or a log.

**6. `blame`.**
- No difference found. I built `HEAD~1` and compared stdout, stderr and status over 83 runs: normal, subdirectory, bare, shallow and partial clones, no repository, no register, and also Git 2.34.8.
- `blame`'s own tests are not in the diff.
- `Code::new` now runs before two of the refusals. That had no visible effect.

**7. Scope and rules.**
- I found no extra flag, configuration key, format member, dependency or `allow`.
- Existing test expectations were only extended with `why` (and its row in the lists), apart from the length in F1.
- `ranges.rs`, `shapes.rs`, `went/history.rs` and `why.json` are "tests of these crates". Nothing is outside the file list.

**8. Breaks by hand.** Seven in the matcher and four in the command, all caught. I did not rerun `cargo mutants`.

| Break | Red test |
|---|---|
| Old text does not refuse the call | `the_text_that_a_call_takes_away`, `the_old_text_in_an_array_of_edits`, the property test |
| CR of an argument kept | `lines_that_end_with_cr`, `the_text_that_a_call_takes_away`, the property test |
| Nested old text forgotten | `the_old_text_in_an_array_of_edits`, the property test |
| Empty last line counts | the property test only |
| Path need not be absolute | `a_call_that_wrote_another_file` |
| Two levels instead of three | `the_sessions_that_were_started` |
| One neighbour after instead of two | `a_short_line_has_its_neighbours`, `any_line_has_a_block_of_its_own_commit` |
| Only linked sessions searched | `a_register_over_the_limits_is_said`, `a_line_of_a_sub_agent` |
| First session instead of last | `the_last_call_of_the_last_session` |
| No `parent` in the document | `the_document_of_why_is_that_of_the_example`, `a_line_of_a_sub_agent` |
| Order of the reasons | `several_sessions_have_one_reason` |

"The property test" is `any_arguments_have_the_answer_of_the_specification`.

## Out of scope
Nothing.

## Questions
1. F2: should a `changes` entry of type `delete` be old text in the matcher, or should the Codex reader stop giving it as an argument that wrote the file?
2. F3 to F5: tighten §5.7 before M5-8, or state them as limits there and in `help why`?

## Not verified
- `scripts/gate fast`, the whole cli and e2e packages, `nix build`, Linux
- `cargo mutants` (42/36/6/0 is the report's claim)
- a transcript of a real agent
- the sentence for a blame that is too large

I left the acceptance directory unchanged (`git status` clean). None of my processes still run. My scripts and outputs are in `/Users/tomas/experiments/gitregister/.work/_scratch/audit-m57`: `probe.sh` and `probe.out` for F2 to F7, `pr2.sh` and `pr2.out` for F8 and speed, `bl.out` for `blame`, `mut.out` and `mut2.out` for the breaks. The copy there differs from the audited tree only in the corrected 29, and its build output is deleted.
