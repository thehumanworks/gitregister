# M1-2-names-union-replace: kernel names, map union and the redaction barrier

Milestone: M1    Agent: implementer    Depends on: M1-1-hash-codec

## Goal

After this packet the kernel has the remaining three primitives: validators and builders for every identifier, ref name and tree path (so no other code ever formats one by hand), the union that merges ledgers, and the `Redacted` type with span replacement and the assembler, which is the only way transcript text can become bytes to store.

## Requirements

- REQ-STORE-006: a record's path is derived from its fields and its hash (the path builders and parsers).
- REQ-LEDGER-002: merging two ledgers is a union that loses nothing and reports a conflict instead of choosing (K3).
- REQ-REDACT-001: transcript bytes reach storage only through the redaction type (the type, K4, the assembler).
- REQ-NFR-008: names from a remote or from configuration are validated before use and can never be read as an option (K6).

## Design

Read FORMATS §1 to §5, ARCHITECTURE §6 and §8.3, and the `verifiable-rust` skill first. `crates/kernel/src/{sha256,canonical,limits}.rs` exist (packet M1-1): use `sha256::hex_digest`; add constants to `limits`. Signatures below are fixed; bodies, private helpers and error details are yours.

**`names`**: grammar in FORMATS §2. Every function is total; nothing here allocates more than its output.

```rust
pub fn is_commit_id(text: &str) -> bool        // 40 or 64 lowercase hex
pub fn is_hash_id(text: &str) -> bool          // 64 lowercase hex: session, record and snapshot IDs
pub fn is_provider(text: &str) -> bool
pub fn is_native_id(text: &str) -> bool
pub fn is_remote_name(text: &str) -> bool
/// (provider, native session ID) when `key` is a valid session key.
pub fn split_session_key(key: &str) -> Option<(&str, &str)>
/// The session ID of a valid session key.
pub fn session_id(key: &str) -> Option<String>

pub const LEDGER_REF: &str = "refs/register/ledger";
pub fn session_ref(session_id: &str) -> Option<String>
pub fn remote_ledger_ref(remote: &str) -> Option<String>
pub fn remote_session_ref(remote: &str, session_id: &str) -> Option<String>
/// The session ID in a local session ref name, when the name is exactly what `session_ref` builds.
pub fn parse_session_ref(name: &str) -> Option<&str>
/// The same for `refs/register/remotes/<remote>/sessions/...` of the given remote.
pub fn parse_remote_session_ref<'a>(remote: &str, name: &'a str) -> Option<&'a str>

pub const LEDGER_FORMAT: &[u8] = b"gitregister-ledger 1\n";
pub const SESSION_FORMAT: &[u8] = b"gitregister-session 1\n";
pub const FORMAT_PATH: &str = "format";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerPath<'a> {
    Link { commit: &'a str, record: &'a str },
    Void { commit: &'a str, record: &'a str },
    Session { session: &'a str, record: &'a str },      // `session` is a session ID
    Tombstone { session: &'a str, record: &'a str },
}
/// The tree path of FORMATS §3, when every part is valid.
pub fn ledger_path(path: LedgerPath<'_>) -> Option<String>
/// The parts of a ledger tree path, when it is exactly what `ledger_path` builds.
pub fn parse_ledger_path(path: &str) -> Option<LedgerPath<'_>>

/// True for a class directory name of FORMATS §3.0: `[a-z]{1,16}`.
pub fn is_class(text: &str) -> bool
/// Any path of the shape `<class>/<kk>/<key>/<record id>` (FORMATS §3.0), whatever the class: `key` is a commit ID or a 64-hex ID,
/// `<kk>` its first two characters, `record` a 64-hex ID. Used for records of unknown format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordPath<'a> { pub class: &'a str, pub key: &'a str, pub record: &'a str }
pub fn parse_record_path(path: &str) -> Option<RecordPath<'_>>

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionPath<'a> { Manifest { snapshot: &'a str }, Transcript { snapshot: &'a str } }
pub fn session_path(path: SessionPath<'_>) -> Option<String>
pub fn parse_session_path(path: &str) -> Option<SessionPath<'_>>
```

A parser accepts exactly the output of its builder: the fan-out directory must equal the first two characters of the ID that follows, and nothing may precede or follow. `FORMAT_PATH` is not a `LedgerPath`; callers handle it.

