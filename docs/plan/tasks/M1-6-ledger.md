# M1-6-ledger: the ledger as a value (reading a tree, which links count, current snapshots, merge, what a command writes)

Milestone: M1    Agent: implementer    Depends on: M1-2, M1-4 (accepted)

## Goal

After this packet `core` can take the entries of a ledger tree and say everything the product ever asks of a ledger, with no I/O: whether the tree is valid, which links count for a commit and a session, which snapshots of a session are current, what the union of two ledgers is, whether one ledger only adds to another, and which records `link`, `unlink` and an observation would write. Every later feature (queries, capture, sync, verify) is a thin layer over these answers, so they must agree with the reference vectors exactly.

## Requirements

- REQ-LEDGER-001: the ledger only grows. Here: the append-only check, and corrections as new records.
- REQ-LEDGER-002: two ledgers always merge, in any order and grouping. Here: `merge`.
- REQ-LEDGER-003 (structure part): every record canonical, valid and at the path of its hash. Here: `read`.
- REQ-LINK-004: a repeat of a recorded link is a no-op; the same link with other evidence is kept and grouped. Here: logical links and `plan_observation`.
- REQ-LINK-009: a mistaken link is withdrawn with a void, and a person can correct that again. Here: pair state, `plan_link`, `plan_unlink`.
- REQ-CAPTURE-005 (ledger part): replacement, divergence and which snapshot is shown.
- REQ-NFR-007: records of unknown format are kept, counted and never judged by today's schema.
- REQ-NFR-008: a tree from a remote is untrusted; reading is total and refuses anything outside the format.

Check each ID against `docs/spec/PRODUCT.md` before you name it in a test; if one does not say what this packet uses it for, name the right one in your report.

## Design

Read FORMATS §3 in full (it is the specification of this packet), ARCHITECTURE §4.3, §5.7 and §5.8, and the `verifiable-rust` skill. Build on `register_core::{ids, record}` (packet M1-4) and `register_kernel::{names, union, sha256}`.

One module, `crates/core/src/ledger.rs` (split into `ledger/*.rs` as you see fit), declared in `lib.rs`. Names below are fixed; private fields with accessors; what is not listed is yours.

```rust
/// One file of a Git tree, as the host lists it (recursively: directories are implied by the paths).
pub struct Leaf<'a> { pub path: &'a str, pub mode: u32, pub content: Content<'a> }
pub enum Content<'a> {
    Bytes(&'a [u8]),
    /// A blob the host did not load, with its size and the SHA-256 of its bytes (lowercase hex).
    Measured { bytes: u64, sha256: &'a str },
}
pub const MODE_FILE: u32 = 0o100644;

/// Why a tree is not a ledger. `path` is the first offending path in path order.
pub struct TreeError { pub path: String, pub problem: TreeProblem }
pub enum TreeProblem { NoFormat, BadFormat, Mode, Shape, TooLarge, Record(RecordError), NotAtItsPath, Repeated }

/// A record as the ledger holds it.
pub enum Stored {
    Known(Record),
    /// Unknown format (FORMATS §3.0): kept byte for byte.
    Unknown { t: String, v: u64, key: Option<EnvelopeKey>, bytes: Vec<u8> },
}

pub struct Ledger { /* a map from path to Stored, sorted by path, plus whatever indexes you need */ }
impl Ledger {
    pub fn new() -> Ledger                                   // no records
    pub fn read<'a>(leaves: impl IntoIterator<Item = Leaf<'a>>) -> Result<Ledger, TreeError>
    /// The files of the tree to write, sorted by path, `format` first where it sorts.
    pub fn files(&self) -> impl Iterator<Item = (&str, &[u8])>
    pub fn len(&self) -> usize                               // records, not counting `format`
    pub fn is_empty(&self) -> bool
    pub fn get(&self, path: &str) -> Option<&Stored>
    /// Adds a record. False when the ledger has it already.
    pub fn insert(&mut self, record: Record) -> bool
    /// The union of the two ledgers.
    pub fn merge(&self, other: &Ledger) -> Result<Ledger, MergeError>
    /// Ok when every record of `parent` is in `self` with the same bytes (the append-only rule); else the first path that is missing or differs.
    pub fn extends(&self, parent: &Ledger) -> Result<(), String>
    /// How many records are of unknown format.
    pub fn unknown_format(&self) -> usize

    pub fn pair(&self, commit: &CommitId, session: &SessionKey) -> Pair
    /// The pairs of a commit that have any record, by session key.
    pub fn pairs_of_commit(&self, commit: &CommitId) -> Vec<Pair>
    /// Every pair that has any record, by commit then session key.
    pub fn pairs(&self) -> Vec<Pair>
    pub fn session(&self, session: &SessionKey) -> Option<SessionState>     // None: no entry and no tombstone
    /// Every session that has an entry or a tombstone, by session ID.
    pub fn sessions(&self) -> Vec<SessionState>

    /// A hook's or a scan's observation: the record to write, or `None` when it adds nothing.
    pub fn plan_observation(&self, link: Link) -> Result<Option<Record>, RecordError>
    /// A person's `link` at `now`: the records to write, in order; empty when a manual link already counts.
    pub fn plan_link(&self, commit: &CommitId, session: &SessionKey, now: Time) -> Result<Vec<Record>, RecordError>
    /// A person's `unlink` at `now`: the Void to write, or `None` when the pair is withdrawn already.
    pub fn plan_unlink(&self, commit: &CommitId, session: &SessionKey, now: Time) -> Result<Option<Record>, RecordError>
}
pub enum MergeError { /* the kernel's conflict: the path that has different bytes on the two sides */ Conflict(String) }

pub struct Pair { /* commit, session, withdrawn: bool, links: Vec<LogicalLink>, open_voids: Vec<RecordId> (sorted), voids: usize */ }
/// The observations of one `(commit, session, kind, origin)` shown as one link.
pub struct LogicalLink { /* kind, origin: Option<CommitId>, evidence: Vec<Evidence> (union, sorted by tag), at: Time (earliest), records: usize */ }

pub struct SessionState { /* session: SessionKey, purged: bool, scrubbed: Vec<SnapshotId>, current: Vec<SnapshotId>, conflicts: Vec<SnapshotId>, all sorted */ }
impl SessionState {
    /// The current snapshot a reader shows (FORMATS §3.3), or `None` when none is current.
    pub fn shown(&self) -> Option<&SnapshotId>
    pub fn diverged(&self) -> bool                           // more than one current snapshot
    /// The entries of a snapshot: one normally, more when it is in conflict.
    pub fn entries(&self, snapshot: &SnapshotId) -> &[SessionEntry]
}
```

