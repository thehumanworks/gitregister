PACKET: M2-4-adapter-generic
STATUS: done
REQS: REQ-CAPTURE-003 (reading and refusing; the `import` command is M2-4-import), REQ-CAPTURE-006, REQ-NFR-008, REQ-NFR-007, REQ-NFR-006 (errors and `Debug`), REQ-REDACT-001 (redacting first, then reading)

**Round 2, at the end, replaces what this report says about `activeDurationMs`, `label`, `access.reason` and `links`.** The rest is as of round 1.

The gate passes. Nothing blocks. Questions 1 to 3 below can change what users see, so please look at those first.

## Needs a decision

I built the reading marked "built" in each case.

1. **`activeDurationMs` with tool calls that overlap or run long.** Read literally, §5.2 has two odd effects. Tool calls that run in parallel are each counted, so the sum can exceed the time that passed. A single call of more than 300 seconds counts as 0, because its span is a gap like any other. Built: the literal rule (`active.jsonl` shows both). Recommendation: measure each gap from the latest end so far, and state whether a long call counts whole.
2. **`provider.label` without an agent name.** §5.2 says `label` = `agent`, so it is `null` when the header has no `agent`. Built: `null`. Recommendation: fall back to `kind`, so a viewer always has a name to show.
3. **The time of an edit.** ARCHITECTURE §5.2 says "the times of its file edits", and a call has two. Built: `at`, or `end` when there is no `at`. Recommendation: keep it. With `end`, an edit and a commit made by the same call would put the edit after the commit.
4. **`access.reason` in the summary form.** The row does not repeat it. Built: it stays `local`.
5. **Depth of the view.** Tool arguments come out two levels deeper than in their line, so a view can have 66 levels, and `core::json::parse` stops at 64. Built: the view is written whole. Recommendation: one sentence in §5.2, and no code of ours should read a view back with the transcript limit.
6. **The redaction property is not true for every input.** By §5, a marker can turn a text line into a JSON line, so the redacted transcript can have an entry that the source did not. `known_limit_redaction_can_make_an_entry_out_of_text` shows it. It does no harm when facts come from the redacted bytes, as STATUS asks. The property test covers JSON lines and text lines that stay text.

For the capture packet:
- When `Facts::is_partial()` is true because of `directories`, the scope cannot be called `repo`.
- Paths are passed on as the transcript wrote them. A relative `cwd` is therefore a directory that is not in the worktree, which leads to `mixed`, the safe side.
- A session ID that is itself a secret is refused once redacted (`BadValue("session")`).

## What changed

All in `crates/adapters`:
- `src/format.rs`: `Format`, `Limits`, `Header`, `detect`, `entries` and the iterator `Entries`.
- `src/generic.rs`: the generic reader. It holds one line at a time.
- `src/entry.rs`: `Entry`, `Kind`, `Tool`, `Status`. `src/error.rs`: `AdapterError`.
- `src/moment.rs`: the time parser and writer.
- `src/facts.rs`: `facts`, `Facts`, `Bounded`, `Edit`, `Call`, `Times`.
- `src/view.rs`: `write_view`.
- `tests/`: `generic.rs`, `moment.rs`, `view.rs`, `properties.rs`, `support/`, and 14 fixtures.

Design points:
- **Memory.** `write_view` writes to a `fmt::Write` and has written each entry before it reads the next. It makes two passes, because `metrics` stands before `transcript`. `entries_are_written_one_by_one` checks this with a counting source and sink, and fails when the entries are collected first. `facts` keeps edits, shell calls (with command and result text), directories and the first prompt, and no entries.
- **The header's directory is shared, not copied.** A header can be 8 MiB and a file can have 1,000,000 lines; one copy per entry would be terabytes of copying.
- **`Debug` of entries and facts** shows lines, kinds, times and lengths, never text.
- **Signatures.** `detect`, `entries` and `facts` take `Limits`. `detect` returns `Some` for a version 2 header, and `facts` and `entries` then return `Newer`.
- **Limits.** 100,000 edits, 100,000 calls, and 10,000 directories (my number; the packet gives none).

## Evidence