**`union`**

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnionError<K> {
    /// An input is not strictly increasing by key. `second` says which input.
    Unsorted { second: bool },
    /// Both inputs have this key with different values. The smallest such key.
    Conflict(K),
}
/// The entries of both inputs, sorted by key.
pub fn union<K: Ord + Clone, V: Eq + Clone>(a: &[(K, V)], b: &[(K, V)]) -> Result<Vec<(K, V)>, UnionError<K>>
```

One merge pass over the two slices. Sortedness of `a` is checked first, then `b`, then conflicts. `V: Eq` is deliberate: the laws of K3 need a value to equal itself.

**`redact`**

```rust
/// Text that has been through redaction. Only this module can build one.
pub struct Redacted { /* private: bytes: Vec<u8>, count: u32 */ }
impl Redacted {
    pub fn as_bytes(&self) -> &[u8]
    pub fn as_str(&self) -> &str          // always valid UTF-8; return "" rather than panic if that were ever false
    /// How many markers were written.
    pub fn count(&self) -> u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span<'k> { pub start: usize, pub end: usize, pub kind: &'k str }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanProblem { Empty, Reversed, OutOfRange, SplitsCharacter, BadKind }
/// The first span, in input order, that is not valid, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpanError { pub index: usize, pub problem: SpanProblem }

