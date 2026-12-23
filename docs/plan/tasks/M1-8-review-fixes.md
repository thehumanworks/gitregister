# M1-8-review-fixes: what the second-model review of M1 found

Milestone: M1    Agent: implementer    Depends on: M1-1 to M1-7 (accepted)

## Goal

The second model reviewed the M1 diff in three parts: `docs/plan/reviews/M1-kernel-records.md`, `M1-detect-redaction.md` and `M1-ledger-session.md`. Read all three. This packet fixes what the architect accepted from them, so that M1 can close. The findings that became decisions instead of code are listed at the end; do not implement those.

## Requirements

REQ-NFR-008 (limits on untrusted input), REQ-REDACT-003, REQ-REDACT-004, REQ-LEDGER-003 (structure), REQ-NFR-006, REQ-VER-001, REQ-VER-003 (K1 property tests), REQ-QUERY-001 (titles).

## Work

### Core: the JSON reader

1. **A hard ceiling on depth** (blocking; kernel-records finding 1, detect-redaction finding 3). FORMATS §5 gives the nesting limit of a transcript line as 64. No limit that a caller passes may make the reader build a value deeper than that: a `max_depth` above 64 behaves as 64. The reason is that dropping a `Json` value is recursive. Say so where the limit is defined. This must hold for both parses in `redaction.rs` without a second check there. Tests: with `max_depth = usize::MAX`, a document nested 64 deep is read, one nested 65 deep is refused with the depth error, and 100,000 opening brackets, with and without a value, closing brackets and trailing bytes, are refused without a crash (run this one in a thread with a small stack, 256 KiB, so that a regression fails the test instead of passing by luck); the same through `redact_transcript`.

### Core: detectors and redaction

2. **Private keys in linear time** (blocking; detect-redaction finding 1). `detect/private_key.rs` searches the list of closing lines once per opening line. DETECTORS §1 ("Bounded") asks for time in proportion to the length. Walk both lists with one cursor each. Test: the result equals that of a plain quadratic reference written in the test, on generated texts with many opening and closing lines in every order, empty bodies included. No timing assertion.
3. **What `scan` promises for user literals and environment values** (detect-redaction finding 2). The behaviour stays; DETECTORS §4 now says what it is: spans that together cover every occurrence and no byte outside one, the longer of two that end together, `literal` before `env`, and the kind of the first for a span that stands for several. Correct the doc comment of `scan` and of the matcher to say exactly that, check the code against each clause of the new paragraph, and add a property test for the first clause: for generated literals, environment values and texts, the union of the spans of these two kinds equals the union of all occurrences found by a plain search in the test. If the code breaks a clause, fix the code and say so in the report.
4. **The JSON preservation property is too easy to satisfy** (finding 4). `tests/redaction_properties.rs` accepts any change to a string that holds a secret, and any key that ends in `authorization`. Compare the whole decoded string with an expected text that the test builds by itself (the parts outside the secret unchanged, the marker in its place), and use the exact member-name rule of DETECTORS §3.
5. **Failure messages must not show values** (finding 5). `tests/redaction.rs` lines 107, 195 and 252: report the case, the kind and lengths, never the input. Check the other detector and redaction tests for the same and fix what you find. The values are synthetic; the rule is there so that the habit holds when they are not.
6. **A fixture for the new known limit** (question 2). DETECTORS §6 now has an entry about a line that is redacted as text and then read again as JSON. Add one test that shows exactly that behaviour, named as a known limit, so that a later change to it is a decision and not an accident.

### Core: ledger and session tree

