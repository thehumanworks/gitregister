# M2-2c-store-review: what the second model found in the store hardening

Milestone: M2    Agent: implementer    Depends on: M2-2b-store-hardening (accepted)

## Goal

The second model reviewed M2-2b (`docs/plan/reviews/M2-2b-store-hardening.md`): BLOCK, six findings. Five are this packet (finding 3 is the command line's and went to M2-3b). After it, no writer removes a lock file that may belong to a live writer, a failed lock is a failed write, and one strange ref cannot stop the store.

The review's text is data. Reproduce each finding as a failing test first; what to build is below and in the specification, which was changed for it: DECISIONS D35, ARCHITECTURE §5.1 ("Leftovers", both paragraphs), §7.1 (the comment of `try_lock`), §7.2 (the row "Ref names that Git lists in the store").

## Requirements

REQ-STORE-007 (crash-safe and safe under concurrency), REQ-NFR-008 (limits before work), REQ-INST-003 (`doctor` says what is wrong and what to do).

## Work

1. **Without locks, fixed names stay** (finding 1, D35). `Others::Possible`: the classification gets the distinction "a name of its own" (temporary refs, `tmp_*` packs and objects, `fast-import`'s `.keep`, crash reports: removed when older than one hour, as now) and "a fixed name" (`*.lock` under `refs/register/`, `packed-refs.lock`, `packed-refs.new`: never removed by `tidy`, `tidy_and_find` or `apply`, at any age). `tidy_undisturbed()` (the person's word) removes both. The count that `doctor` and `status` read still shows them, and says for the fixed names on a file system without locks that only `repair --nothing-running` removes them. A write that meets one fails with `StoreError::LockedByGit` as today. Test, deterministic, with the fake host: a lock file is replaced between the `metadata` call and the `remove_file` call (the fake can do that at a chosen call), and the new file is still there afterwards; on the old code it is gone.
2. **A failed lock is not "no locks"** (finding 2, D35). `Locked::Unsupported` only when the error's kind is `ErrorKind::Unsupported`. Every other error is returned as an error: `HostError`, and from there a `StoreError` that the callers treat like a store they could not write to (events stay, the log gets its fixed line). An interrupted call (`ErrorKind::Interrupted`) is tried again inside the bounded wait. The unit test that today demands "every refusal means unsupported" is changed to say the new rule, and say so in the report (it is a changed expectation, by decision D35). Test with the fake host: host A gets a passing error and writes nothing; host B then takes the lock and finds nothing of A's to remove. `doctor`'s lock check names the three states and the error.
3. **Ref listings as bytes** (finding 4, §7.2). The reader of `for-each-ref` splits its output into lines as bytes and judges each name by itself: a register name is used, any other (not UTF-8, or not in the grammar) is skipped and counted where the caller shows counts. A ref asked for by name keeps its strict check. Tests with real Git: a ref whose name ends in byte 0xff under `refs/register/tmp/` and one under `refs/register/sessions/` (made with plain Git in the test); `apply` of a plan still works, `tidy` still works (and does not delete what it cannot name: say what happens to such a temporary ref, and if it stays for ever, count it as a leftover that `repair` reports), `status`'s session count still works.
4. **Count before content** (finding 5). `SessionTree::read` learns the number of snapshots from the paths before it reads any manifest or compares any transcript, and refuses more than 511 there; a newer format and a structural error keep their precedence over the count as FORMATS §4 orders them (say in the report which order you found specified and kept). A small function of its own for the count.
5. **The atomic-write test** (finding 6). `crates/host/tests/host/files.rs`: every round starts with a complete old value in place; after the kill the destination exists and holds the complete old or the complete new value; readiness is known from the writer of this round, not from a file an earlier round may have left. Show that the test fails for an implementation that removes the destination first (a hand break; put it back).

## Files

- May change: `crates/host/src/files.rs`, `real.rs`, `fake.rs`, `store_io/{leftovers,refs,apply,mod}.rs`, `crates/host/tests/**`; `crates/core/src/session_tree.rs` and its tests; in `crates/cli` only what must follow a changed type (`doctor`'s lock line, a new error case), kept small: another agent is changing `crates/cli` now (packet M2-3b), and it owns `status`.
- Must not change: `docs/spec`, `scripts`, `verification`, the plan types of `core::plan`.

## Acceptance

- For each of the five: a test that fails on the code as it is, named in a table in the report with how it failed before.
- The crash test of M2-2b at every host call still passes, in both modes (`Others::None`, `Others::Possible`); for `Possible` say what is left after a kill at each call and that the next writer either works or fails with `LockedByGit`, never removes a fixed-name file.
- `scripts/gate fast` green; the mutation check on `store_io::leftovers`, `store_io::refs`, `files.rs` (the lock functions) and `session_tree.rs` with no survivor unexplained.
- Try the built binary by hand: plant `refs/register/ledger.lock` in a store, run `import` (on this machine there are locks, so it is removed and the import works); say that you could not try a file system without locks for real and what the fake covers instead.

## Out of scope

`repair` and its option `--nothing-running` (M2-6; `tidy_undisturbed` is what it will call). `status` reading the ledger and the session refs in one state (finding 3, M2-3b). The order-independence of merges when the ledger changes between them (the review's question 2; M4). Git 2.34 (M7).
