# M2-6-verify-repair: `verify` and `repair`

Milestone: M2    Agent: implementer    Depends on: M2-2b-store-hardening, M2-3-cli, M2-4-import (all accepted). M2-5b-queries may run beside it: see "Files".

## Goal

After this packet `git register verify` tells a person whether what is recorded can be believed, in four separate results that never show "not checked" as "pass", and names every problem it found, not only the first. `git register repair` puts a store that was interrupted or disturbed back in order: it removes what a killed writer left, completes a capture whose second half is missing, clears caches that cannot be read, and packs.

## Requirements

- REQ-LEDGER-003: four results (structure, history, signatures, content), each pass, fail or not checked with the reason; any fail gives exit status 1 and names each problem.
- REQ-LEDGER-001 (the check of it): a ledger commit that removes or changes a path of a parent fails history.
- REQ-INST-006: `repair` completes interrupted work and rebuilds derived local state.
- REQ-STORE-007: after `repair`, an interrupted capture is whole, with no duplicate record.
- REQ-NFR-007: records of a newer format pass structure when they keep the envelope rules, and are counted as "newer format".
- REQ-NFR-005 (measured here): verifying 100 new ledger commits takes under 1 s and a full `verify` under 60 s, with 100,000 links.
- REQ-NFR-006: a problem is named by path, ref, commit and kind; never by content.

Read: ARCHITECTURE §5.8 (the table is the specification of `verify`), §5.1 ("Leftovers", "Packing", the crash paragraph), §4.5 (`verified`, `captured/`), §7.2, §7.3, §7.5; FORMATS §3.0 (envelope rules), §3.1 to §3.3, §4 (session trees, "Invalid trees"), §6; DECISIONS D29, D30, D31; the reports of M2-2, M2-2b and M2-4-import.

## Design

### Core: `core::verify` (pure)

Today `Ledger::read` and `SessionTree::read` stop at the first problem, which is right for a command that must not act on a damaged store and wrong for the command whose job is to describe the damage. Build the describing form without changing the stopping form:

- `structure(leaves) -> StructureReport`: every leaf is judged on its own (canonical, valid for type and version, at the path of its hash, path of a known shape, object type and mode), then the ledger as a whole (two different entries for one snapshot). Every problem is a value: the path, a problem of a closed set, nothing else. A record of unknown format that keeps the envelope rules is counted, not a problem. It must take leaves one at a time (an iterator) and hold no more than the facts it needs for the whole-ledger rules, so that a ledger above the read ceilings can still be verified.
- `history(steps) -> HistoryReport`: a step is a ledger commit, one of its parents, and the paths that differ between the two with how (added, removed, changed, type changed). Removed, changed and type-changed fail and are named with the commit. A commit without parents passes.
- `content(session facts) -> ContentReport`: for each snapshot whose transcript is here: the size and SHA-256 against the manifest, the manifest's hash against its ID, that a SessionEntry names it, and that the entry is the manifest's projection. Sessions without local content are counted as not checked.
- One rule decides each result word from its report (fail when any problem; not checked with a reason when nothing could be checked; else pass), and the same values make the text and the JSON.

The two readers that stop at the first problem and the report that lists all must not be able to disagree: a property test over generated trees (use the generators of `crates/core/tests` and the vectors of `docs/spec/vectors/trees.json`, refused trees included) says `Ledger::read` succeeds exactly when the structure report has no problem, and when it fails, its problem is in the report.

### `verify [--full] [--json]`