7. **`format` is not a class** (ledger-session finding 2). FORMATS §3.0 now reserves the name. `trees.json` has a new case in `invalid_trees`, "a class named like the format file"; `tests/ledger_vectors.rs` fails on it today. Refuse such a path with the problem that fits (say which you chose and why), and name it in the test.
8. **The session-tree vector test** (finding 4, and one of my own). `tests/session_tree_vectors.rs`:
   - `result` must be `null` or an array; anything else fails the test. Read a non-empty expected tree through `SessionTree::read` and compare snapshots and transcripts, not directory names alone.
   - The test names snapshot directories by the first hex digits of their IDs (`snapshots/1ef4`, `a6fc`, `9632`, `a1fc`). The vectors were regenerated (finding 3: the manifests of the fixtures now count the prompts and responses that their transcripts have), every snapshot ID changed, and the test fails. Do not paste the new digits. Take the expected path from the case itself: compute it from the case's entries (for example the one path that the valid tree of the same file does not have, or the manifest whose session differs), so that the next regeneration needs no edit.
   - Look for the same pattern in the other `*_vectors.rs` and in `tests/session_tree.rs`, and fix it where it is.
9. **Two title tests have no requirement** (kernel-records finding 5): `tests/record_values.rs` lines 508 and 544 are REQ-QUERY-001.

### Kernel

10. **Property tests for K1** (kernel-records finding 2). Seeded, with the support code the other kernel properties use: for arbitrary byte strings of 0 to 4,096 bytes, `decode(encode(b)) == b` and `encode` gives only lower-case hex of twice the length; for arbitrary strings (hex digits of both cases, other ASCII, bytes above 127, at every position of long strings, odd lengths), `decode` and `is_lower_hex` agree with a grammar written in the test. 10,000 cases each.
11. **The redaction debug test** (finding 4): `tests/redact.rs` line 181 cannot fail on a missing count. Assert each field by itself, and that the text is not in the output.
12. **`Sha256` must not show what it has buffered** (question 2). The derived `Debug` prints the partial block, which is input. Write `Debug` by hand: the number of bytes taken so far and nothing else. Test that the output for two different inputs of one length is equal.
13. **`UnionError` has no `Display`.** Add one, in the style of the other kernel errors, with a test. And `RecordError::Encoding` in core: show with a test how it can be returned, or remove the variant and say which.

Do not change `crates/kernel/src/canonical/` or `crates/kernel/src/redact.rs` in this packet. Finding 3 of the kernel review (output limits checked after the allocation) is real and is a packet of its own after the proof packet V-2, which is working on those two modules now.

## Decided without code (do not implement)

- Ledger finding 1 (two clones withdraw in the same second): DECISIONS D28. The format stays; FORMATS §3.2 and REQ-LINK-009 say so; `trees.json` has a new merge case, "two clones withdraw in the same second, and one of them links again", which the existing merge test reads.
- Detect question 1: a value under an `authorization` key follows row 12 and has no exceptions. DETECTORS §3 says so now; the existing test is right.
- Kernel question 1 (titles from redacted text only): for the capture packet in M2, where the pipeline is built.

## Files

May create or change: `crates/core/src/json/**`, `crates/core/src/detect/private_key.rs`, `crates/core/src/detect/custom.rs`, `crates/core/src/detect/mod.rs` (doc comments), `crates/core/src/ledger/**`, `crates/core/src/record/**` (item 13 only), `crates/core/tests/**`, `crates/kernel/src/sha256.rs` (the `Debug` impl only), `crates/kernel/src/union.rs` (the `Display` impl only), `crates/kernel/tests/**`.
Must not change: the vectors, `crates/kernel/src/canonical/**`, `crates/kernel/src/redact.rs`, `verification/**`, anything outside `crates/kernel` and `crates/core`.

## Acceptance

1. Every item above has its test, and each new test fails on the code as it is at the start of the packet (for items 4, 5, 8, 9 and 11, which change tests only: say how you showed that the changed test can fail).
2. `cargo test -p register-core -p register-kernel` passes with the regenerated vectors, unchanged.
3. `scripts/gate fast` prints `RESULT: PASS`. Mutation testing of the changed source files leaves no surviving mutant, or each survivor is listed with the reason it is equivalent.
4. What you add to the core test suite takes under 3 seconds in a debug build; say what the suite takes now.

## Out of scope

New detectors or changes to what is detected. Any change to a format. The canonical writer and the assembler. Anything in `verification/`.
