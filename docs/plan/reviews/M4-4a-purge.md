# Audit: M4-4a-purge

2026-12-26, read-only, by the auditor of `sync`, at `.work/m44a` `ba36aba` (over dev `b07164a`), own clone `.work/audit-m44a`, logs in `.work/_scratch/audit-m44a/`. macOS; the crash, interleaving and foreign-ref trials with Git 2.56.1 only.

**FIX. 0 BLOCK, 2 MAJOR, 7 MINOR.** REQ-PRIV-002 is met on the normal path with both Gits: gone from this clone, the remote and the other clone (searched raw and unpacked: plain, cruft pack, commit-graph, reflogs, the remote's words in `error`), never sent or captured again (`import`, a hook event, `link`, `fetch` and `sync` against a remote that kept the ref, `repair`), no text of the session in any reading command. Not met: a run can end with status 0 while the content is still in the store.

## Findings and what was decided

- **M1, MAJOR: status 0 although the content is still in this clone**, with a ref that is not ours (`refs/heads/mine` in the store) on the session's commit. (a) `purge` twice: the first run rightly ends with 2, the second with 0 and `done`, and `sync`, `status`, `repair`, `verify` then find nothing wrong (`purge/here.rs`: the second run finds no ref of ours, so nothing is checked). (b) The `fetch` of a clone that receives the tombstone ends with 0 and "removed here: 1 transcript" (`sync/receive.rs` drops the list of commits that are still there). Decided: the `purging` file names the commits to look for (`here`), the store is asked after every removal, status 2 while one is left, in every clone (ARCHITECTURE 5.6, FORMATS 7).
- **M2, MAJOR, tests:** ignoring the error of `remove_unreferenced`, the "still in the store" answer or the error of `forget` in `purge/here.rs`, and the error of `remove_unreferenced` in `receive.rs`, passes the tests. Round 2.
- m1: a pack without its index survives with status 0 (Git 2.56.1; planted, not made by a real kill) and still holds the content; `repair` leaves it. Decided: a leftover (5.1, 5.6).
- m2: a pack with a `.promisor` file can never be emptied (planted; gitregister makes none), and the advice is wrong. Decided: the right words.
- m3: the text says "removed from this clone" when `gc` failed. Decided: never (FORMATS 8).
- m4: a `sync` during a `purge` in the same clone can end with "This is a bug of gitregister", "`git update-ref` failed with status 128" or "Run `git register repair`" (4 of 24 moments; nothing lost, the next `sync` succeeds). Decided: it ends as "moved, run again".
- m5: a hook's event of a purged session whose transcript lies outside the agent's folder landed in `events/failed/`. Decided: dropped before anything else is judged.
- m6: `status --json` has no count of the deletions. Decided: `remotes[].purging` as FORMATS 8 says, and `purgingHere`.
- m7: breaks that no test catches: `deletes_content` ignored in `removal.rs`; `state/facts` or `state/sessions` not removed; a remote ledger that cannot be read taken as "nothing there" or as empty; a note for a session that is not purged, or of kind `scrub`, treated as a purge; a leftover that cannot be removed ignored, crash reports not removed, the `.keep` of a running import removed where there are no locks; the source path that only a hook named. Round 2. Sixteen other breaks were caught.

## Other results

- Interleaving, a purge at each moment the lock was free: `import` 30, `link` 15, `fetch` 25, drain 25, `sync` 24 moments: nothing lost (4 `sync` failed with wrong words, m4).
- Crash: killed at the writing calls and every 12th after; the session was never shown. `sync` always finished the remote; in 11 states the content stayed here with status 0 and the note gone, and `state/` files in 9 (the gap decided before the audit: the note stays and the removal is redone). `purge` finished every state.
- The remote: at `none` and `ledger` the remote never got a record beyond a plain `sync` plus the tombstone. Two push URLs: `unfit`, nothing deleted. An unrelated repository with the same session ID: `unfit`, unchanged.
- Other clones lose their content by `fetch` alone, snapshots they never sent included, and never send them.
- Scope: no flag, key or word beyond the specification; the dry run changed no byte and never started the remote's program.

Asked and decided: `purge` does not say that a remote held snapshots this clone never saw, and another clone is told only the number (the deletion everywhere is what was asked for). The comment in `repair/captures.rs` that says `purge` comes later is corrected in round 2.

## Not verified by the audit

A file system without locks (read only); "one call fails" followed by `sync`; the old Git in the crash, interleaving and foreign-ref trials; `sync::` tests against the breaks in `removal.rs` and `purge/here.rs`; real kills of a Git process; SHA-256 stores with a remote; signing; a hand trial of the built binary beyond one drain.