/// `text` with every span replaced by `[REDACTED:<kind>]`.
pub fn replace(text: &str, spans: &[Span<'_>]) -> Result<Redacted, SpanError>
/// True when `kind` may appear in a marker: `[a-z0-9-]{1,24}`.
pub fn is_kind(kind: &str) -> bool

/// Builds a stored transcript from redacted pieces and JSON structure.
pub struct Assembler { /* private */ }
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssembleError { NotStructural { offset: usize }, TooLarge }
impl Assembler {
    pub fn new(max_bytes: usize) -> Self
    /// Appends redacted text as it is.
    pub fn text(&mut self, piece: &Redacted) -> Result<(), AssembleError>
    /// Appends redacted text as a JSON string with its quotes, in the stored form of FORMATS §5: `"` and `\` escaped, U+0008, U+000C, U+000A, U+000D and U+0009
    /// as `\b`, `\f`, `\n`, `\r`, `\t`, every other byte below 0x20 (U+0000 included) as `\u00XX` with lowercase hex, the rest literal.
    pub fn json_string(&mut self, piece: &Redacted) -> Result<(), AssembleError>
    /// Appends JSON structure. Every byte must be one of `{}[]:,0123456789-+.eE`, a letter of `true`, `false` or `null`, or a newline.
    pub fn structural(&mut self, bytes: &[u8]) -> Result<(), AssembleError>
    pub fn finish(self) -> Redacted
}
```

Rules for `replace`: validate every span first (in input order: `Empty` when `start == end`, `Reversed` when `start > end`, `OutOfRange` when `end > text.len()`, `SplitsCharacter` when either end is not a character boundary, `BadKind`), then sort by start, longer first on ties, with a stable sort so that spans equal in both keep their input order (callers put the preferred kind first), merge spans that overlap or touch into one that keeps the kind of the first, then write the output in one pass over the text. The cost is one sort of the spans plus one pass; do not promise or test linear time in the number of spans. `count` is the number of markers, saturating. With no spans the output is the input and `count` is 0. An `Assembler` adds the counts of its pieces; after an error it must not be used to produce output that contains the rejected bytes (the simplest way: an error leaves the assembler unchanged).

`Redacted` implements `Clone`, `PartialEq`, `Eq`, and a hand-written `Debug` that prints only the length and count, never the content. It implements no `From`, `Default`, `FromStr` or `Deref`, and has no public field or constructor. `SpanError` and `AssembleError` implement `Display`.

`json_string` does its own escaping and cannot use `canonical::write_string`: transcripts may contain U+0000 (tool output) and canonical strings may not, and the stored form uses the five short escapes where the canonical form uses `\u00XX`. Keep the two escapers next to each other in tests: for text without any character below U+0020 they must give the same bytes.

What the types guarantee, to be stated in the module's doc comment in these terms: every byte of an assembled transcript came from `replace` or is a structural byte of the alphabet. They do not guarantee that a detector ran (`replace(text, &[])` is allowed and returns the text) or that the structure is valid JSON; `core` tests those (packet M1-5).

**A ceiling for the canonical codec** (design review 2): `encode_with` and `decode_with` recurse once per level, up to the caller's `max_depth`. Add `limits::MAX_DEPTH_CEILING: usize = 64` and make both functions treat a larger `max_depth` as 64, so no caller can ask for unbounded recursion. This is the only change to the canonical module.

## Files

May create or change: `crates/kernel/src/lib.rs` (module lines and the crate doc comment only), `crates/kernel/src/{names,union,redact}.rs`, `crates/kernel/src/limits.rs` (add constants only), `crates/kernel/src/canonical.rs` and `canonical/{reader,writer}.rs` (the depth ceiling only), `crates/kernel/tests/**` (new files; in existing test files only add tests).
Must not change: `hex.rs`, `sha256.rs`, other crates, `docs/spec/vectors/**`, `Cargo.toml` files.

## Acceptance

1. `scripts/gate fast` prints `RESULT: PASS`.
2. `names`: every line of `docs/spec/vectors/ids.txt` passes (the file's header explains the line kinds; `session` lines check `session_id` and `session_ref`; values after `bad-` are hex of the text, `-` for empty). Tests named for REQ-STORE-006 and REQ-NFR-008.
3. K6 as property tests (seeded generator, at least 5,000 cases, seed printed on failure): for random valid parts, `parse_ledger_path(ledger_path(p)) == Some(p)` and the same for session paths and session refs; for random strings (including ones built by mutating a valid path by one byte), a parser returns `None` or a value that the builder turns back into the identical string; no built name contains `..`, an empty component, or a component starting with `-`; builders return `None` for any invalid part (table: uppercase hex, wrong length, a remote name from the `bad-remote` lines, a path with `../`). Each builder's output is also checked against its own grammar written out in the test (the fixed words, `/`, hex IDs, and for session paths the literal `manifest` or `transcript`). `parse_record_path` accepts every built ledger path and returns its class, key and record; accepts `notes/ab/<40 or 64 hex starting with ab>/<64 hex>`; refuses a wrong fan-out directory, a class with an uppercase letter or 17 characters, a short record ID, and a fifth component.
4. `union`: every line of `docs/spec/vectors/union.txt` passes. K3 as property tests over random sorted maps with small key and value ranges (so that overlaps and conflicts are common): commutative, associative, idempotent; the result is strictly sorted; contains every entry of both inputs and no other; `Conflict(k)` is returned exactly when some key has different values, and `k` is the smallest such key; unsorted or duplicate-key input gives `Unsorted` with the right `second`. Tests named for REQ-LEDGER-002.
5. `replace` table tests (REQ-REDACT-001): no spans; one span; spans given out of order; overlapping; touching; nested; identical; a span covering the whole text; multi-byte characters next to span ends; each `SpanProblem` with the index of the first bad span when several are bad; two spans with equal start and end and different kinds give the kind of the one given first; a 24-character kind accepted and a 25-character kind refused. K4 as property tests: for random text (including multi-byte characters) and random valid spans, the output is valid UTF-8, has exactly as many markers as merged spans, and removing the markers from the output gives the input with the merged spans cut out, in order.
6. `Assembler`: a line `{"k":"v"}` built from structure and two redacted strings equals those bytes; a string with `"`, `\`, a tab, a line feed, U+0000, U+001F, U+007F and a non-ASCII character is written as `"\"\\\t\n\u0000\u001f` followed by the two literal characters and `"`; each of the 32 characters below U+0020 has the expected escape (table); for random text without characters below U+0020, `json_string` and `canonical::write_string` give the same bytes; each structural byte in the alphabet is accepted and every other byte value (all 256 checked) is refused with its offset; an error leaves `finish()` equal to what it was before the failing call; `max_bytes` is enforced with `TooLarge`; counts add up.
7. `format!("{:?}", redacted)` for a `Redacted` holding the text `hunter2` does not contain `hunter2`.
8. The depth ceiling: `decode_with` and `encode_with` given `max_depth: usize::MAX` refuse a value 65 levels deep with `TooDeep` and accept one 64 levels deep (with `max_bytes` raised for the test); the default limits behave as before.
9. Vectors that look wrong are reported, not changed.

## Out of scope

Detectors and text units (M1-5). Record schemas (M1-4). Reading Git trees (M1-6, M2). Kani harnesses.
