# M1-5-detectors: secret detectors and the redaction pipeline

Milestone: M1    Agent: implementer    Depends on: M1-2-names-union-replace, M1-3-json-reader

## Goal

After this packet `core` can take the bytes of a transcript and return the redacted transcript as a `register_kernel::redact::Redacted`, together with a report of what was found (kinds, lines, lengths; never the text). This is the only path by which a transcript becomes storable, and the same code answers `redact --check`.

## Requirements

- REQ-REDACT-001: the result is a `Redacted`, built only through the kernel's `replace` and `Assembler`.
- REQ-REDACT-002: every kind of `docs/spec/DETECTORS.md` §2 and §3, with fixtures.
- REQ-REDACT-003: user literals and environment values; refused literals.
- REQ-REDACT-004: never panics, bounded work, one marker per merged span, the same result when applied twice; text lines keep every byte outside the spans; JSON lines stay valid JSON with the same structure, key order, numbers and string contents outside the spans; what is stored can be read back.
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
pub struct Options<'a> { pub custom: &'a Custom, pub max_bytes: usize, pub line: crate::json::Limits }   // max_bytes applies to input and to output; `line` is the reader's limit for one line (normally `Limits::TRANSCRIPT_LINE`)
pub struct Found { pub kind: &'static str, pub line: u64, pub bytes: u64 }   // one per marker written; line counts from 1
pub struct Outcome { pub transcript: Redacted, pub found: Vec<Found>, pub lines: u64 }
pub enum RedactionError { InputTooLarge, OutputTooLarge, LineTooLong { line: u64 }, Internal(&'static str) }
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
- Everything stored must be readable again (FORMATS §5): if the stored form of a JSON line is longer than `options.line.max_bytes` (possible only when markers are longer than what they replace), return `LineTooLong` with the line number. A source line that is too long or too deep for the reader was already handled as text by the rule above and is not an error.
- A line is classified again after redaction (FORMATS §5): if the redacted form of a text line parses as JSON within `options.line`, process that redacted text again as a JSON line and store the result. This can happen when a marker is shorter than its secret and brings an over-long line under the limit. It goes one way only (a JSON line's stored form is always JSON), so one extra pass is enough; a third classification is an `Internal` error.
- `SpanError` from the kernel means a detector produced a bad span: return `Internal` with the detector's kind. Never fall back to writing unredacted text.
- `Found.bytes` is the length of the merged span that the marker replaced.

Stability (DETECTORS §1, "Stable", version 2; see "Revision 2" below): implement the marker rules once, by finding marker ranges in the unit first (a marker is `[REDACTED:` + a kind from `KINDS` + `]`). Tokens, literals and environment values that would share a byte with a marker are dropped whole. For the value rows a marker ends whatever is being read. The position right after a marker is not a left boundary.

**The stored form (FORMATS §5).** `Assembler::json_string` writes the short escapes `\b`, `\f`, `\n`, `\r`, `\t`. `crate::json::write_string` (packet M1-3) still writes those five as `\u00XX`: change it to the short forms in this packet, with its tests, so that the two writers agree. After that, a JSON line with no finding is stored as exactly `json::write(&json::parse(line))`, and no stored line without a finding is longer than its source.

## Files

May create or change: `crates/core/src/lib.rs` (module lines and doc comment only), `crates/core/src/detect.rs` or `detect/**` (one file per detector family is welcome), `crates/core/src/redaction.rs`, `crates/core/tests/**` including `crates/core/tests/fixtures/detect/**`.
May also change: `crates/core/src/json/write.rs` and the escape expectations in `crates/core/tests/json*.rs`, for the short escapes only.
Must not change: `crates/kernel/**`, the rest of `crates/core/src/json*`, `crates/core/src/{ids,record}*`, other crates, `Cargo.toml` files.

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
12. Every text unit is scanned (this is what the type barrier cannot show, ARCHITECTURE §6): one synthetic token planted, in turn, in a key, in a string value at depth 1, 5 and 60, in an array element, in a line that is not JSON, in a line beyond the depth limit, in the last line without LF, and in a string with an escaped line break before it. Each time `Outcome.found` has exactly one entry of the right kind and line, and the token's text is absent from the output. Measure with `found`, never by counting marker-shaped substrings in the output: add a case whose input already contains the text `[REDACTED:jwt]` and assert that `found` is empty and the output equals the stored form of the input.
13. Stability at marker edges (DETECTORS §1), with literals of valid length (4 bytes or more): the literals `wxyz` and `q[REDACTED` on the input `qwxyz` (replacing the first must not create a match of the second); a token that needs a left boundary placed directly after a secret that is replaced (`<literal><AKIA…>`); a value that is partly a marker. Redacting twice gives the same bytes in each case. And the reclassified line: with `line.max_bytes` set to 200, a JSON line of 210 bytes that holds a 60-byte synthetic secret is text on the first look, JSON after replacement; the output is its stored JSON form, `found` has the secret once, and a second pass over the output changes nothing.
14. Stored lines: with `line.max_bytes` set small, a JSON line that fits before redaction and not after gives `LineTooLong` with its line number; a JSON line with no finding is stored as exactly `json::write(&json::parse(line))` and is never longer than the source line (property test over random JSON text with whitespace and every escape spelling); `Assembler::json_string` and `json::write_string` give the same bytes for random text.

## Revision 2 (after the first report)

The first report showed that version 1 of the grammar let realistic secrets through. `docs/spec/DETECTORS.md` is now **version 2**: read all of it again; it replaces what you implemented wherever the two differ. The public API of this packet does not change. What changes, in short (the specification is the authority, this list is a guide):

- **Left boundary** also after `\uXXXX` (you already have the five letters).
- **Stable rule 2** replaces "a finding that touches a marker is dropped" for rows 1, 12, 13 and §3: a marker ends whatever is being read; a cut value is reported, with the cut exceptions. Tokens, literals and environment values keep the old rule (rule 1).
- **Stable rule 3**: the start of a marker counts as a byte of the class in "not followed by" (rows 7, 8, 10); the place after a marker is never the start of a row 8 match. Detectors no longer look at each other's findings (row 8 still follows row 7): the "starts of the findings so far" mechanism and the order that it needed go away.
- **No maximum length** for names and values; quoted values without a closing quote run to the end of the line; the whole search stays linear (acceptance 9).
- **Row 1**: ` BLOCK` (PGP); a marker ends the block; without an end line the value is the run of key-body bytes, not the rest of the unit. **Row 12**: the JSON member rule, references are not reported, backslashes before the closing quote. **Row 13**: no condition on what follows the `@`; user and password without maximum. **Rows 15 to 17**: three new token kinds (so `KINDS` grows; keep its order as the packet says).
- **Every start is tried**, also inside another finding (you skipped to the end of a reported value).
- **§3**: more name endings, quotes with 0 to 7 backslashes, the separators, flags, env-file lines, the `name`/`value` member pair, the reference shapes (each can be decided without reading the whole value), the cut exceptions, and the backslashes before a cutting marker.
- The second model attacked the first draft of version 2 and found two inputs where a user literal swallows a quote (`docs/plan/reviews/detectors-v2.md`, section 1). The text now covers them; put both, at every `n` from 0 to 7 and at both ends of a value that is reported and of one that an exception covers, into the tests of acceptance 16.
- Your readings 8, 9 and 10 are confirmed: a CR at the end of a JSON line is whitespace and is dropped (a text line keeps it); `{"token":"ghp_…"}` is a `github-token`; `glpat-` with 19 characters and a full stop is no match. `Redacted::count()` may be lower than `found.len()`; `found` is what callers use. The limit of 1,000,000 lines is the caller's to check with `Outcome.lines`.

Added acceptance, besides everything above (which still holds, with fixtures brought to version 2):

15. Fixtures for every new shape of §2 and §3, both directions, and the marker fixtures that DETECTORS §5 now requires for every value row and each cut exception.
16. The idempotence properties (acceptance 5) get a harder generator. It must also produce: markers of every kind already in the input, at random places and in particular inside and around names, schemes, separators, quotes, values, URLs and key blocks; user literals that hold blanks, quotes, LF, backslashes, brackets, `@`, `:`, `=`, and literals that are parts of the nine words, of a scheme, of a name and of a separator; values of every form of §3 (quoted with each `n`, unquoted, env-file line, flag) with and without a closing quote; every exception of §3; one secret directly before and after another. The two properties stay as they are: the second pass changes nothing and reports nothing.
17. Rule 2 does what it is for (property test): in a text with a marker inside or right after a value of rows 1, 12 and 14, the part of the value before the marker is absent from the output, unless a cut exception applies; and for each cut exception a table test shows the value kept.
18. The detectors are independent: `scan` gives the same findings for a unit whichever order the detectors run in (test this by construction if the code makes the order a parameter, otherwise explain in the report why it holds).
19. Bounded work, new worst cases in the 1 MiB test: an opening quote of each of the 24 kinds with no closing quote, many times on one line; a value that an exception covers and that holds many names; a name of 1 MiB; a URL user of 1 MiB with no `:`; `-----BEGIN … PRIVATE KEY-----` lines with a marker after each.
20. Run the long release-build check again with the new generator (the same sizes as your first one, in a scratch copy) and report its result, and run mutation testing on every file you changed.

If a property fails and you cannot make it hold within the grammar as written, do not weaken the property and do not change the grammar by yourself: report the smallest failing input and stop on that point.

## Revision 3 (after the second report)

The long run found two inputs where a second pass reported more. Both are settled in `docs/spec/DETECTORS.md`:

- **A line ends before the first CR or LF** (§1). This is simpler than the rule the report proposed and is not the same: a CR in the middle of a line ends a quoted value too.
- **A value to the end of the word** is left alone only when the unquoted value at the same place is left alone too (§3). This is the report's proposal 2.
- The five readings of the report's point 3 are confirmed; three of them are now in the text.

Added acceptance:

21. Both inputs of the report are table tests, with their neighbours: the CR case for each quote kind and each exempt value, with a literal that takes the LF, the CR, both, and the CR with bytes before it; the line-start case for each first character of the cut exceptions and each stopper of the unquoted form.
22. The long release-build run (same sizes) holds for all nine properties with the code as it is in the repository, not in a scratch variant, and the report says so with the number of seeds.
23. The generator of the gate's own property run produces both families (a seed count that fits the time limit is enough; say in the report how often each family comes up).

## Out of scope

Reading files or the environment (host, M2). The `redact --check` command (M2). Adapters. Stats such as prompt counts. Changing the kernel.
