# M1-3-json-reader: tolerant JSON reader for transcripts

Milestone: M1    Agent: implementer    Depends on: none

## Goal

After this packet `core` can read one line of an agent's transcript as JSON without ever panicking, hanging or using unbounded memory, and can write a value back in compact form. Adapters, the redaction pipeline and the renderers are built on it. It is separate from the kernel's canonical codec on purpose: that one accepts a single byte form, this one accepts anything RFC 8259 allows.

## Requirements

- REQ-NFR-008: transcripts and everything fetched from a remote are untrusted input. Parsing is total and bounded.
- REQ-REDACT-004 (reader part): a redacted JSON transcript stays valid JSON with the same structure. So the reader must not lose information: key order, duplicate keys and the exact text of numbers survive a parse and a write.

## Design

Read FORMATS §5, ARCHITECTURE §6 and §7.2, and the `verifiable-rust` skill first. Another agent is working in `crates/kernel` at the same time (packet M1-1); see "Working beside another agent" below.

One new module, `crates/core/src/json.rs` (or a directory `json/`), declared in `lib.rs` as `pub mod json;`. Signatures are fixed; bodies and private helpers are yours.

```rust
pub enum Json {
    Null,
    Bool(bool),
    /// The number exactly as written, for example `-1.50e3`.
    Number(String),
    String(String),
    Array(Vec<Json>),
    /// Members in input order; duplicate keys are kept.
    Object(Vec<(String, Json)>),
}
pub struct Limits { pub max_bytes: usize, pub max_depth: usize }
impl Limits { pub const TRANSCRIPT_LINE: Limits /* 8 MiB, depth 64 */ }

pub enum JsonError { /* your variants; each carries the byte offset */ }

/// The JSON value that `text` holds: one value, with optional whitespace around it.
pub fn parse(text: &[u8], limits: Limits) -> Result<Json, JsonError>
/// `value` in compact form: no whitespace, members in order, numbers as written.
pub fn write(value: &Json) -> String
/// Appends `text` as a JSON string, with its quotes, to `out`.
pub fn write_string(text: &str, out: &mut String)
```

`Json` derives `Debug, Clone, PartialEq, Eq`. Accessors: `as_str`, `as_bool`, `as_array`, `as_object`, `get(&self, key: &str) -> Option<&Json>` (the first member with that key), `as_u64` and `as_i64` (only for numbers written as plain integers that fit; `1.0` and `1e3` give `None`).

Rules:

- Grammar: RFC 8259. One value per input; leading and trailing whitespace (space, tab, CR, LF) allowed; anything else after the value is an error. A leading UTF-8 byte order mark is an error.
- Strings decode all escapes (`\" \\ \/ \b \f \n \r \t \uXXXX`, hex in either case, surrogate pairs combined). A lone or reversed surrogate escape is an error, because the result could not be valid UTF-8. `\u0000` is accepted and decodes to U+0000. Raw bytes below 0x20 inside a string are an error. The input must be valid UTF-8.
- Numbers are validated against the grammar and kept as text. No conversion to float, ever.
- Depth: a scalar at the top is depth 1. Parsing uses an explicit stack, not recursion, and stops with an error at `max_depth + 1`. Input longer than `max_bytes` is refused before parsing.
- `write` escapes `"`, `\` and bytes below 0x20 (as `\u00XX`, lowercase hex) and writes everything else literally, including `/`, U+007F, U+2028 and non-ASCII characters. This is the same escaping as FORMATS §1, so that output is stable: `write(parse(write(v))) == write(v)`.
- `write` on a value deeper than any limit must not overflow the stack: values can only come from `parse` (depth at most 64) or from code, so document that `write` handles depth up to 64 by design and use an explicit stack or a depth-bounded recursion.
- Dropping a deep `Json` must not overflow the stack either; with depth at most 64 the derived drop is fine. Say so in a comment.

Errors derive `Debug, Clone, PartialEq, Eq` and implement `Display`. No `String` payloads beyond what is needed to name the problem; never include input content in an error (transcripts are sensitive): offsets and kinds only.

## Files

May create or change: `crates/core/src/lib.rs` (the module line and the crate doc comment only), `crates/core/src/json.rs` or `crates/core/src/json/**`, `crates/core/tests/**`.
Must not change: `crates/kernel/**`, other crates, `Cargo.toml` files (no new dependencies).

## Acceptance

1. `scripts/gate fast` prints `RESULT: PASS`.
2. A table of at least 40 accepted inputs with expected values and at least 60 rejected inputs, covering every rule above: each escape, surrogate pairs (`"\ud83d\ude00"` is U+1F600), lone high and lone low surrogates, number forms (`0`, `-0`, `1.5`, `1e10`, `1E+2`, `-1.50e-3` accepted; `01`, `+1`, `1.`, `.5`, `1e`, `0x10`, `NaN`, `Infinity`, `--1` rejected), trailing commas, missing colons, unterminated strings and containers, invalid and overlong UTF-8, comments, single quotes, a byte order mark, two values, empty input, whitespace only. Tests named for REQ-NFR-008.
3. Order and duplicates: `{"b":1,"a":2,"b":3}` parses to three members in that order and writes back identically (REQ-REDACT-004).
4. Numbers: `[1.0,1e3,-0,10000000000000000000000,42,-7]` writes back byte for byte. `as_u64` is `Some(42)` for `42` and `None` for the other five; `as_i64` is `Some(42)`, `Some(-7)`, `Some(0)` for `-0`, and `None` for `1.0`, `1e3` and the 23-digit number.
5. Depth and size: depth 64 accepted, 65 refused; a line of `max_bytes + 1` refused; 100,000 nested `[` are refused quickly and without a stack overflow (run it in a test).
6. Property tests with a seeded generator (see the skill), at least 5,000 cases each, the seed printed on failure: (a) for random `Json` values built by the generator, `parse(write(v)) == v`; (b) for random byte strings and for mutated valid documents, `parse` returns without panicking; (c) for every input that parses, `write(parse(x))` parses to the same value.
7. The five JSON lines shown in FORMATS §5.1 (the header and the four entries; copy them into the test) parse, and `get("kind")`, `get("tool")`/`get("name")` give the expected strings.

## Working beside another agent

Packet M1-1 is being implemented in `crates/kernel` at the same time. While you iterate, run your own crate only: `nix develop -c cargo test -p register-core` and `nix develop -c cargo clippy -p register-core --all-targets -- -D warnings`. If `scripts/gate fast` fails only because of files in `crates/kernel`, that is the other agent's work in progress: wait a minute and run it again (up to about ten times) before you report `GATE-BLOCKED`. Never edit their files.

## Out of scope

Reading whole files or splitting them into lines. Agent-specific field names (adapters, M3). Redaction and the detectors (M1-5). Record schemas (M1-4). Pretty printing (render).

Corrected after the report: the packet first named REQ-REDACT-003 for the structure rule; the right ID is REQ-REDACT-004, which the implementer used.
