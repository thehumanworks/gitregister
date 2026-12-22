# M1-5-detectors: secret detectors and the redaction pipeline

Milestone: M1    Agent: implementer    Depends on: M1-2-names-union-replace, M1-3-json-reader

## Goal

After this packet `core` can take the bytes of a transcript and return the redacted transcript as a `register_kernel::redact::Redacted`, together with a report of what was found (kinds, lines, lengths; never the text). This is the only path by which a transcript becomes storable, and the same code answers `redact --check`.

## Requirements

- REQ-REDACT-001: the result is a `Redacted`, built only through the kernel's `replace` and `Assembler`.
- REQ-REDACT-002: every kind of `docs/spec/DETECTORS.md` §2 and §3, with fixtures.
- REQ-REDACT-003: user literals and environment values; refused literals.
- REQ-REDACT-004: never panics, bounded work, bytes outside spans unchanged, one marker per merged span, the same result when applied twice, JSON lines stay valid JSON with the same structure.
- REQ-STORE-005 (pure part): input or output above the size limit is refused whole.
- REQ-NFR-008: total on any bytes.

## Design

`docs/spec/DETECTORS.md` is the specification of the detectors; read all of it, then ARCHITECTURE §6 and the `verifiable-rust` skill. No regular-expression engine: each detector is a hand-written scanner over bytes of a `&str`.

Two modules in `crates/core/src`, declared in `lib.rs`: `pub mod detect; pub mod redaction;`. Names below are fixed; the rest is yours.

```rust
// detect
pub struct Finding { pub start: usize, pub end: usize, pub kind: &'static str }
/// Every kind a marker can carry, in the row order of DETECTORS.md, then "literal", "env".
pub const KINDS: &[&str];
/// User-defined secrets, validated.
pub struct Custom { /* private */ }
pub enum CustomError { TooShort { index: usize }, TooLong { index: usize }, InsideMarker { index: usize }, TooMany }
impl Custom {
    pub fn none() -> Custom
    /// `literals` must all be valid (DETECTORS §4). `env_values` that are not valid are skipped; their indexes are returned by `skipped_env`.
    pub fn new(literals: &[String], env_values: &[String]) -> Result<Custom, CustomError>
    pub fn skipped_env(&self) -> &[usize]
}
/// All findings in one text unit, unmerged, in the order found.
pub fn scan(text: &str, custom: &Custom) -> Vec<Finding>
/// True when `key` is a name whose value is a secret (DETECTORS §3, "Name").
pub fn is_secret_name(key: &str) -> bool

// redaction
pub struct Options<'a> { pub custom: &'a Custom, pub max_bytes: usize }   // max_bytes applies to input and to output
pub struct Found { pub kind: &'static str, pub line: u64, pub bytes: u64 }   // one per marker written; line counts from 1
pub struct Outcome { pub transcript: Redacted, pub found: Vec<Found>, pub lines: u64 }
pub enum RedactionError { InputTooLarge, OutputTooLarge, Internal(&'static str) }
/// The redacted form of a transcript.
pub fn redact_transcript(input: &[u8], options: &Options<'_>) -> Result<Outcome, RedactionError>
/// The redacted form of one piece of text that is not a transcript (a title, a commit message shown in output).
pub fn redact_text(text: &str, custom: &Custom) -> Result<Redacted, RedactionError>
```

Pipeline rules (fixed):

