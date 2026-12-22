# M1-1-hash-codec: kernel limits, SHA-256 and the canonical codec

Milestone: M1    Agent: implementer    Depends on: none

## Goal

After this packet the kernel can hash bytes with SHA-256 and can encode and strictly decode the canonical form of FORMATS §1. Every record ID and every stored record in the product goes through these two modules, so they must agree byte for byte with the reference vectors.

## Requirements

- REQ-STORE-006: every record is canonical, and its path ends in the SHA-256 of its bytes. Here: the hash and the encoding.
- REQ-NFR-008 (codec part): input from a remote is untrusted; the decoder is total, bounded, and never panics.
- REQ-VER-002: kernel properties K2, K5 and K7 (ARCHITECTURE §8.3) are property-tested here; model checking is a later V packet.

## Design

Read FORMATS §1 and §2, ARCHITECTURE §8, and the `verifiable-rust` skill first. Another agent is working in `crates/core` at the same time (packet M1-3); see "Working beside another agent" below.

Three new modules in `crates/kernel/src`, declared in `lib.rs` (`pub mod canonical; pub mod limits; pub mod sha256;`). Signatures are fixed; bodies, private helpers and error variant details are yours.

**`limits`**

```rust
pub const MAX_CANONICAL_BYTES: usize = 65_536;
pub const MAX_CANONICAL_DEPTH: usize = 8;
pub const MAX_INT: u64 = 9_007_199_254_740_991;   // 2^53 - 1
pub const MAX_TIME: u64 = 99_999_999_999;
/// `a + b` when that does not overflow and is at most `limit`.
pub fn bounded_add(a: usize, b: usize, limit: usize) -> Option<usize>
```

Other packets add their constants to this module later. K7: `bounded_add` returns `Some(n)` only when `n = a + b` mathematically and `n <= limit`.

**`sha256`** (FIPS 180-4, written here; no tables beyond the 64 round constants and the 8 initial values)

```rust
pub struct Sha256 { /* private */ }
impl Sha256 {
    pub fn new() -> Self
    pub fn update(&mut self, data: &[u8])
    pub fn finish(self) -> [u8; 32]
}
impl Default for Sha256
/// SHA-256 of `data`.
pub fn digest(data: &[u8]) -> [u8; 32]
/// SHA-256 of `data` as 64 lowercase hex characters.
pub fn hex_digest(data: &[u8]) -> String
```

Streaming matters: transcripts are megabytes and arrive in chunks. The total length is counted in bits in a `u64`; use wrapping arithmetic only where FIPS 180-4 defines modular addition, and say so in a comment. `update` must give the same digest however the input is split.

**`canonical`**

```rust
pub enum Value {
    Bool(bool),
    Int(u64),
    Str(String),
    Array(Vec<Value>),
    Object(BTreeMap<String, Value>),
}
pub struct Limits { pub max_bytes: usize, pub max_depth: usize }
impl Limits { pub const DEFAULT: Limits /* the two constants of `limits` */ }

pub enum EncodeError { IntTooLarge, NulInString, TooDeep, TooLarge }
pub enum DecodeError { /* your variants; each carries the byte offset */ }

/// The canonical bytes of `value`.
pub fn encode(value: &Value) -> Result<Vec<u8>, EncodeError>
pub fn encode_with(value: &Value, limits: Limits) -> Result<Vec<u8>, EncodeError>
/// The value that `bytes` encodes. Accepts exactly what `encode` can produce.
pub fn decode(bytes: &[u8]) -> Result<Value, DecodeError>
pub fn decode_with(bytes: &[u8], limits: Limits) -> Result<Value, DecodeError>
/// Appends `text` as a canonical JSON string, with its quotes, to `out`. Fails only when `text` contains U+0000.
pub fn write_string(text: &str, out: &mut Vec<u8>) -> Result<(), EncodeError>
```

`Value` derives `Debug, Clone, PartialEq, Eq`. Add small accessors that later packets need: `as_bool`, `as_u64`, `as_str`, `as_array`, `as_object`, and `get(&self, key: &str) -> Option<&Value>` for objects. `BTreeMap<String, _>` already orders keys by UTF-8 bytes. Errors derive `Debug, Clone, PartialEq, Eq` and implement `Display`.

Depth: a scalar at the top is depth 1; each array or object adds one to what it contains; `[[[[[[[1]]]]]]]` (seven arrays around a scalar) is depth 8 and accepted, eight arrays are refused. Empty arrays and objects count as their own depth only. Do not recurse without a depth check; with the limit passed down, recursion to `max_depth` is acceptable, an explicit stack is also fine.

The decoder must reject, not repair: any whitespace, unsorted or duplicate keys, `null`, a sign, a leading zero, a fraction or exponent, an integer above `MAX_INT` (including digit strings too long for `u64`), every escape other than `\"`, `\\` and `\u00XX` with `XX` lowercase hex in `01`..`1f`, a raw byte below 0x20 inside a string, invalid UTF-8, input longer than `max_bytes`, nesting deeper than `max_depth`, trailing bytes.

## Files

May create or change: `crates/kernel/src/lib.rs` (module lines and the crate doc comment only), `crates/kernel/src/{limits,sha256,canonical}.rs` (or directories of those names), `crates/kernel/tests/**`.
Must not change: `crates/kernel/src/hex.rs`, other crates, `docs/spec/vectors/**`, `Cargo.toml` files (no new dependencies, no features).

## Acceptance

1. `scripts/gate fast` prints `RESULT: PASS`.
2. `sha256`: every line of `docs/spec/vectors/sha256.txt` passes (read it with `include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/spec/vectors/sha256.txt"))`); a test hashes one million `a` bytes fed in uneven chunks and gets `cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0`; a property test splits random inputs of 0 to 300 bytes at random points and compares with `digest` of the whole (K5).
3. `canonical`: every `accept` line of `docs/spec/vectors/canonical.txt` decodes, re-encodes to the same bytes and hashes to the stated digest; every `reject` line fails to decode. Tests named for REQ-STORE-006.
4. K2 as property tests with a seeded generator (see the skill): for random values within the limits, `decode(encode(v)) == v`; for random byte strings and for mutated canonical strings (flip, insert, delete one byte), `decode` returns without panicking and, when it returns `Ok(v)`, `encode(&v)` equals the input. At least 5,000 cases each; a failure prints the seed.
5. Limits: `encode` refuses `Int(MAX_INT + 1)`, a string with U+0000, depth 9, and a value whose encoding is 65,537 bytes; it accepts exactly 65,536 bytes and depth 8. `decode_with` honours smaller limits (test with `max_bytes: 16, max_depth: 2`).
6. K7: `bounded_add` tests at `usize::MAX`, at the limit, and one above it.
7. You find a reference vector that you believe is wrong: do not change it and do not adapt the test. Report it under "Needs a decision" with your reasoning.

## Working beside another agent

Packet M1-3 is being implemented in `crates/core` at the same time. While you iterate, run your own crate only: `nix develop -c cargo test -p register-kernel` and `nix develop -c cargo clippy -p register-kernel --all-targets -- -D warnings`. If `scripts/gate fast` fails only because of files in `crates/core`, that is the other agent's work in progress: wait a minute and run it again (up to about ten times) before you report `GATE-BLOCKED`. Never edit their files.

## Out of scope

Names, refs and paths; map union; redaction (packet M1-2). Record schemas (M1-4). The tolerant JSON reader for transcripts (M1-3): `canonical` is not a general JSON parser and must not become one. Kani harnesses.
