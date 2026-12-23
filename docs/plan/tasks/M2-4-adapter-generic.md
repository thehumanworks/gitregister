# M2-4-adapter-generic: the reader interface, the generic format, session facts, the AgentSession view

Milestone: M2    Agent: implementer    Depends on: M1 (accepted). Runs beside M2-2; touches `crates/adapters` only.

## Goal

After this packet the crate `adapters` can take the bytes of a transcript in the generic format of FORMATS §5.1 and give (a) the entries that people see, (b) the facts that capture and the link decision need, and (c) the AgentSession v1 view of FORMATS §5.2. The interface is the one that the Claude Code and Codex readers of M3 will implement, so it is designed for three formats and built for one.

## Requirements

- REQ-CAPTURE-003: the documented generic format; an unsupported file is refused with an explanation.
- REQ-CAPTURE-006: any stored session reads as a record with the fields of the AgentSession contract v1.
- REQ-NFR-008: a transcript is untrusted; sizes, counts and depth are bounded; nothing panics.
- REQ-NFR-007: unknown fields and unknown kinds of line are ignored, not refused and not removed.

Read: FORMATS §5 (all of it, with the new definition of `activeDurationMs` in §5.2), §3.1 for the manifest's keys; ARCHITECTURE §5.2 (what the link decision needs from a session) and §5.3 step 3; `docs/research/gitlab-gitregister.md` §7 (the contract); `core::json` (the tolerant reader and its limits), `core::record` (`Provider`, `StatsParts`, `Time`, `SessionKey`).

## Design

Pure, no I/O, no panics (the lint set of the crate). Everything takes `&[u8]` and limits.

### Formats and detection

`Format` names the formats that exist: today `GenericJsonl` only, with `Format::parse("generic-jsonl")` and `as_str`. The names of FORMATS §5 that have no reader yet are not variants; asking for one is an error that says which formats this version reads.

`detect(bytes) -> Option<Format>`: the generic format is recognised by its header line (an object with `"gitregister":"transcript"`). A header with `v` larger than 1 is `AdapterError::Newer`, not a guess.

### Entries

`entries(format, bytes) -> impl Iterator<Item = Entry>` (or a reader type with that iterator: your choice; it must not hold all entries in memory at once, a transcript has up to 1,000,000 lines):

- `line`: the 1-based line number in the file; `id`: the entry's own ID if the format has one (the generic format has none);
- `kind`: `Prompt`, `Tool` or `Response`. Lines of another kind, lines that are not JSON objects, and lines beyond the limits yield no entry (they are counted, see facts);
- `at`, `end`: seconds and, where the source has them, milliseconds. RFC 3339 with `Z` or an offset, or integer seconds. Parse RFC 3339 yourself, strictly: a bad date (month 13, 30 February, second 60 is allowed only as 60 at 23:59) is no time, not an error; years 1970 to 9999;
- `text`; `tool` (`name`, `args` as the JSON value, `summary`, `result`, `status` out of the five words, anything else `unknown`); `files`; `shell`; `cwd` (the entry's, else the header's); `tokens`.

Wrong types are tolerated field by field: `"text": 5` gives an entry without text, not a refused file. A string longer than a display limit is not cut here; rendering decides.

### Facts

`facts(format, bytes) -> Result<Facts, AdapterError>`, one pass:

- from the header: the session key (`provider`, `session`: both checked with the kernel's grammar; refused with the reason when they do not fit), `agent`, `model`, `client`, `version`, `cwd`;
- `started` (smallest time), `ended` (largest time of `at` and `end`); a transcript with no time at all has neither, and capture decides what to do (say so in the type);
- counts: prompts, responses, tools, tokens (sum, saturating; absent when no entry has tokens), lines that are not entries;
- for the link decision: each file edit as (time, absolute path) and each shell call as (start, end, cwd, the command text if `args` has one under `command`, and the result text); bounded: say what happens past 100,000 edits or calls (count them and mark the facts as partial, never drop silently);
- the directories the session worked in (header `cwd`, entry `cwd`, the parents of edited files are not included), for the scope decision of capture; bounded and deduplicated;
- the first prompt's text, for the title. The caller gives redacted bytes when it wants a title (STATUS note for capture): this function does not redact and its documentation says that facts are only as clean as the bytes it was given.

A file that is empty, has no header, or whose header lacks a required key is refused with an `AdapterError` that says which (REQ-CAPTURE-003: "refused with an explanation"); the error holds line numbers and key names, never content.

### AgentSession v1 view

`view(manifest facts, links, entries) -> core::json::Json` (or a typed value with one function that writes it): the table of FORMATS §5.2 exactly. Inputs are values: the manifest (`core::record::Manifest`), the commit IDs of the logical links that are not void, whether the transcript is local, and the entries. Field names and nesting follow GitLab's contract as recorded in the research file; where the research file and FORMATS §5.2 differ, FORMATS wins and you report the difference. `transcript[].id` is the entry's own ID or its line number as a string. With no local transcript: the summary form of the `access` row and an empty `transcript`.

The view is built from a stored (already redacted) transcript, so a marker `[REDACTED:kind]` in a text stays as it is.

## Tests

- **Fixtures** in `crates/adapters/tests/fixtures/generic/`: at least: the example of FORMATS §5.1 byte for byte; every optional key absent; every key with a wrong type; unknown keys and an unknown `kind`; times in each accepted form and each refused form; a line that is not JSON between entries; a header only; CRLF line ends; a byte-order mark; a last line without a line feed; `v`: 2; a 1,000-line transcript. Each with its expected facts and expected view as files beside it, written by hand from the specification, not printed from the code (say in the report how you made them; I will read a sample against the specification).
- **Properties** (seeded, as in the other crates): never panics on any bytes; `facts` and `entries` agree (counts equal the number of entries of each kind); adding unknown keys to any line changes neither facts nor view; adding lines of unknown kind changes only the count of other lines; the view is valid JSON by `core::json::parse` with the contract's required keys present; redacting first (`core::redaction::redact_transcript` with a planted secret in every string position) and then reading gives the same counts, times and kinds as reading the source, and no planted secret in any fact or in the view.
- **Limits**: a line of more than 8 MiB, nesting past 64 and more than 1,000,000 lines are handled as FORMATS §5 says (text lines, no entry) within the time limit of the suite (use small limits through a parameter in tests rather than gigabytes of input).
- **Time parser**: table test with every boundary, and a property against a second, slow implementation in the test (days from civil counted in a loop).

## Files

May create or change: `crates/adapters/**`.
Must not change: anything else. If `core::json` or `core::record` lacks something (for example a getter), list it under "Needs a decision".

## Acceptance

1. `scripts/gate fast` prints `RESULT: PASS`.
2. Mutation testing of the crate leaves no surviving mutant, or each is listed with its reason.
3. The report lists every field of the contract with the fixture that shows it, every place where the research record and FORMATS §5.2 differ, and anything in §5.1 or §5.2 that you found ambiguous, with the reading you chose.

## Out of scope

Reading files, redaction, the manifest, the capture plan, `import` (M2-4-import). Claude Code and Codex formats (M3). Rendering as text, Markdown or HTML (M2-5).
