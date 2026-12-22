# M1-4-records: identifiers and the record model

Milestone: M1    Agent: implementer    Depends on: M1-1-hash-codec, M1-2-names-union-replace, M1-3-json-reader

## Goal

After this packet `core` has typed, validated values for everything that is stored in a ledger or a session tree: identifiers, Link, Void, SessionEntry, Tombstone and the snapshot Manifest. A value of one of these types is valid by construction, encodes to exactly one byte string, and knows its ID and its path. Bytes from anywhere become one of these types only through `parse`, which rejects everything FORMATS §3 and §4 do not allow.

## Requirements

- REQ-STORE-006: canonical records at a path that ends in the SHA-256 of their bytes.
- REQ-LEDGER-001: the ledger holds links, voids, session entries and tombstones, and nothing else.
- REQ-LINK-001, REQ-LINK-002, REQ-LINK-004: a link names a commit and a session, has a kind, and states its evidence (the data model only; deciding links is M3).
- REQ-LINK-006: kinds `rewritten` and `derived` carry their origin.
- REQ-PRIV-005: no free text in ledger records.
- REQ-NFR-007: a record with a newer version is kept and reported, never dropped or interpreted.
- REQ-NFR-008: `parse` is total on any bytes.

## Design

Read FORMATS §2, §3 and §4 in full; they are the specification of this packet. Read the `verifiable-rust` skill. Build on `register_kernel::{canonical, names, sha256, limits}` and, in tests only, on `crate::json` to read the vector file.

Two modules in `crates/core/src`, declared in `lib.rs`: `pub mod ids; pub mod record;`. Type and function names below are fixed; private fields with accessors throughout; everything derives `Debug, Clone, PartialEq, Eq` (and `PartialOrd, Ord, Hash` for the ID types). What is not listed is yours.

**`ids`**: newtypes whose constructors validate with the kernel's validators.

```rust
pub struct CommitId(/* String */);      impl CommitId { pub fn new(text: &str) -> Option<Self>; pub fn as_str(&self) -> &str }
pub struct SessionKey(/* String */);    // also: provider(&self) -> &str, native(&self) -> &str, id(&self) -> SessionId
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

pub struct Link { /* commit, session, kind, evidence (sorted by tag, unique), origin, at */ }
impl Link {
    /// Sorts and de-duplicates `evidence`, then applies the rules of FORMATS §3.1.
    pub fn new(commit: CommitId, session: SessionKey, kind: LinkKind, evidence: Vec<Evidence>, origin: Option<CommitId>, at: Time) -> Result<Link, RecordError>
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
    pub fn encode(&self) -> Vec<u8>
    pub fn snapshot_id(&self) -> SnapshotId
    /// The ledger record that describes this snapshot.
    pub fn entry(&self) -> SessionEntry
}
pub struct SessionEntry { /* snapshot: SnapshotId, body: SessionBody */ }

pub enum Record { Link(Link), Void(Void), Session(SessionEntry), Tombstone(Tombstone) }
impl Record {
    pub fn encode(&self) -> Vec<u8>
    pub fn id(&self) -> RecordId
    /// The ledger tree path of FORMATS §3.
    pub fn path(&self) -> String
}
pub enum Parsed {
    Known(Record),
    /// A canonical object whose `v` is greater than 1. Kept as bytes by the caller.
    Newer { t: String, v: u64 },
}
/// The record that `bytes` holds.
pub fn parse(bytes: &[u8]) -> Result<Parsed, RecordError>
pub enum RecordError { /* your variants: NotCanonical(DecodeError), NotAnObject, MissingKey(&'static str), UnknownKey, WrongType(&'static str), BadValue(&'static str), UnknownType, BadVersion, Rule(&'static str) ... */ }
```

Decisions that are fixed:

- Constructors (`Link::new`, `Void::new`, `Tombstone::new`, `SessionBody::new`, `Provider::new`, ...) validate every rule of FORMATS; `parse` goes through the same checks, plus the checks that only apply to bytes (unknown keys, `evidence` and `replaces` already sorted and unique). So `parse(r.encode())` is `Known(r)` for every constructible record, and `encode` cannot fail: build the `canonical::Value` so that the kernel's limits are met by construction (the field limits of FORMATS keep every record far below 64 KiB), and if `canonical::encode` ever returned an error, return an empty vector and say in a comment why that is unreachable. Do not use `unwrap` or `expect`.
- Version handling in `parse`, in this order: not canonical → error; not an object → error; `t` missing or not a string, `v` missing or not an integer → error; `v == 0` → `BadVersion`; `v > 1` → `Parsed::Newer` whatever `t` is, with no further checks; `v == 1` and unknown `t` → `UnknownType`; otherwise the schema of that type, strictly.
- An `Env` evidence tag's provider must equal the session key's provider.
- Record errors never contain record content beyond a key name or a static rule name.
- `Record::path` uses `register_kernel::names::ledger_path`; do not format paths here.
- Title rule (manifest only): 1 to 200 bytes, no character below U+0020 and no U+007F.

## Files

May create or change: `crates/core/src/lib.rs` (module lines and the crate doc comment only), `crates/core/src/{ids,record}.rs` or directories of those names, `crates/core/tests/**` (new files).
Must not change: `crates/core/src/json*`, `crates/kernel/**`, other crates, `docs/spec/vectors/**`, `Cargo.toml` files.

## Acceptance

1. `scripts/gate fast` prints `RESULT: PASS`.
2. Vectors (`docs/spec/vectors/records.json`, read with `crate::json` in an integration test): every `valid` entry parses from `canonical_text` to `Known`, re-encodes to the same bytes, and has the stated `record_id` and `path`; every `snapshots` entry parses as a manifest with the stated `snapshot_id`, and `entry()` of the first two equals the two `session` records under `valid`; every `invalid` entry is refused by `parse` (the test prints the entry's `name` on failure); every `newer` entry gives `Parsed::Newer`. Tests named for REQ-STORE-006, REQ-LEDGER-001, REQ-NFR-007.
3. A test for each rule row of FORMATS §3.1 ("Rules per kind") through `Link::new`, accepted and refused cases, named for REQ-LINK-004 and REQ-LINK-006.
4. `Link::new` given evidence in any order and with repeats produces the same record ID as the sorted unique list.
5. REQ-PRIV-005: a test walks every `valid` vector and asserts that each string value in a ledger record is a commit ID, a session key, a hash, a kind, an evidence tag, a scope, a format name, or a provider field within its character set; and `parse` refuses a session record with `title`.
6. Property tests (seeded generator, at least 3,000 cases, seed printed): random constructible records round-trip through `encode` and `parse`; `id` equals `sha256::hex_digest(encode)`; `parse` on random bytes and on one-byte mutations of valid records never panics, and whenever it returns `Known(r)`, `r.encode()` equals the input (REQ-NFR-008).
7. Vectors that look wrong are reported, not changed.

## Out of scope

Grouping records into logical links, current snapshots, ledger and session trees, merge, the append-only check (M1-6). Deciding links (M3). Detectors (M1-5). Reading or writing Git objects.
