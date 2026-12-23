# M1-7-session-tree: session trees as values (validity, what a reader uses, merge under a ledger, the commit bytes)

Milestone: M1    Agent: implementer    Depends on: M1-6-ledger (accepted)

## Goal

After this packet `core` can take the entries of a session tree and say whether it is valid, which of its snapshots a reader may use given a ledger, what tree to write after merging two copies, and the exact bytes of the commit that holds it. With M1-6 this completes the data contracts: everything stored or exchanged has one pure implementation checked against reference vectors.

## Requirements

- REQ-STORE-002: a shared session is one ref whose content the ledger describes.
- REQ-CAPTURE-005 (content part): two captures of one session made apart are both kept; a replaced snapshot never comes back.
- REQ-PRIV-002 (content part): purged and scrubbed content is never used or written again.
- REQ-LEDGER-003 (content part): a transcript has the size and hash its manifest states, and a manifest the hash that names it.
- REQ-NFR-008: a tree from a remote is untrusted.

Check each ID against `docs/spec/PRODUCT.md` before you name it in a test; if one does not say what this packet uses it for, name the right one in your report.

## Design

Read FORMATS §4 and §3.3 (they are the specification), ARCHITECTURE §4.4 and §5.5 step 7. Build on `register_core::{ids, record, ledger}`; reuse `ledger::{Leaf, Content, MODE_FILE}`.

One module, `crates/core/src/session_tree.rs`, declared in `lib.rs`. Names are fixed; what is not listed is yours.

```rust
pub struct SessionTree { /* session: SessionKey, snapshots sorted by ID: manifest and the transcript's size and SHA-256 */ }
pub struct SessionTreeError { pub path: String, pub problem: SessionTreeProblem }
pub enum SessionTreeProblem { NoFormat, BadFormat, Newer, Mode, Shape, TooLarge, Manifest(RecordError), NotItsId, OtherSession, NoManifest, NoTranscript, Size, Hash, Repeated }

impl SessionTree {
    pub fn read<'a>(session: &SessionKey, leaves: impl IntoIterator<Item = Leaf<'a>>) -> Result<SessionTree, SessionTreeError>
    pub fn session(&self) -> &SessionKey
    /// The snapshot IDs in the tree, sorted.
    pub fn snapshots(&self) -> Vec<&SnapshotId>
    pub fn manifest(&self, snapshot: &SnapshotId) -> Option<&Manifest>
    /// What a reader does with each snapshot of the tree, given the ledger.
    pub fn judge(&self, ledger: &Ledger) -> Judged
    /// The snapshots to hold after merging two copies of the session under the ledger: `(snapshot, from_theirs)`,
    /// sorted by ID; `from_theirs` is false when `self` has the snapshot. Empty means the ref is deleted.
    pub fn merge(&self, theirs: &SessionTree, ledger: &Ledger) -> Vec<(SnapshotId, bool)>
    /// The bytes of the commit for this tree (FORMATS §4, "The commit"), given the object ID Git gave the tree. `None` for an empty tree or an ID that is not a commit-style ID.
    pub fn commit(&self, tree_id: &str) -> Option<Vec<u8>>
}
pub struct Judged { pub used: Vec<SnapshotId>, pub mismatched: Vec<SnapshotId>, pub ignored: Vec<SnapshotId> }   // each sorted
```

Rules that are fixed:

- A transcript can be 32 MiB, so this module never needs its bytes: the host passes `Content::Measured` (size and SHA-256, which it computes while streaming) and builds the merged tree from the blobs Git already has. `read` accepts `Content::Bytes` for a transcript as well and then measures it itself (tests do this). `format` and manifests must be `Bytes`; a manifest larger than `limits::MAX_CANONICAL_BYTES`, or `Measured`, is `TooLarge`.
- `read` refuses the whole tree at the first problem in path order. Per leaf: mode (`Mode`); the path is `format` or what `names::parse_session_path` accepts (`Shape`); for a manifest: `Manifest::parse` (`Manifest`), its snapshot ID equals the directory (`NotItsId`), its session is `session` (`OtherSession`). After all leaves: each snapshot has both files (`NoManifest`, `NoTranscript`, reported at the path that is missing), and the transcript's size (`Size`) and hash (`Hash`) are the manifest's. `format` must be exactly `names::SESSION_FORMAT`. **Newer formats** (FORMATS §4): a `format` file that is `gitregister-session <n>\n` with `n` a number `[1-9][0-9]*` larger than 1, and a manifest that `Manifest::parse` refuses with `RecordError::NewerVersion`, are both the problem `Newer`, which the caller treats differently from every other one (it leaves the ref alone). `Newer` is reported in preference to any other problem of the tree: check the whole tree for it before you report something else, so a tree that a newer client wrote is never called corrupt because of a part this version cannot judge.
- `judge`: a snapshot is **used** when it is current by the ledger (`ledger.session(..)`) and the ledger has the entry that equals `manifest.entry()` byte for byte; **mismatched** when it is current and the ledger has no such entry (only false ones); **ignored** otherwise (replaced, scrubbed, purged session, or no entry at all).
- `merge` keeps exactly the snapshots that `judge` calls used on either side. It is the same for both orders of the arguments apart from the `from_theirs` flags.
- `commit` writes exactly: `tree <id>\n`, `author gitregister <gitregister@localhost> <ended> +0000\n`, `committer` the same, an empty line, `session <session id>\n`, where `<ended>` is the largest `ended` of the manifests in the tree. No other header.

