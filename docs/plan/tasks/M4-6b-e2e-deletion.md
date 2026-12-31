# M4-6b-e2e-deletion: purge, scrub, a transcript on demand, signing and the automatic sync, end to end

Milestone: M4    Agent: acceptance-tester (the one of M4-6a: it has the scenes)    Depends on: M4-6a; the specification only (the commands land with M4-3, M4-4a, M4-4b, M4-5a, M4-5b; the tests are written before them)

## Goal

Black-box tests, written from the specification alone, of what removes and what reaches further than `sync`: `purge`, `scrub`, `transcript --fetch`, signed publishing and the sync that follows a push. They use the scenes of M4-6a (clones, bare remotes, sessions with marker strings, remotes that refuse). As in M4-6a the second product is the list of what the specification did not decide, with the two readings and the one the test took; it goes to the architect before the implementers finish.

## Requirements

REQ-PRIV-002, REQ-PRIV-003, REQ-SYNC-005, REQ-SYNC-007, REQ-SYNC-008, REQ-LEDGER-004, REQ-QUERY-009, REQ-PRIV-001, REQ-NFR-004, REQ-NFR-006 (read each in `docs/spec/PRODUCT.md` and name it in the tests that cover it).

## What to read, and what not

Read: `docs/spec/PRODUCT.md`; ARCHITECTURE §5.5 ("Signing", "A transcript that is not here", "Auto", "Mirror pushes"), §5.6 (all of it), §7.4, §7.5; FORMATS §3 (tombstones), §4, §6 (`purging`, `remote-error`, `pushed`), §8 (`purge`, `scrub`, `transcript`, `status`, `sync`); DECISIONS D47, D48, D49, D50. Do not read `crates/` or the packets of the implementers.

## After D83 and D86 (2026-12-27), which count where a scenario says otherwise
Scenario 1: B has A's transcript only after `transcript --fetch` (a `sync` no longer brings a colleague's transcript); the scenario's B asks for it first. Scenario 6: B has the new snapshot after its `sync` when that `sync` fetched the ref because of the scrub, and keeps it (D86 point 5); a B that never had anything of the session and does not share has neither.

## Scenarios (one test or more each)

Purge:
1. A shares a session at level `all`, B has it after `sync`. A purges: nothing in A's store holds the transcript's markers (search the objects after the packing that the specification names), `show` says `purged` and never the first prompt, the remote's session ref is gone and its ledger has the tombstone, and after B's `sync` B's copy is gone as well.
2. The session cannot come back: `import` of the same transcript and a capture of the same session end with status 0 and the result `purged`, and record nothing, on A and, after `sync`, on B.
3. A remote that refuses: reported as refused with status 2, remembered, finished by a second `purge` or by `sync` once the remote accepts. A remote that cannot be reached: the same, as unreachable.
4. No consent is needed to delete: after `share origin none` a `purge` still removes from the remote. `--dry-run` changes nothing, byte for byte, and starts no Git process with a URL.
5. A second session that shares content with the purged one keeps it. Purging twice says so and ends with 0. A full key that the register does not know is accepted (ARCHITECTURE §5.6, `wasKnown` false); digits that name no session, fewer than 8 digits, and text that is no key: status 2, nothing written.

Scrub:
6. A value that no rule knew at capture, then a rule for it, then `scrub`: the new snapshot lacks the value everywhere (store, remote, B after `sync`), the old snapshot is gone from all three, and the ledger says which replaced which. Nothing new to find: nothing is written.
7. Level `ledger`: only records go. A `private` session, and one with pending work: scrubbed here, nothing new sent, what was shared before is still replaced or removed there.
8. A purged session is refused. `--dry-run` as for purge.

A transcript on demand:
9. B has the ledger and not the transcript: `transcript` says so, names `--fetch` and uses no network; with `--fetch` it prints the transcript, and B's code repository is unchanged byte for byte.
10. What was fetched to be read is never sent on: B shares a second remote at `all` and syncs, and the session is not there.
11. A tree on the remote that does not match the ledger (a transcript that differs from its manifest; a snapshot without an entry) is refused and not kept. After A purges and B syncs, B's fetched copy is gone.

Signing:
12. With signing required and an SSH key made by the test (never a key of the machine's user): the published commit verifies with `git verify-commit` and the test's allowed-signers file. When signing fails, nothing is on the remote, the run says `not signed` with status 2, and the automatic sync does not try again.
13. `verify` with signing required: passes when every published commit is signed, fails and names the commit when one is not.

The automatic sync:
14. With `register.<remote>.auto` true, `git push` is followed by a sync that publishes what became shareable; the push itself is not delayed beyond the bound of REQ-NFR-004, never fails because of it, and prints nothing of it. Wait for the result with a condition and a bound, never a fixed sleep.
15. A rejected push and `git push --dry-run` publish nothing. With a remembered refusal nothing is tried at the next push; a plain `sync` tries again. With `auto` unset a push starts nothing and `status` shows a push that no sync followed.
16. It can ask nothing: with a transport that would ask for a login (the scene of M4-6a), the background sync ends without waiting for input, and the next `status` says what went wrong.
17. `status` for a remote, in text and `--json` (`remotes`): never shared; shared and all there; records waiting; URLs changed; an error remembered; a purge unfinished.

Footprint:
18. After all of it, in every clone: `git status --porcelain` empty, `git for-each-ref` of the code repository unchanged apart from the test's own pushes, no marker string of a purged or scrubbed transcript in any object of any store or remote.

## Files

May create or change: `tests/e2e/tests/deletion.rs`, `tests/e2e/tests/reach.rs` (on demand, signing, the automatic sync), `tests/e2e/src/**` (helpers; keep what existing tests use).
Must not change: anything else.

## Acceptance

1. Every scenario has at least one test that names its requirement; the tests compile and `cargo clippy` is clean for the package (`scripts/gate fast`).
2. The tests fail today only because the commands or options are missing (say how each fails); new helpers are tried on their own with plain Git.
3. The report has the list "what the specification did not decide".
4. No test sleeps a fixed time; every wait and every stand-in that waits has a condition and an end of its own.
5. Tried as in M4-6a: a throwaway reading of the specification outside the repository against which the tests can pass, and faults planted in it that the tests catch. Say what that shows and what it does not.

## D112. A purge received after an interrupted write

Add a case in `tests/e2e/tests/deletion.rs` for a clone whose only
evidence is an abandoned temporary session ref. Check the exact bytes
in the store before and after the purge reaches it. Exercise a direct
fetch and one after writing an unrelated session. Check that unrelated
content remains available and that a retry is safe. Run the case
against the previous and corrected binaries with both pinned Gits.

## Out of scope

http(s) and real forges (M7). GPG and X.509 signing (the SSH format stands for the mechanism; say so).
