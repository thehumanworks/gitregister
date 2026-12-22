# M1-3-json-reader: report

Implementer: Opus 5.6. Accepted by the architect on 2026-12-22 after reading the diff and running the crate's tests and clippy.

PACKET: M1-3-json-reader
STATUS: done
REQS: REQ-NFR-008 (JSON reader part), REQ-REDACT-004 (reader and writer part only)

## What changed
- `crates/core/src/lib.rs`: `pub mod json;`.
- `crates/core/src/json/mod.rs`: `Json` and its accessors, `Limits` with `TRANSCRIPT_LINE`, `JsonError` with `Display`. Each error variant holds only a byte offset.
- `crates/core/src/json/parse.rs`: `parse`, with an explicit stack and no recursion.
- `crates/core/src/json/write.rs`: `write` (explicit stack) and `write_string`.
- `crates/core/tests/json.rs`: example tests; the rejected-input table checks the error kind and offset of every entry.
- `crates/core/tests/json_properties.rs`: property tests.
- `crates/core/tests/support/mod.rs`: seeded generator that prints the seed and a halved input on failure.

## Evidence
- gate: `RESULT: PASS` reported by the implementer; the architect ran `cargo test -p register-core` (19 tests pass) and `cargo clippy -p register-core --all-targets -- -D warnings` (clean) while M1-1 was still in progress in the tree.
- property tests: a_written_value_parses_to_itself (6,000 cases), every_way_to_write_a_value_parses_to_it (6,000), no_input_makes_the_reader_panic (24,000), whatever_parses_survives_rewriting (24,000).
- mutation check by hand: depth comparison `>=` to `>` caught by nesting_stops_at_the_limit; an out-of-range index in the `\b` escape caught by three property tests; accepting `\e` caught by every_ascii_character_is_taken_only_where_the_grammar_allows_it.
- `cargo mutants --package register-core`: 113 mutants, 105 caught, 8 unviable, 0 missed (implementer's run).

## Known gaps
- `parse` was not compared with another JSON implementation.
- Memory is bounded but large for a hostile line: an 8 MiB line of `[0],[0],...` peaked at about 400 MB in a release build (single run). Ordinary 8 MiB lines: about 52 MB.

## Decisions by the architect
1. The packet named the wrong requirement for the structure rule; corrected to REQ-REDACT-004. That requirement is not treated as covered until M1-5.
2. Memory for hostile lines: accepted for now. A limit on the number of values per line is recorded for the hardening milestone (M7).
3. `write` copies `Json::Number` text unchecked. Code that builds numbers itself must pass valid number text; the redaction pipeline only writes numbers that `parse` produced.