## Vectors

`docs/spec/vectors/trees.json`, sections `session_trees`, `invalid_session_trees`, `session_merges`, `session_commits` (read `session_note`). An entry has `path`, `text` and sometimes `mode`, as in the ledger sections; `ledger` is a ledger tree for `Ledger::read`. In `session_merges`, `result` is the tree to write (compare its snapshot directories with the IDs `merge` returns), or `null` when `merge` returns nothing.

If code and vector disagree, decide from FORMATS which is wrong; if it is the vector, stop on that point and report it.

## Files

May create or change: `crates/core/src/session_tree.rs`, `crates/core/src/lib.rs` (the module line only), `crates/core/tests/session_tree*.rs`, `crates/core/tests/support/**`, `crates/core/tests/prop/**`.
Must not change: the kernel, other modules of `core` (say so under "Needs a decision" if one lacks something), the vectors, anything outside `crates/core`.

## Acceptance

1. Every case of `session_trees`: `read` accepts and `judge` equals `expect`.
2. Every case of `invalid_session_trees`: `read` refuses; a test names the expected problem for each case by its `name`.
3. Every case of `session_merges`, in both argument orders: the kept snapshot IDs are those of `result`, and each `from_theirs` flag is true exactly when `ours` lacks the snapshot.
4. Every case of `session_commits`: `commit(tree)` equals `commit` byte for byte. The tree IDs in the vectors are the real Git IDs of the entries; this packet only passes them through (an end-to-end test checks later that Git computes the same).
5a. Newer formats: a tree with `format` = `gitregister-session 2\n`, and a tree with one manifest of version 2 beside a valid snapshot, give `Newer`; so does a tree that has a version 2 manifest and, earlier in path order, another problem. `gitregister-session 02\n`, `gitregister-session 1 \n` and `gitregister-ledger 2\n` are `BadFormat`. Build these in the test (there are no vectors for them: a version 2 manifest has no defined content beyond `t` and `v`).
5. One test reads a tree whose transcripts are given as `Content::Measured` and gets the same `SessionTree` as with `Bytes`; one shows that a wrong measured size and a wrong measured hash are refused.
6. Property tests (seeded, 10,000 cases): for random sessions with random replacement chains, tombstones and subsets of content on two sides, (a) merging gives the same snapshot set in both orders, `merge(a, a)` keeps exactly what `judge` calls used in `a` (not all of `a`: a replaced snapshot is dropped), and merging a tree that holds only used snapshots with itself keeps all of it; (b) every kept snapshot is current by the ledger; (c) merging three copies in any order and grouping keeps the same set; (d) after adding any record to the ledger, the kept set never gains a snapshot that the earlier ledger did not call current, unless the record is that snapshot's entry.
7. `scripts/gate fast` prints `RESULT: PASS`; mutation testing of the new file leaves no surviving mutant, or each survivor is listed with the reason it is equivalent.

## Revision 2 (after the first report)

The six questions of the report are decided. Five are about `sync` and are now in FORMATS §3.0, §3.3 and §4 and in ARCHITECTURE §5.5 step 7; they change nothing in this module, which is accepted as reported.

1. A session with a record of unknown format among its entries or tombstones is not published and its ref on a remote is not touched (FORMATS §3.0). The ledger query that `sync` needs for this comes with the sync packet.
2. A readable purge Tombstone deletes the ref whole, whoever wrote it, also when the tree is of a newer format (FORMATS §4).
3. A snapshot in a remote's tree with no entry at all sends `sync` back to step 1 (ARCHITECTURE §5.5).
4. A snapshot with conflicting entries is kept by `merge`, as the vector says, and not sent to a remote that lacks it (FORMATS §3.3).
5. `merge` with a tree of another session ignores that tree. Confirmed. The host never has such a pair: both trees come from refs of one session.
6. An invalid tree on a remote is replaced by a writer that has a tree to write, and otherwise left and reported (FORMATS §4).

REQ-NFR-007 belongs to this packet's list for the newer formats, as the report says.

## Out of scope

Reading Git or computing Git object IDs. Fetching, pushing, compare-and-swap. Capture (which snapshot to create, `replaces`). Reading or rendering transcripts.
