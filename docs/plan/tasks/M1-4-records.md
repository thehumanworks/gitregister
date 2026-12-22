# M1-4-records: identifiers and the record model

Milestone: M1    Agent: implementer    Depends on: M1-1-hash-codec, M1-2-names-union-replace, M1-3-json-reader

## Goal

After this packet `core` has typed, validated values for everything that is stored in a ledger or a session tree: identifiers, Link, Void, SessionEntry, Tombstone and the snapshot Manifest. A value of one of these types is valid by construction, encodes to exactly one byte string, and knows its ID and its path. Bytes from anywhere become one of these types only through `parse`, which rejects everything FORMATS §3 and §4 do not allow.

## Requirements

- REQ-STORE-006: canonical records at a path that ends in the SHA-256 of their bytes.
- REQ-LEDGER-001: the ledger holds links, voids, session entries and tombstones, and nothing else.
- REQ-LINK-001, REQ-LINK-002, REQ-LINK-004: a link names a commit and a session, has a kind, and states its evidence (the data model only; deciding links is M3).
- REQ-LINK-006: kinds `rewritten` and `derived` carry their origin (a `derived` link from a trailer has none); every kind has a closed set of allowed evidence.
- REQ-LINK-009: a `manual` link can name the voids it comes after.
- REQ-PRIV-005: no free text in ledger records.
- REQ-NFR-007: a record with a newer version, or of an unknown type, is kept and reported, never dropped or interpreted.
- REQ-NFR-008: `parse` is total on any bytes.

## Design

Read FORMATS §2, §3 and §4 in full; they are the specification of this packet. Read the `verifiable-rust` skill. Build on `register_kernel::{canonical, names, sha256, limits}` and, in tests only, on `register_core::json` to read the vector file (integration tests see the crate from outside).

Two modules in `crates/core/src`, declared in `lib.rs`: `pub mod ids; pub mod record;`. Type and function names below are fixed; private fields with accessors throughout; everything derives `Debug, Clone, PartialEq, Eq` (and `PartialOrd, Ord, Hash` for the ID types). What is not listed is yours.

**`ids`**: newtypes whose constructors validate with the kernel's validators.

```rust
pub struct CommitId(/* String */);      impl CommitId { pub fn new(text: &str) -> Option<Self>; pub fn as_str(&self) -> &str }
pub struct SessionKey(/* key and its session ID, computed in `new` */);    // also: provider(&self) -> &str, native(&self) -> &str, id(&self) -> &SessionId
pub struct SessionId(/* String */);     // 64 hex
pub struct RecordId(/* String */);      // 64 hex
pub struct SnapshotId(/* String */);    // 64 hex
pub struct Time(/* u64 */);             impl Time { pub fn new(seconds: u64) -> Option<Self>; pub fn seconds(self) -> u64 }   // Copy
```

**`record`**

