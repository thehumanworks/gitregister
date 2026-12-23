# M2-2b-store-hardening: what the review of M2-2 found

Milestone: M2    Agent: implementer    Depends on: M2-2-store-io, M2-3-cli (both accepted; M2-3 added `Host::metadata`)

## Goal

The store's writer keeps its promises in the cases the second model found (`docs/plan/reviews/M2-2-store-io.md`, findings 1 to 8; read it first, it gives a failing sequence for each). After this packet, "I hold the lock" means that no earlier writer of any kind is alive, a plan's transaction names every ref the plan depends on, and a tree that the writer makes is one the reader takes.

## Requirements

- REQ-STORE-007: crash-safe and safe under concurrency, also when only the parent of a Git process is killed and on a file system without locks.
- REQ-CAPTURE-005 at the storage boundary: what is written can be read.
- REQ-LEDGER-001, REQ-NFR-008 stay as they are; no test of M2-2 is weakened.

Read: DECISIONS D26, D29, D30, D31 (new: this packet is D31); ARCHITECTURE §5.1 ("The lock covers Git", "Leftovers"); FORMATS §4 (the limit of 511 snapshots); the report and the review of M2-2.

## Work

### 1. Every ref a plan depends on is in the transaction (finding 1)

`Written::decide`: a session that is already at its planned commit gets a `verify <ref> <commit>` line (or `verify <ref>` with no ID for a deletion that is already done) whenever the transaction changes anything else. `Decision::Nothing` stays for the case where nothing at all is left to change.

Test, with real Git and no lock: writer A plans a ledger record and a session that is already in place; between A's reading of the refs and its transaction, writer B moves that session (use the host wrapper to run B at exactly that call). A must answer `Moved` and must not have moved the ledger. The vector-style tests of `core::plan` state the new lines.

### 2. Git writers hold the lock (finding 2)

In the real host: while this host holds a lock, every store command that writes is given a duplicate of the open lock file, so that the lock lasts until that Git has ended. With the standard library alone a child can be handed an open file only as a standard stream: use standard error (`Stdio::from` of `File::try_clone`), and open the lock file for reading only, so that nothing Git prints there lands in the file. `Output::stderr` is then empty for these commands. The lock is given up only by closing the file, never by an explicit unlock call: that call would release it for the child as well (the two share one open file). Test that too: `unlock` in the parent while the stand-in below still runs leaves the lock `Busy` for others. Which commands write is a closed list in the host beside `CODE_COMMANDS` (`fast-import`, `update-ref`, `gc`; reading commands keep their captured standard error, because `store_io::refs` looks at it). If you find another way that needs no `unsafe` and no dependency and keeps standard error, take it and say why.

