# M4-2c-sync: audits

Four audits by the spec-auditor, each on the round's scratch commit in a clone of its own. The trials are the auditor's (`crates/cli/tests/cli/sync/audit.rs` in its clones under `.work/`); they are not part of the product's tests.

| Audit | On | Verdict | Findings |
|---|---|---|---|
| 1 (2026-12-25) | round 1 | FIX | 3 MAJOR: `--restore` sent transcripts that were not allowed, and two more; closed in rounds 2 and 3 |
| 2 (2026-12-25) | round 3, `4015356` | FAIL | 1 BLOCK: `--restore` sent a record of a newer format that names a session, while that session was private (`crates/core/src/sync/restore.rs`). 4 MINOR: "Nothing was pushed" beside `sent:`; the text form printed the ledger of before; a dry-run test that could not fail; a note `trusted` lost during a restore |
| 3 (2026-12-26) | round 4, `0ec4275` | **PASS** | 0 BLOCK, 0 MAJOR, 1 MINOR |

## The decision behind round 4

While any session is `never` here (private, or of mixed scope without `allow`, or with a state that cannot be read), every record of a format that this version cannot read stops `--restore`, whatever it names: nothing in such a record is trusted (ARCHITECTURE 5.5).

## Audit 3 in numbers

- Random orders of commands (with newer records, `fetch`, `--restore --dry-run` and a lost or damaged `trusted` in the mix): Git 2.56.1, 279 runs, 458 new items on remotes, 22 restores that sent something, 0 leaks; Git 2.34.8, 198 runs, 333 items, 21 restores, 0 leaks. With the old rule put back the same 32 seeds report 2 leaks, so the trial notices the fault.
- A newer session, tombstone, link and void, and two records of an unknown type, each beside readable records: status 2 and an empty remote for a private session, one of mixed scope and one with an unreadable state file; status 0 and the ledger back when no session is `never`.
- A fetch that brings a newer record during the restore, at each of four points: with a private session the record never arrived.
- The run that goes on as a plain `sync` after the note `trusted` is lost or damaged sends only what a plain `sync` may.
- The two changed expectations of round 4 are forced by FORMATS 8 and by the decision above; neither is weaker.
- No new flag, key, fixed output word, format, dependency or `allow`.

## Open after audit 3

- MINOR: when only a newer record holds the ledger back, the message does not name the private session that causes the stop (M7-5 item 40).
- `private` for a session that only a newer record names is refused (M7-5 item 39); when no other session is `never`, a later `--restore` sends that record back. By reading, not run.

## Not verified by the audits

`scripts/gate`, the end-to-end package and the mutation tool (the architect's acceptance run does the first two); the fetch-during-restore and lost-note trials with Git 2.34.8; the round joined onto dev; a real network remote.