```rust
pub enum LinkKind { Agent, Assisted, Rewritten, Derived, Manual }
pub enum Rewrite { Amend, Rebase }
pub enum Forge { GitHub, GitLab }
pub enum Evidence { Env(String), ToolCommit, Files(u32), Scan, Trailer, Rewrite(Rewrite), Forge(Forge, u64), PatchId, Range }
impl Evidence { pub fn tag(&self) -> String; pub fn parse(tag: &str) -> Option<Evidence> }

pub struct Link { /* commit, session, kind, evidence (sorted by tag, unique), origin, after (sorted, unique), at */ }
impl Link {
    /// Sorts and de-duplicates `evidence` and `after`, then applies the rules of FORMATS §3.1. `after` is empty except on a manual link.
    pub fn new(commit: CommitId, session: SessionKey, kind: LinkKind, evidence: Vec<Evidence>, origin: Option<CommitId>, after: Vec<RecordId>, at: Time) -> Result<Link, RecordError>
}
pub struct Void { /* commit, session, at */ }
pub struct Tombstone { /* session, snapshot: Option<SnapshotId>, at */ }

pub struct Provider { /* kind, agent, client, model, version: Option<String> */ }
pub struct Stats { /* prompts, responses, tools, redactions: u64, tokens: Option<u64> */ }
pub struct TranscriptInfo { /* bytes: u64, format: String, sha256: String */ }
pub enum Scope { Repo, Mixed }
/// What a manifest and its session entry have in common.
pub struct SessionBody { /* session, provider, started: Option<Time>, ended, stats, transcript, replaces: Vec<SnapshotId>, scope */ }
pub struct Manifest { /* body: SessionBody, title: Option<String> */ }
impl Manifest {
    pub fn new(body: SessionBody, title: Option<String>) -> Result<Manifest, RecordError>
    pub fn parse(bytes: &[u8]) -> Result<Manifest, RecordError>
    pub fn encode(&self) -> &[u8]
    pub fn snapshot_id(&self) -> &SnapshotId
    /// The ledger record that describes this snapshot.
    pub fn entry(&self) -> &SessionEntry
}
/// The title of FORMATS §4 for the redacted text of a first prompt, or `None` when nothing is left.
pub fn derive_title(redacted_prompt: &str) -> Option<String>
pub struct SessionEntry { /* snapshot: SnapshotId, body: SessionBody */ }

pub enum Body { Link(Link), Void(Void), Session(SessionEntry), Tombstone(Tombstone) }
/// A valid record with its canonical bytes, its ID and its ledger path, all computed once when it is built.
pub struct Record { /* body, bytes, id, path */ }
impl Record {
    pub fn new(body: Body) -> Result<Record, RecordError>
    pub fn body(&self) -> &Body
    pub fn encode(&self) -> &[u8]
    pub fn id(&self) -> &RecordId
    /// The ledger tree path of FORMATS §3.
    pub fn path(&self) -> &str
}
/// The field that fixes where a record of a known type lives, whatever its version.
pub enum EnvelopeKey { Commit(CommitId), Session(SessionKey) }
pub enum Parsed {
    Known(Record),
    /// Unknown format (FORMATS §3.0): a newer version of a known type (then `key` is its key field), or a type this version does not know (then `key` is `None`). Kept as bytes by the caller.
    Unknown { t: String, v: u64, key: Option<EnvelopeKey> },
}
/// The record that `bytes` holds.
pub fn parse(bytes: &[u8]) -> Result<Parsed, RecordError>
pub enum RecordError { /* your variants: NotCanonical(DecodeError), NotAnObject, MissingKey(&'static str), UnknownKey, WrongType(&'static str), BadValue(&'static str), UnknownType, BadVersion, Rule(&'static str) ... */ }
```

Decisions that are fixed:

- Constructors (`Link::new`, `Void::new`, `Tombstone::new`, `SessionBody::new`, `Provider::new`, ...) validate every rule of FORMATS; `parse` goes through the same checks, plus the checks that only apply to bytes (unknown keys, `evidence` and `replaces` already sorted and unique). So `parse(r.encode())` is `Known(r)` for every constructible record. Nothing is ever hashed or stored that did not come out of `canonical::encode`: `Record::new` and `Manifest::new` encode once, compute the ID and the path (`names::ledger_path`), and keep all three; an error from the encoder or a `None` from a path builder becomes `RecordError::Encoding` and no value is built. The field limits of FORMATS keep every record far below 64 KiB, so this error is not expected, but it is returned, never replaced by a default. `parse` goes through `Record::new`. Do not use `unwrap` or `expect`.
- Envelope and version handling in `parse` (FORMATS §3.0), in this order: not canonical → error; not an object → error; `t` missing, not a string or not `[a-z]{1,16}` → error; `v` missing or not an integer → error; `v == 0` → `BadVersion`; `t` not one of the four types → `Parsed::Unknown` with `key: None`, with no further checks; a known type with `v > 1` → its key field (`commit` for link and void, `session` for session and tombstone) must be present and valid, else error, then `Parsed::Unknown` with that key and no further checks; otherwise the schema of that type and version 1, strictly (unknown key, missing key, wrong type, every rule).
- An `Env` evidence tag's provider must equal the session key's provider.
- Evidence per kind is a closed set (FORMATS §3.1, "Rules per kind"): implement it as a match on the kind over the counts of each tag family, and refuse everything the table does not list. `origin`, when present, has the same length as `commit` and differs from it. `Files(n)` holds 1 to 99,999.
- Provider fields (`agent`, `client`, `model`, `version`): `[A-Za-z0-9][A-Za-z0-9._:@+-]{0,63}`. Add `Provider::clean(text: &str) -> Option<String>`, the adapter rule of FORMATS §3.3: characters outside the set become `-`; `None` when the result is empty, longer than 64 bytes, or does not start with a letter or digit.
- Record errors never contain record content beyond a key name or a static rule name.
- `Record::path` uses `register_kernel::names::ledger_path`; do not format paths here.
- Title rule (manifest only, FORMATS §4): 1 to 200 bytes, no character below U+0020, no U+007F, no space at either end. `derive_title` applies the derivation written there; its output always passes the rule.