- gate: `RESULT: PASS`. An earlier run was red in `crates/host` only (another agent's work in progress).
- Tests: 39 (20 in `generic.rs`, 6 in `moment.rs`, 5 in `view.rs`, 8 in `properties.rs`), about 1.7 s together.
- Mutation testing of the crate: no survivor. The full run of 279 mutants had 246 caught, 30 that do not compile and 3 missed, all in `Debug` output. I made that test stricter, and the 8 `Debug` mutants are now caught. After a last change to `view.rs` I ran its mutants again: 12 caught, 8 do not compile.
- mutation check by hand: 19 changes, 18 caught. Examples:

| Broken | Caught by |
|---|---|
| leap second judged by local time | `a_time_is_read_strictly`, `the_reader_agrees_with_one_that_counts` |
| gap counted across an entry without a time | `each_fixture_has_the_expected_view` |
| byte order mark taken off | `each_fixture_has_the_expected_facts` and five others |
| entries collected before writing | `entries_are_written_one_by_one` |
| header directory copied | `the_directory_of_the_header_is_kept_once` |

  The one that survived was a check in `view.rs` that could never matter (`end` on a prompt, which the reader never gives). I removed the check.
- Long run in a scratch copy: 60 times the cases of every property (up to 3,600,000), no failure.
- Speed, release build: facts of a 99 MB transcript with 500,000 tool calls in 0.36 s.
- **Time parser.** A table of the boundaries; every day from 1970 to 9999 read and written; and 60,000 generated texts compared with a second reader that splits the text and counts days year by year. That comparison found two mistakes, both in the second reader.

**How the fixtures were made.** `example.jsonl` was copied out of FORMATS by a text command. The facts and views of the small fixtures were written by hand from §5.1 and §5.2; a shell template filled in the fields that are the same in every view. The session IDs are from `sha256sum`. The 1,000-line fixture and its expectations come from `thousand.py` beside it, which shares nothing with the product. All of them matched the first time the code ran, and no expectation was changed afterwards.

### The contract, field by field

| Field | Fixture that shows it |
|---|---|
| `contractVersion`, `id`, `status`, `statusLabel`, `actor`, `summary` | `example` (every view has them) |
| `title` | `example`; collapsed line break in `unknown`; `null` in `absent`; with a marker in `redacted` |
| `provider` and its six fields | `example`; cleaned characters in `unknown`; all `null` but `kind` in `absent` |
| `startedAt`, `endedAt` | `example`; `null` start in `absent`; year 5138 in `times` |
| `links` | `example` (a 40-digit and a 64-digit commit); empty in `tests/view.rs` |
| `metrics.steps`, `tokens`, `costUsd` | `example`, `thousand`; `tokens` `null` in `absent` |
| `metrics.activeDurationMs` | `active` (each rule); `null` in `absent` and `example.summary.json` |
| `transcript[].id` | `not-json` (line numbers with gaps); own IDs in `tests/view.rs` |
| `transcript[].kind`, `text`, `actor`, `subType` | `example`, `unknown` |
| `transcript[].at` | `times` (13 accepted forms, 30 refused) |
| `transcript[].tool` and its five fields | `example`, `unknown` (`summary`, odd `args`), `wrong-types`, `absent` |
| `access` | `example` (full), `example.summary.json` (summary) |
| `origin` | `example` |

### Where the research record and FORMATS §5.2 differ (FORMATS followed)

| Field | GitLab's sample | Here |
|---|---|---|
| `id`, `origin.nativeId` | one UUID, the same in both | the 64-digit session ID, and the agent's own ID |
| `provider.agent`, `label` | `Claude Code` | an identifier: `Claude-Code` |
| `startedAt`, `endedAt` | with milliseconds | whole seconds, as the manifest has them |
| `activeDurationMs` | 55059, which is `endedAt` minus `startedAt` | 53345 for the same three entries |
| `transcript[].kind` | GitLab's Duo mapping also has `step` | never |
| `access.reason` | at summary level `project_member` | `local` |

The three entries of GitLab's own sample come out exactly as they are there (`tests/view.rs`).

### Ambiguous places in §5.1 and §5.2, and the reading I chose

- **Missing `text`** is `""` in the view, as on the tool entry of GitLab's sample. A missing tool field is `null`, a missing `status` is `unknown`, and a tool line without a `tool` object has `tool: null`.
- **`end`, `tool`, `files`, `shell`** count only on a `tool` line. `text`, `tokens` and `cwd` count on every kind.
- **Milliseconds** in `at` are written only when the source has a fraction, cut to three digits.
- **Leap second:** 23:59:60 is judged in UTC, as in RFC 3339's own example with an offset. It reads as the next second.
- **`t` and `z` in lower case** are accepted (RFC 3339 allows them); a space instead of `T` is not.
- **Years 1970 to 9999** applies to the moment in UTC, for integers too. A record holds times only up to the year 5138 (§2), so a later one is shown in the view and counts as no time in the facts.
- **Byte order mark:** the file is refused, and the error says to remove it. Taking it off would read as JSON what redaction treated as text, and a secret written with JSON escapes could get through.
- **Line 1 is the header,** also when it is blank: then the file is refused. Blank lines later count as other lines.
- **Line numbers as IDs** move when a line is inserted before them, so adding a line of unknown kind changes the IDs after it and nothing else in the view.
- **The first prompt** gives the title. If it has no text there is no title; the second prompt is not used.
- **Links:** two logical links of one commit (say `agent` and `rewritten`) give two equal items.
- **A repeated key:** the first one counts, as in `Json::get`.
- **The sum of tokens** stops at 2^53 − 1, the largest number a record can hold.

## Not done / known gaps

- `scripts/gate full` was not run.
- The new files must be staged before Nix can see them, the fixtures' `.gitattributes` included (it keeps CRLF and the invalid UTF-8 as they are).

## Out-of-scope observations

- `scripts/qa/mutants.sh` covers `kernel` and `core` only, while `perimeter.toml` says that every `pure` crate is mutation tested. This crate is ready to be added.
- **A collision in the shared scratch folder.** My first mutation run wrote to `scratchpad/mut`, which another agent (it looks like M2-2, mutants of `crates/core/src/plan`) was using. Its results were moved to `mutants.out.old`; I moved them back to `scratchpad/mut/mutants.out` once nothing was running (76 caught, 22 that do not compile, none missed). If that agent read the folder between about 04:19 and 04:29, it saw results for `crates/adapters` and should look again.

## Round 2

The four decisions that change the view are in. The gate passes, and nothing new blocks.

### What changed

- `src/view.rs`:
  - `activeDurationMs` follows the new definition.
  - `label` falls back to `kind`.
  - `access.reason` is `not-local` in the summary form.
  - `links` has each commit once, in the order of the IDs, whatever the caller passes.
- Fixtures, rewritten by hand from the new text before the code changed:
  - `active` has eight more lines and is now 739,999 ms (it was 329,999).
  - `one-time` is new: a single call of 400.5 s, and an entry without a time.
  - `label` changed in every view whose header has no usable `agent`, and `reason` in `example.summary.json`.
  - No other fixture's active time changed.
- `tests/view.rs`, three new tests:
  - a table of 20 cases for the active time, with every case you listed;
  - a property: never more than the time from first to last, all of it when there is no pause, and nothing added by repeated entries or entries without a time;
  - repeated and unordered links.

**GitLab's sample gives 53,345 ms, not 55,059.** 53,345 is exactly the time from its first entry to its last. The sample's `startedAt` is 705 ms before the first entry and its `endedAt` 1,009 ms after the last, and no entry shows that time.

### Evidence

- gate: `RESULT: PASS`
- Tests: 42, about 2 s for the crate. Before the code changed, the three new tests and the two fixture tests for views failed.
- Mutation testing of `view.rs`: 17 mutants, 9 caught, 8 do not compile, none missed.
- mutation check by hand: 9 changes, all caught. At first one survived (`end` before `at` taken as the start), because my table case gave the same sum either way. I added a case that tells them apart.

### Needs a decision

1. **The last sentence of the `activeDurationMs` paragraph** says that the result is `endedAt` minus `startedAt` and that GitLab's sample shows this. It holds from the first entry to the last, up to fractions of a second, because the manifest has whole seconds. It does not hold for the sample. I recommend "the time from the first entry to the last" and leaving the sample out.
2. **One wrong time far in the future.** `L` never goes back, so after such a time everything later counts 0, and a wrong `end` counts as work up to that moment. I built the definition as written. I recommend leaving it: only the number shown is affected, and `endedAt` is wrong in the same transcript too.