Test, deterministic, with the real lock: a stand-in `git` on `PATH` that, for `fast-import` (and in a second case `update-ref`), creates the files the real one would have open and then waits for a signal file. Start a writer process (the test binary itself, as `killed.rs` does), wait until the stand-in is waiting, kill only the writer. A second host must then get `Busy` from `try_lock`, and after the stand-in is released and has ended, `Held`. The existing SIGKILL test (`killed.rs`) failed once under machine load with "killed too early or too late: [40, 0]": all 40 kills landed on the same side. Make its kills land where they are meant to without depending on how fast the machine is (the stand-in gives known points; the random-delay kills may stay beside them, but the assertion that both sides were seen must not rest on timing alone). Then that test takes the real lock itself instead of passing `Locked::Held` (the review's "weak evidence" note): every writer in `killed.rs`, `crash.rs` and `apply.rs` that claims `Held` holds it.

### 3. Leftovers do not depend on the next plan (findings 4 and 6)

Give the store a `tidy(lock)`. `apply` calls it first for every plan that is not empty (an empty plan still returns at once and touches nothing), and callers can call it alone: the drain will when it takes the lock (M3), `repair` will (M2-6). With the lock held it removes every `*.lock` below `refs/register/` (walk the directories; names that are not UTF-8 are left and counted), `packed-refs.lock`, temporary refs, `tmp_*` in `objects/pack` and `tmp_obj_*` in the object directories, crash reports, and those `.keep` files whose content is what `fast-import` writes (read at most 64 bytes; find the exact content in Git 2.34 and 2.56 and test with both spellings if they differ). A `.keep` file with any other content stays, and so does its pack. It returns what it removed as counts by kind, for the log and for `doctor`.

The "remove ref locks only after a failed transaction" path in `move_refs` goes away: with work 2 and this, a lock that is still there after `tidy` belongs to a live process, and the transaction's failure is reported.

Tests: a killed session update followed by a ledger-only write leaves no lock; an intentionally kept pack (`git index-pack --keep=reason`) is still kept after `apply`, and its objects are still readable.

### 4. Without locks, age decides (finding 3)

With `Locked::Unsupported`, `tidy` removes the same things only when `Host::metadata(path).modified` is more than one hour before `Host::now` (temporary refs by the time in their name, as today). `tidy` takes a second mode, "the person says nothing else is running", that removes them at any age: `repair` will use it (M2-6); nothing calls it yet outside tests. A write that fails because a Git lock is in the way reports `StoreError::LockedByGit { path }` (new; the message says that a crashed write left a lock, that it is removed automatically after an hour, and names `git register repair`).

Test: the review's sequence, with `Unsupported` all the way: stale locks, a failed write with the new error, the clock (fake time through the wrapper) moved on by an hour, a write that succeeds. No step switches to `Held`.

### 5. The writer makes no tree its reader refuses (finding 5)

`core::session_tree::MAX_SNAPSHOTS = 511`. `StorePlan::replace_session` refuses more (`PlanError::TooManySnapshots`), `SessionTree::read` refuses more, and the host's default `Limits::session_files` is derived from it (2 × 511 + 1). Tests at 511 and 512, for a new tree and for a tree that gains one. The merge rule of FORMATS §4 (keep the smallest IDs) belongs to `SessionTree`'s merge: implement and test it there if the merge of M1-7 can pass the limit today, else say that it cannot.

### 6. Small (finding 8, and from my reading)

- `measure.rs` asserts that every timed call returned the expected value.
- `code_commands::check` refuses `--textconv`, `--ext-diff` and `--filters` (they run programs that the repository's configuration names), with a test for each on every command that accepts it.
- `ensure_store` creates the store with the `files` ref format on every Git that knows `--ref-format` (2.45 and later; `Layout::git_version` says which), so that a Git whose default changes cannot give a store whose lock files are elsewhere. Test with the Git in the dev shell that `extensions.refStorage` is absent or `files`.
- `Host::remove_dir` (empty directories only), and `tidy` removes the empty `refs/register/tmp/<run>/` directories that a killed Git leaves.
- From M2-3: `status` lists the ledger's paths and asks for objects through `Host::git` from `crates/cli/src/status/recorded.rs`, because `Store` has no such reads. Give `Store` the two reads (`ledger_paths(&commit)`, under the ledger file ceiling, and the presence of a list of objects by name) and let `status` call them; `cli` then runs no Git command of its own for the store. `OLDEST_GIT` becomes public in host and `doctor` uses it instead of its own 2.34.
- Tests of host that rest on the speed of the machine. One run of `register-host --test host` failed in the Nix sandbox under a load of 60 and the log is lost. Suspects: `process.rs:141` ("it was waited for" within 250 ms: compare with what the script itself shows, not with a clock), the two kill loops in `tests/host/files.rs` and `tests/host/store.rs` (fixed delays; do their final assertions need kills on both sides?), and `support::collect`, which panics when a file vanishes while it reads. Find every assertion in `crates/host/tests` that a slow machine can fail, fix the test without weakening what it checks, and show 15 runs of both test programs under 40 busy loops.

### 7. Changed while running (2026-12-23)

From the agent's questions and from the second model's review of M2-3 (`docs/plan/reviews/M2-3-5a-cli-render.md`, findings 6, 7 and 11), which are about the reads and the classification this packet builds:

- `crates/cli/src/advice.rs`: one match arm for `StoreError::LockedByGit` is allowed, nothing else there.
- `tidy` also removes `packed-refs.new`, under the rule for `packed-refs.lock` (a killed Git leaves it, and `update-ref -d` of a packed ref fails while it is there). ARCHITECTURE §5.1 names it.
- `Store::ledger_paths` (review finding 7): it counts every file of the listing, `format` included, against `Limits::ledger_files` while it reads and stops with the ceiling's error when it is passed; it reads modes and object types with the names (not `--name-only`) and refuses a ledger with anything but a regular file at a record path, with the error `Ledger::read` gives for it.
- The read that says which objects are here (review finding 6): it answers for each name whether the object is missing, or its type and size; it never takes "not missing" for "a transcript". `status` counts a transcript only when the answer is a blob, and a session ref only when it is a commit. `status` resolves the session refs once (one `for-each-ref`) and asks by commit ID, so that one run does not mix two states of a session.
- One classification of leftovers (review finding 11): `doctor` and `tidy` use the same function to say what a file in the store is (a ref lock under `refs/register/`, `packed-refs.lock`, `packed-refs.new`, a temporary ref, an unfinished pack or object, a `.keep` that `fast-import` wrote, a `.keep` of somebody else, a crash report). `doctor` warns for exactly what `tidy` would remove: a `.keep` that somebody else placed gives no warning, and a lone `packed-refs.lock` or ref lock does. One test per kind, in both.
- M2-4-import was accepted while this packet ran (commit `30fac69`) and is in the working tree. `crates/cli/src/import/store.rs` matches `PlanError` in `refused()`: add the arm for `TooManySnapshots` there, with a message that names the session key and says that the session has 511 captures that stand beside each other, that this one is not stored, and that `scrub` (later) or a new session is the way on; exit 2. One test through `import`. The test doubles of `Machine` and `Host` in `crates/cli/tests/cli/**` may get the methods you add to the traits.

## Files

May create or change: `crates/cli/src/status/recorded.rs`, `crates/cli/src/doctor/**` and their tests (only for the two moves from M2-3 above), `crates/core/src/plan/**`, `crates/core/src/session_tree*` (the constant, the two refusals and the merge rule only), `crates/core/tests/plan.rs`, `crates/core/tests/session_tree*.rs`, `crates/host/**`.
Must not change: kernel, adapters, render, the rest of cli (if `cli` stops compiling because of a trait method you add, add the method to its test doubles only and say so), specification, vectors, scripts. If a vector in `docs/spec/vectors/trees.json` now disagrees with FORMATS §4, do not edit it: say which, and I regenerate.

## Acceptance

1. Each of the review's findings 1 to 6 and 8 has a test that fails on the code of commit `d687d36` and passes now. The report has a table: finding, test, how you saw it fail.
2. `scripts/gate fast` prints `RESULT: PASS`. Mutation testing of `core::plan` and of `store_io::{apply,leftovers}` leaves no surviving mutant, or each is listed with its reason.
3. The crash test still interrupts at every host call, with the new number of calls asserted, and the measurements of REQ-NFR-005 are repeated (one more process for `tidy`? say what it costs and where the time goes).
4. The report lists every file `tidy` may remove, by pattern, and for each why no live process can need it when it is removed.

## Out of scope

`repair`, `doctor --fix` and packing (M2-6, M3). The time of a transcript without times and the capture decision (M2-4-import). Git 2.34 and 2.35 durability (M7). Windows.