## Files

May create or change: `crates/core/src/lib.rs` (module lines and the crate doc comment only), `crates/core/src/{ids,record}.rs` or directories of those names, `crates/core/tests/**` (new files).
Must not change: `crates/core/src/json*`, `crates/kernel/**`, other crates, `docs/spec/vectors/**`, `Cargo.toml` files.

## Acceptance

1. `scripts/gate fast` prints `RESULT: PASS`.
2. Vectors (`docs/spec/vectors/records.json`, read with `register_core::json` in an integration test): every `valid` entry parses from `canonical_text` to `Known`, re-encodes to the same bytes, and has the stated `record_id` and `path`; every `snapshots` entry parses as a manifest with the stated `snapshot_id`, and `entry()` of the first two equals the two `session` records under `valid`; every `invalid` entry is refused by `parse` and every `invalid_snapshots` entry by `Manifest::parse` (the test prints the entry's `name` on failure); every `newer` entry gives `Parsed::Unknown`, with a key exactly when its type is one of the four. Tests named for REQ-STORE-006, REQ-LEDGER-001, REQ-NFR-007.
3. A test for each rule row of FORMATS §3.1 ("Rules per kind") through `Link::new`, accepted and refused cases, named for REQ-LINK-004 and REQ-LINK-006. In addition, an exhaustive check: for every kind and every subset of a fixed list of eleven tags (`env:<the session's provider>`, `tool-commit`, `files:1`, `scan`, `trailer`, `rewrite:amend`, `forge:github:1`, `patch-id`, `range`, plus a second `files` tag and `rewrite:rebase`: 2,048 subsets), with and without an origin, `Link::new` accepts exactly the combinations that a second, independently written predicate in the test accepts. `after`: accepted on manual, refused elsewhere, refused with 17 IDs; an ID that names no record is accepted (whether a Void is answered is decided over a ledger, packet M1-6) (REQ-LINK-009). Numbers in tags: only `[1-9][0-9]*` within the range of the tag.
4. `Link::new` given evidence in any order and with repeats produces the same record ID as the sorted unique list.
5. REQ-PRIV-005: a test walks every `valid` vector and asserts that each string value in a ledger record is a commit ID, a session key, a hash, a kind, an evidence tag, a scope, a format name, or a provider field within its character set; and `parse` refuses a session record with `title`.
6. Property tests (seeded generator, at least 3,000 cases, seed printed): random constructible records round-trip through `encode` and `parse`; `id` equals `sha256::hex_digest(encode)`; `parse` on random bytes and on one-byte mutations of valid records never panics, and whenever it returns `Known(r)`, `r.encode()` equals the input (REQ-NFR-008).
7. `derive_title`: a table (plain text; tabs and line breaks become one space; runs of spaces; only whitespace gives `None`; 200 bytes kept; 201 bytes cut; a cut that would split a multi-byte character moves back to the boundary; a cut that leaves a trailing space is trimmed), and a property: for random text the result is `None` or passes the title rule. `Provider::clean`: a table including `Claude Code` → `Claude-Code`, a path with slashes, an empty string, 65 characters, a leading dot.
8. No function returns a default in place of an error: `Record::new` on a body that cannot be encoded returns `Encoding` (show it with a test if you can construct one through the public API; if the types make it impossible, say so in the report).
9. Vectors that look wrong are reported, not changed.

## Out of scope

Grouping records into logical links, applying voids, current snapshots, the one-entry-per-snapshot rule, checking a record against the path it was found at, ledger and session trees, merge, the append-only check (M1-6). Deciding links (M3). Detectors (M1-5). Reading or writing Git objects.