Rules that are fixed:

- **`read`** refuses the whole tree at the first problem in path order, and checks in this order for each leaf: mode is `MODE_FILE` (`Mode`); the path is `format` or has the shape `names::parse_record_path` accepts (`Shape`); content is `Bytes` and at most `limits::MAX_CANONICAL_BYTES` (`TooLarge`; a `Measured` leaf is `TooLarge` too, because the host measures only what it will not load); `record::parse` accepts it (`Record`); the path is the record's own (`NotAtItsPath`): for a known record `Record::path`, for one of unknown format the envelope rules of FORMATS §3.0 (the last component is the SHA-256 of the bytes; for a newer version of a known type the class is the type's own and `<key>` is the commit ID or the session ID of its key field; for an unknown type the class is none of the four). The file `format` must be there with exactly `names::LEDGER_FORMAT` (`NoFormat`, `BadFormat`). A path given twice is `Repeated`. An empty iterator is `NoFormat`: a ledger that does not exist is `Ledger::new()`, which the caller chooses, not `read`.
- **Pairs** (FORMATS §3.2): `withdrawn` when some Void of the pair is open. `links` holds the logical links that count: all when the pair has no Void, none when withdrawn, the `manual` ones when every Void is answered. They are sorted by kind in the order `agent, assisted, rewritten, derived, manual`, then by origin (none first). An `after` ID that is not a Void of the same pair has no effect. Records of unknown format never take part.
- **Sessions** (FORMATS §3.3, §3.4): as written there, from entries and tombstones alone. `replaces` of every entry counts, also of entries in conflict; an ID in `replaces` that is not a snapshot of that session has no effect. `conflicts` lists the snapshots with more than one entry. `shown`: among the current snapshots, most transcript bytes, then smallest ID; a snapshot in conflict comes after all others, by ID alone.
- **`merge`** goes through `register_kernel::union::union` over the two sorted maps of (path, bytes); do not write a second merge. For two ledgers that `read` accepted a conflict cannot happen (a path fixes its bytes), but the function reports it rather than assuming it. The result is built from the union without parsing the records again where you can avoid it.
- **`plan_observation`**: `None` when the pair has any Void (answered or not), or when one record of the same logical link has all of the new link's evidence. Evidence that two records hold between them and neither alone is new.
- **`plan_link`**: on a withdrawn pair, `manual` links at `now` whose `after` lists are the open Void IDs in sorted order, 16 per record; otherwise nothing when the pair has a `manual` link, else one `manual` link at `now` without `after` (the key is omitted when there is nothing to list; an empty array is not valid).
- **`plan_unlink`**: `None` when withdrawn; otherwise a Void whose `at` is the first time from `now` on for which no `manual` link of the pair names the ID that the Void would have (FORMATS §3.2 as changed by DECISIONS D25), so the Void written is always new and open. A time that `Time::new` refuses is an error, not a panic or a clamp.
- Nothing here formats or splits a path by hand: `names` builds and parses them. Errors carry a path or a static name, never record content.
- Cost: `read` is one pass plus sorting; `pair`, `pairs_of_commit` and `session` must not scan the whole ledger (index by commit and by session when you build it). A ledger of 100,000 records must read in well under a second in a release build; measure once and put the number in your report.
- The host may load only part of a tree (the directories of the commits a query asks about). Nothing here may assume the ledger is complete: every answer is about the records given.

