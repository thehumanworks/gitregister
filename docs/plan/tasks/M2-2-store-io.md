# M2-2-store-io: reading the store as values, and writing a plan to it

Milestone: M2    Agent: implementer    Depends on: M2-1-host (accepted), M1 (ledger, session tree)

## Goal

After this packet a command can ask the store for the ledger (all of it, or the part that concerns some commits and sessions) and for a session's tree, get them as the values of M1 after every check an untrusted object needs, and hand back a plan (records to add, session trees to write or delete) that is written so that a crash at any point loses nothing and repeats nothing. This is the only code that reads and writes register objects; every command of M2 and M3 goes through it.

## Requirements

- REQ-STORE-002 (the refs and trees of ARCHITECTURE §4.2 to §4.4), REQ-STORE-006 (a record at the path of its hash).
- REQ-STORE-007: crash-safe and safe under concurrency; no lost and no duplicated record.
- REQ-LEDGER-001: the ledger only grows.
- REQ-REDACT-001: transcript bytes reach a Git object only as `&Redacted`.
- REQ-NFR-008: object types, modes, paths, sizes and counts are checked before use.
- REQ-NFR-005 (measured here, not asserted): one commit's links are read, and a link is recorded, without reading the whole ledger.

Read: ARCHITECTURE §4.2 to §4.4, §5.1 (the three write steps), §7.1, §7.2; FORMATS §3 (the commit of a ledger is new there), §4; DECISIONS D14, D22, D26, D27; the report of M2-1 (`docs/plan/reports/M2-1-host.md`) for the trait and the test helpers.

## Design

### Core: the plan (pure)

A new module `core::plan`. A `StorePlan` is a value that says what to write:

- the ledger commit that the plan was computed from (or none: no ledger yet), the records to add to it (`Record` values; their paths and bytes follow from them), and the word for the commit message (FORMATS §3, "The commit");
- for a merge, the second parent and the ledger whose records are added;
- for each session ref to change: the commit it was computed from (or none), and either "delete" or the snapshots to hold. A snapshot's transcript is either new content, taken as `&Redacted` (the only way new transcript bytes can enter a plan), or the object ID of a blob that the store already has (a snapshot kept from the tree that was read: its bytes are not read again and not written again).

and a function that turns a plan into the bytes of one `git fast-import` stream, which is pure and tested byte for byte:

- blobs inline with `data <count>`, never with a delimiter (content cannot end the stream early);
- the ledger commit `from` its parent with one `M 100644 inline <path>` for each new record, so that an unchanged ledger of any size is not read or rewritten, and nothing is ever deleted or modified at a path that exists (REQ-LEDGER-001: the function has no way to express a deletion in a ledger);
- each session commit with the exact bytes of FORMATS §4 (`SessionTree::commit` gives them; `fast-import` must produce the same commit ID as `git hash-object -t commit` on those bytes: a test compares them with the `session_commits` vectors of `trees.json`);
- every commit goes to a ref under `refs/register/tmp/<a name unique to this run>/`, and the stream ends with `done`.

The plan also yields the ref transaction: for each ref the new value and the expected old value, and the deletion of the temporary refs. An empty plan (nothing to add, no ref to change) writes nothing: no commit, no process.

Paths, ref names and IDs in a stream come from the kernel's `names` builders and validated ID types only. Nothing that came from a file or a remote is formatted into a command line of the stream as text.

### Host: reading

A `Store` over `&mut impl Host` (so the tests of later packets can use the fake where no Git is needed, and real Git here):

- `ledger_head()`: the commit of `refs/register/ledger`, or none.
- `read_ledger(at)`: every entry of the tree, as a `Ledger`.
- `read_ledger_part(at, commits, sessions)`: the `format` file and only the directories of those keys (`links/<cc>/<commit>/`, `voids/…`, `sessions/<ss>/<session id>/`, `tombstones/…`), as a `Ledger` that answers `pair`, `pairs_of_commit` and `session` for those keys exactly as the whole ledger would. Also says whether the tree has a class directory that this version does not know (a result may then be incomplete, FORMATS §3.0). A test shows the equality with the whole ledger on generated ledgers, and that the number of objects read does not grow with the size of the rest of the ledger.
- `read_session(session)`: the session ref's tree as a `SessionTree`, in two strengths: manifests only (transcripts as `Content::Measured` is not possible without reading them, so this form checks structure, modes and manifest validity and leaves size and hash unchecked, and its type says so), and full (sizes and SHA-256 checked, the transcript bytes of one chosen snapshot returned on request).

Untrusted objects (ARCHITECTURE §7.2), each rule with a test that plants the bad object with plain Git commands in the test:

| Planted | Result |
|---|---|
| a tree entry with mode 100755, 120000 (symbolic link), 160000 (submodule) | refused with the entry's path; a symbolic link's target is never read |
| a blob larger than the limit for its kind (record 65,536 bytes; transcript `register.maxTranscriptBytes`) | refused before its content is read (the size comes from Git first) |
| more entries than the ceiling for one read (say which; the limits of ARCHITECTURE §7.2 are "bounded per fetch") | refused |
| a ref that points at a tag, a blob or a tree; a commit with a tree that is missing | refused, as a corrupt store, with what `repair` would need |
| a path with a newline, a quote or bytes that are not UTF-8 | refused by the path check; read entries with `-z` so that no quoting is involved |
| a session commit with a parent, or other bytes than FORMATS §4 gives | say which of these the reader refuses and why; §4 fixes the bytes for writers |

Reading never changes the store, takes no lock, and gives a consistent view: everything is read from the one commit ID that was resolved first, not from the ref again.

### Host: writing (`apply`)

The three steps of ARCHITECTURE §5.1, while holding the lock of M2-1 (or without it where the filesystem has none, DECISIONS D26):

1. `git fast-import` with the stream. It creates objects and temporary refs only.
2. One `git update-ref --stdin` transaction: every real ref to its new value with its expected old value (a ref that must not exist yet: created only if absent; a deletion: only if it still has the value read), and the temporary refs deleted. If any expected value does not match, nothing moves, the temporary refs are removed, and `apply` answers `Moved`: the caller reads again and plans again. It never retries by itself and never forces.
3. Return what moved. State files are the caller's (later packets), written after this.

Properties, each with a test against real Git:

- **Crash at every point.** Wrap the host so that the n-th call fails or the "process dies" (the wrapper stops forwarding) and run `apply` for every n; then run it again without the fault. After the second run the store holds exactly what an undisturbed run gives (same ledger tree, same session commits), no temporary ref, no `fast_import_crash_*` file, no loose temporary file. A crash file is removed without being read or logged.
- **Idempotent.** Applying a plan whose records the ledger already has (the caller planned from an older read, another process wrote the same records) adds no commit when nothing is new.
- **Two writers.** Two threads, each with its own host, plan from the same ledger and apply different records at once, many times: every record of both is in the final ledger, the history is a chain or has merges but never loses a commit, and `Ledger::extends` holds from each commit to its parents. Both orders of "which one gets `Moved`" occur in the run.
- **The ledger only grows.** For generated sequences of plans, each new ledger commit's tree `extends` its parent's. There is no call in the module that could remove or change a ledger path.
- **Session refs are replaced, not appended** (D14): the new commit has no parent, and after the transaction the old commit is unreachable from any ref.
- **The code repository is untouched** (the footprint helper of M2-1 around every test), and the object formats agree: all of the above also in a SHA-256 repository.
- **Code commands are a closed list** (ARCHITECTURE §7.1, new with the report of M2-1): `Repo::Code` accepts only the reading subcommands named there, as a constant in the host that a test lists; anything else is an error before Git starts. `config` only in its reading forms. The transport commands join the list in M4, not now. The fake applies the same list.
- **Nothing sensitive in errors.** An error or log entry from this module names the operation and a ref or path; it never holds bytes of a blob or Git's standard error.

Measure and report (REQ-NFR-005): with a generated ledger of 100,000 links in a packed store, the wall time of `read_ledger_part` for one commit and of applying one new link. The targets are 100 ms each for the whole command; say how far this layer is from them and what dominates.

## Files

May create or change: `crates/core/src/plan.rs` or `crates/core/src/plan/**`, `crates/core/src/lib.rs` (the module line), `crates/core/tests/plan*.rs`, `crates/host/src/**`, `crates/host/tests/**`.
Must not change: the kernel; the other modules of core (if `Ledger` or `SessionTree` lacks something you need, for example a way to build a `Ledger` from a part of a tree, say so under "Needs a decision" before working around it); the vectors; anything else.

## Acceptance

1. Every property and every row above has a test that fails when the rule is broken.
2. The stream writer is pure and in `core`; `scripts/qa/forbidden.sh` passes, in particular the rule that only `kernel::redact` builds a `Redacted`.
3. `scripts/gate fast` prints `RESULT: PASS`. Mutation testing of `core::plan` leaves no surviving mutant, or each is listed with the reason it is equivalent. The host tests of this packet take under 30 seconds.
4. The report lists every Git command the module runs with its arguments, and the two measurements.

## Out of scope

Deciding what to write (capture, link decisions: M2-4, M2-5, M3). State files and the `index/` cache (the packets that need them). Fetching, pushing and `refs/register/remotes/*` (M4). Signing ledger commits (M4). `verify` and `repair` (M2-6). Any command or output.