- Lines are split at LF. A CR before the LF belongs to the line and is kept. The final line may lack an LF; the output ends with LF exactly when the input does. An empty input gives an empty output.
- A line that `crate::json::parse` accepts (with `Limits::TRANSCRIPT_LINE`) is walked without recursion beyond the reader's depth limit: structure goes to `Assembler::structural`, each key and each string value is scanned, replaced with `redact::replace`, and written with `Assembler::json_string`. Numbers, `true`, `false`, `null` are structural. Whitespace between tokens is dropped (compact form).
- A member whose key satisfies `is_secret_name` and whose value is a string: the whole value is one `assignment` span, unless the value is one of the exceptions of DETECTORS §3 (then it is scanned like any other string).
- Any other line (not valid JSON, or beyond the reader's limits) is one text unit: decode as UTF-8 with U+FFFD for invalid sequences, scan, replace, write with `Assembler::text`.
- `SpanError` from the kernel means a detector produced a bad span: return `Internal` with the detector's kind. Never fall back to writing unredacted text.
- `Found.bytes` is the length of the merged span that the marker replaced.

Stability (DETECTORS §1): implement the "never inside a marker" rule once, in `scan`, by finding marker ranges in the unit first (a marker is `[REDACTED:` + a kind from `KINDS` + `]`) and dropping or trimming findings that fall inside one; say in the report how you handled a finding that partly overlaps a marker (it must still lead to a stable result).

## Files

May create or change: `crates/core/src/lib.rs` (module lines and doc comment only), `crates/core/src/detect.rs` or `detect/**` (one file per detector family is welcome), `crates/core/src/redaction.rs`, `crates/core/tests/**` including `crates/core/tests/fixtures/detect/**`.
Must not change: `crates/kernel/**`, `crates/core/src/json*`, `crates/core/src/{ids,record}*`, other crates, `Cargo.toml` files.

## Acceptance

1. `scripts/gate fast` prints `RESULT: PASS`.
2. Fixtures per kind as DETECTORS §5 requires: at least 6 "must match" with exact expected spans and at least 8 "must not match" per row, including every item of the §5 list where it applies. All fixture secrets are synthetic and built in the test from parts (so that no secret scanner flags this repository): for example `format!("gh{}_{}", "p", "a1B2".repeat(9))`. Tests named for REQ-REDACT-002.
3. Assignment exceptions: a table that covers every bullet of DETECTORS §3, both directions.
4. JSON structure: `{"password":"hunter2-long","note":"x","nested":{"api_key":"k","list":["ghp_…"]}}` (token built as above) is redacted to valid JSON with the same keys in the same order and three markers; the output parses with `crate::json::parse` and has the same shape (a helper compares structure ignoring string contents). Named for REQ-REDACT-004.
5. Idempotence, as a property test (seeded, at least 3,000 cases): build transcripts from random JSON lines and random text lines with secrets of every kind planted at random places and in random contexts (inside a URL, after `Authorization:`, as an assignment value, next to another secret, next to an existing marker); then `redact(redact(x).bytes) == redact(x).bytes` and the second pass reports no findings. Any counterexample is a finding for the report if you cannot fix it inside the grammar: do not weaken the property.
6. Unchanged bytes: for text lines, removing the markers from the output gives the input with the merged spans removed (property test). For JSON lines, every string that contained no finding is equal after parsing input and output.
7. Totality: random bytes, invalid UTF-8, lines of 1 MiB without LF, NUL bytes, a JSON line 65 levels deep (must be treated as text, not fail), CRLF input. No panic; output is valid UTF-8.
8. Size: input of `max_bytes + 1` gives `InputTooLarge`; an input whose redacted form exceeds `max_bytes` gives `OutputTooLarge`.
9. Bounded work: for each detector, 1 MiB of the worst input you can construct (say which in the report: repeated prefixes, long character runs, unterminated blocks) is scanned in under 5 seconds in a debug build, asserted by a test that measures nothing itself but would time out the gate otherwise: keep such tests few and sized so that the whole core test suite stays under about 30 seconds.
10. `Custom::new`: each error; literals found everywhere including inside JSON keys; a literal equal to a kind name or to `REDACTED` is refused; overlapping literals give one marker.
11. No test prints a finding's text. `Found` and `Finding` have no field that could hold it.

## Out of scope

Reading files or the environment (host, M2). The `redact --check` command (M2). Adapters. Stats such as prompt counts. Changing the kernel.