## Vectors

`docs/spec/vectors/trees.json` (new; read its `note`, `plans_note` fields first). Use the sections `ledgers`, `merges`, `invalid_trees` and `plans`; the session-tree sections belong to the next packet. Read the file in tests with `register_core::json`. An entry has `path`, `text` (the blob as UTF-8) and sometimes `mode` (octal digits as a string; absent means `100644`).

The vectors come from a second, independent statement of the rules (`scripts/dev/gen-vectors.py`). If your code and a vector disagree, find out which is wrong by reading FORMATS, and if you conclude the vector is wrong, stop on that point and say so under "Needs a decision": do not bend either side.

## Files

May create or change: `crates/core/src/ledger.rs`, `crates/core/src/ledger/**`, `crates/core/src/lib.rs` (the module line only), `crates/core/tests/ledger*.rs`, `crates/core/tests/support/**`, `crates/core/tests/prop/**` if you follow the kernel's layout.
Must not change: the kernel, `crates/core/src/{ids,record,json}*` (if you need something they lack, say so under "Needs a decision"), the vectors, anything outside `crates/core`.

## Acceptance

1. Every case of `ledgers`: `read` accepts the entries, and `pairs()`, `sessions()` and `unknown_format()` give exactly `expect` (compare every field the vector states, including order).
2. Every case of `invalid_trees`: `read` refuses, and a test names the expected `TreeProblem` for each case by its `name`.
3. Every case of `merges`: folding `merge` over `parts` in every order (all permutations) and in both groupings for three parts gives a ledger whose `files()` equal `union`, and its state equals `expect`. `merge(a, a)` equals `a`.
4. Every case of `plans`: the planned records' bytes equal `writes`, in order.
5. Property tests (seeded, 10,000 cases, the kernel's support code as a pattern): for random valid ledgers built from a small pool of commits, sessions and times, (a) `read(files())` gives an equal ledger; (b) merge is commutative, associative and idempotent, and `merged.extends(part)` holds for every part; (c) the pair and session state after a merge is the same for every split of the same record set into parts; (d) after applying `plan_link` the pair is not withdrawn and has a manual link that counts; after applying `plan_unlink` it is withdrawn; and a plan computed again after it was applied writes nothing. The generator must include manual links whose `after` names IDs of Voids that do not exist yet (the IDs a later `unlink` would produce), because that is the case where a naive `unlink` writes a Void that is answered already; (e) `plan_observation` twice writes nothing the second time; (f) adding any record never brings back a snapshot that was not current before, unless that record is the snapshot's own entry.
6. `extends` fails for a ledger with one record removed and names its path.
7. `scripts/gate fast` prints `RESULT: PASS`. Mutation testing of the new files (`scripts/qa/mutants.sh` as the earlier packets used it) leaves no surviving mutant, or each survivor is listed with the reason it is equivalent.

## Revision 2 (after the first report)

1. The hole you found is closed as you proposed: DECISIONS D25, FORMATS §3.2. `trees.json` is regenerated: the case "unlink: after an answered void, with a clock that is behind" has a new expected write, and "unlink: a void at the latest time there is, answered" is new. Implement the rule, and add a property test: for any valid ledger, pair and `now` for which the pair is not withdrawn, `plan_unlink` gives a Void, and the ledger with that Void has the pair withdrawn (so `unlink` cannot fail and cannot be a no-op), unless the search passes the latest time, which a test shows needs a manual link for every second up to it.
2. `MergeError::Unsorted` stays.
3. The three readings of `read` are confirmed.
4. A purged session keeps `scrubbed` and `conflicts`; only `current` and `shown` are empty. Confirmed; say so in the doc comment.

## Out of scope

Session trees and transcripts (packet M1-7). Reading Git, limits on the number of entries per fetch, signatures, history (`verify` walks commits in the host). Deciding which records a remote may receive (M4). Capture decisions (M2). Any command or output.