- **structure**: streams the whole ledger tree at its head (one `ls-tree -r` and one `cat-file --batch`, as `Store` already reads; add the streaming read to `Store` if it is missing). No ceiling on the number of records; the limits on one record stay.
- **history**: every ledger commit from the state file `verified` (exclusive) to the head, all of them with `--full`, or when `verified` is absent, unreadable, or names a commit that is not an ancestor of the head (say which in the reason). The differences come from Git in one process for all commits (for example `rev-list --parents` and `diff-tree --stdin -m -r --no-renames --name-status -z`; decide and list the commands). When history passes, `verified` is written with the head (a canonical object with `t` and `v`, FORMATS §6; give me the keys). It is written atomically and without the lock: two runs can only write commits that were verified. Remotes are M4: until then the result is about the local ledger, and its line says "local ledger" so that M4 can add a line per remote.
- **signatures**: not checked, with the reason "signing is not required". The option `--require-signed` and `register.sign` arrive with publishing (M4); do not add them.
- From M2-4-import: `Store::read_session_content` reads every transcript of a session to return one, so a session with many diverged captures costs the square. Add the read of one chosen transcript (checked against its manifest) and let `import` use it.
- **content**: every session ref of the store. For each: the tree must be a valid session tree (an invalid one is a problem that names the ref and the commit, and the rest of that session is not checked); every transcript in it is checked as above in one `cat-file --batch` stream, hashing as it reads and never holding more than one transcript. Sessions of the ledger without local content: not checked, by count ("1,204 sessions have no transcript here").
- Output: four lines first, one per result (`structure  pass  100,312 records, 3 of a newer format`), then for each failed result its problems, one line each: path or ref, commit where it applies, and the problem in words from one table. At most 50 problems per result in text, then "and N more"; `--json` has all of them up to 10,000 and a count. Exit 0 when nothing failed, 1 when anything failed, 2 when it could not run (no repository, no store, Git failed). `verify` on a store with no ledger yet: four results, structure and history "not checked: nothing is recorded", exit 0.
- `verify` changes nothing but `verified`. The footprint test allows exactly that file.

Planted damage, each made with plain Git in a temporary store, each test asserting the named problem, the result of the other three, and the exit status: a record that is not canonical (a space; keys out of order); a valid record at the path of another hash; a path of unknown shape at each level; a record with an executable mode, as a symbolic link, a tree where a file belongs, a file where a tree belongs; two different entries for one snapshot; a ledger commit that removes a record; one that changes a record in place; a merge commit that drops a record of one parent; a transcript with one byte changed (same size); a transcript one byte longer; a manifest whose hash is not its ID; a snapshot in a session tree that no SessionEntry names; an entry that is not the projection of its manifest; a session ref that points at a commit with a parent. And one store with ten of these at once: all ten are reported.

### `repair [--nothing-running] [--json]`

Takes the lock (bounded wait; busy: status 2). In order, and each step printed as one line saying what was found and done, also when nothing was:

1. **Leftovers**: `Store::tidy` (M2-2b). On a file system without locks it removes what is older than one hour and lists the younger leftovers; with `--nothing-running` it removes them at once (ARCHITECTURE §5.1; the option's help says in one sentence what the person is asserting: that no other gitregister or Git command is at work in this repository).
2. **Half-done captures** (DECISIONS D29): for every session ref, a snapshot in its tree that no SessionEntry names, in a session that is not purged and for a snapshot no tombstone names, gets its SessionEntry: the projection of its manifest. This needs no source file. It goes through the same decision as a capture where one exists in `core::capture` ("completed"); if that code cannot be reused as it is, say why, and do not write a second rule for what an entry is. Content that a tombstone covers and that is still here is reported and left (removing it is `purge`, M5).
3. **Caches**: a `captured/` file or `verified` that cannot be read, has an unknown version, or names a session or commit the store does not have is removed (they are rebuilt by use). Nothing else under `state/` is touched.
4. **Session refs that are not valid session trees**: reported with ref and commit, and left. A capture replaces them (FORMATS §4); `repair` never deletes content.
5. **Packing** (D30): `git gc` in the store with unreachable objects kept for two weeks, holding the lock, Git given the lock as M2-2b does for writers.

Exit 0 when everything it found is in order afterwards; 2 when something remains that it could not put right, with one line per remaining thing and what to do. `repair` twice in a row: the second run finds nothing and changes no file (footprint test). `doctor`'s advice lines name `repair` wherever `repair` is now the fix: check each line of `doctor` against what `repair` does.

Crash test: `repair` stopped at every host call, then `repair` again: the state of an undisturbed run. Starting states: each leftover of ARCHITECTURE §5.1, both halves of D29, unreadable caches, a store with 10,000 loose objects.

## Files

May create or change: `crates/core/src/verify.rs` or `crates/core/src/verify/**`, `crates/core/src/lib.rs` (the module line), `crates/core/tests/verify*.rs`, `crates/host/src/store_io/**` and `crates/host/tests/store/**` (reads that stream and reads that report every problem; no change to what `apply` writes), `crates/cli/src/verify*`, `crates/cli/src/repair*`, `crates/cli/src/table.rs` and `crates/cli/src/lib.rs` (the two rows and their wiring), `crates/cli/src/doctor/**` (advice lines only), `crates/cli/src/import/store.rs` (only the call of the one-transcript read), `crates/cli/tests/**` (new files, and the table tests).
Must not change: kernel, adapters, render, `core::ledger`, `core::session_tree`, `core::plan`, `core::capture` (if a function there has to become public, say so under "Needs a decision" and make only that change), the other commands of cli, specification, vectors, scripts.

If the queries packet (M2-5b) runs at the same time, it works in another copy and owns `crates/cli/src/output.rs`, `crates/render/**` and `crates/core/src/query*`; keep your lines in `table.rs`, `lib.rs` and `crates/core/src/lib.rs` to additions, so that the two merge.

## Acceptance

1. Every row of the table in ARCHITECTURE §5.8 has a test per "fails when" clause that fails when the check is removed; tests name their requirement.
2. `scripts/gate fast` prints `RESULT: PASS`. Mutation testing of `core::verify` leaves no surviving mutant, or each is listed with its reason.
3. In the report, verbatim from runs: `verify` on a healthy store; on the store with ten problems (text and `--json`); `repair` on a store with every kind of leftover and a half-done capture, then `verify`, then `repair` again.
4. Measurements on the 100,000-link store (release build; say how it was built: depth of history, merges, sessions, packed or loose): `verify` after 100 new commits; `verify --full`; `repair` with 10,000 loose objects. Where the time goes for each. If a target is missed, say what dominates and do not weaken a check to reach it.
5. No problem line, log line or JSON member carries a byte of a record's or transcript's content: a test plants a secret in a damaged record and in a damaged transcript and searches everything the commands printed and logged.

## Out of scope

Remote ledgers and `trusted` (M4). Signatures (M4). Retrying failed events (M3). `purge`, `scrub` and removing tombstoned content (M5). `check` (M6). Hooks (M3).

## From M2-2c and the end-to-end tests (2026-12-23)

- `repair --nothing-running` calls `tidy_undisturbed`, which removes the fixed-name locks of Git and every strange ref under `refs/register/tmp/` (D35 with its addition). `repair` without the option reports both and says which option removes them. The end-to-end test `every_ref_under_tmp_is_a_leftover` (`tests/e2e/tests/concurrency.rs` or `footprint.rs`) must pass after this packet.
- `tests/e2e/tests/verify_repair.rs` has 15 black-box tests for the two commands, written from the specification alone. They are the acceptance of this packet beside its own list: run `cargo test -p e2e --test verify_repair` against the built binary, and report each test that still fails with the reason (a difference from the specification is fixed here; a test that asks for something the specification does not say is reported, not bent).
- From M2-2c, round 2: a store that has a ref below the name of the ledger (`refs/register/ledger/x`) and no ledger can never get one, because Git refuses to create a ref beside it; every write then fails with "update-ref failed" after making its objects. `doctor` names such a ref (and one below a session's ref name) as what is in the way, and `repair --nothing-running` removes it when it is no ref that this version writes. A strange ref whose name the file system cannot hold as a lock file (not UTF-8 on macOS) stays even then: `repair` says so and names `git pack-refs` with a hand edit as the way out only if you verified one that works.

- From M2-2c, round 3: every `delete` in a ref transaction has `option no-deref` before it; keep that in anything `repair` deletes. Three mutants in `crates/host/src` survive from M2-3b and are yours to close with tests: the exact limit of entries in the fake `list_dir` (two), and `probe_lock` in `files.rs` taking every error in looking at the lock file for "there is no lock file" (a directory that may not be read shows it).
- The acceptance tester's file `tests/e2e/tests/verify_repair.rs` (17 tests, written from the specification, never run against these commands) is in your copy, untracked. It lands with this packet. You do not edit it: a test of it that fails is either a defect in your code or, when you think the test is wrong about the specification, a line in the report with the test's name and the sentence of the specification.
