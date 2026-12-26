# M3-9-parent-shown: audit

Auditor: spec-auditor (Opus 5.6), read-only, own clone. 2026-12-26. Two looks: rounds 1-2 (`bfde93d`), then round 3 (`2253de6` on dev `407751f`).

## First look: FIX, 0 BLOCK, 0 MAJOR, 3 MINOR

| # | Finding | Decision |
|---|---|---|
| 1 | Entries of the shown snapshot that disagree about the parent (or a purged session with entries that name two): the session was shown without a parent while each named session counted it | A session always has one parent and counts once: FORMATS 8, settled as section 3.3 settles the family. Round 3 |
| 2 | The count in the head of `transcript` could be too low with a record of a newer format, and nothing said so (REQ-NFR-007) | The same sentence and condition as `sessions`. Round 3 |
| 3 | One half of the one-pass test could not fail | Removed; the time comparison guards the cost. Round 3 |

Notes of the first look: the viewer names no parent (goes to M6-2, round 2); `resolve --json` shows no session and so no parent; keys can hold only `[a-z0-9-]:[A-Za-z0-9._-]`; a session that names itself is refused when read; a cycle of two does not loop; a long key widens the column of `sessions`. 13 of 14 lines broken by hand were caught; the 14th changes no output.

## Second look: ACCEPT, 2 MINOR

All three closed, each tried again by hand. `SessionState::parent` gives what FORMATS 8 says in every case that was tried (16 variants of each case with a shown snapshot, 27 combinations without one, two snapshots that replace each other); the order that `stated` needs is guaranteed by how the ledger is read; the condition of the note equals that of `sessions` over the whole ledger (by reading). Six lines broken by hand, all caught.

| # | Finding | Decision |
|---|---|---|
| 1 | The time limit of the one-pass test has little room on right code (ratio 3.0 to 3.7 where 2 is needed, at a load near 39) | More room, the broken variants stay 58 times and more away. Round 4 |
| 2 | FORMATS 8 did not hold the rule of the note, and the note is on standard error, so a saved HTML page has the count without it | Written into FORMATS 8 as it is built: on standard error, with the command's other notes. Whether saved pages should carry the notes of their command is a question for all notes at once (M7-5) |

A consequence of the rule, as specified: a purged session with an entry that names nobody and has the smaller snapshot ID shows no parent, where before it showed the one that any entry named. The same session imported twice from different generic files can give such entries.

## Not verified by the auditor

The gate, clippy, the end-to-end tests, Linux, the old Git, `cargo mutants`; the built binary (the trials ran through the test fixture of the CLI). The architect's acceptance run and hand trial cover the gate, the end-to-end tests and the binary.
