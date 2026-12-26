# Audit of M4-4a purge, round 2 (`bfc2321` against `ba36aba`), 2026-12-26

Read-only audit by a spec-auditor agent, its second look. Verdict: **FIX**.

- M1 a and M1 b of the first audit are closed, and M2 is closed.
- Round 2 brings two new MAJOR faults: a data loss through the pack rule, and a lost capture of a session that is not purged.
- The three rules of D65 have four holes as written. Two of them still end with status 0 while content is here.

| Requirement | Met | Tested | Evidence |
|---|---|---|---|
| REQ-PRIV-002, M1 a (foreign ref, `purge` twice) | yes | yes | Status 2 both times, ref named. Same for `sync`, `fetch`, `--give-up` and `--json`. After the ref is deleted, `sync` ends 0 and the content is gone. New and old Git. |
| REQ-PRIV-002, M1 b (receiving clone) | yes | yes | `fetch` 2, `fetch` again 2, `sync` 2, `purge` 2. After the ref is deleted, `fetch` 0 and the content is gone. Both Gits. |
| REQ-PRIV-002, an earlier commit kept by HEAD or a reflog | no | no | Hole 1 |
| M2, a failed removal is told | yes | yes | Breaks caught |
| Capture of a sub-agent session whose parent is purged | no (regression) | a test fixes the wrong behaviour | MAJOR 2 |

## Holes in the rules of D65 / ARCHITECTURE 5.6

**1. Rule 2 asks only about refs. HEAD and reflogs also keep objects.**
- Steps: import a session and `sync`. In the store run `git update-ref --no-deref HEAD <commit of the session>`. Import a longer version, `sync`, then `purge`.
- Result: status 0, "purged ... (2 snapshots ... removed from this clone)". The old commit and the marker text are still in the store. A second `purge` and a `sync` also end 0.
- The reflog variant gives the same result: `core.logAllRefUpdates=always` in the store, and `refs/heads/mine` once on the old commit, now on the ledger. The rule is triggered but passes, because that ref reaches only what our refs reach.
- By reading, an index, a linked worktree and a `.promisor` pack are of the same kind.
- Suggested wording: after a removal without a failure, ask whether the store has *any* object that no ref of gitregister reaches, whoever keeps it.
- A user's global `core.logAllRefUpdates=always` alone does no harm (tried).

**2. Rule 1 does nothing when the list is empty.**
- With no commit of the session in the store, a failed removal leaves the list "as it was", which is empty. If the remotes are done, no note is written.
- Trial: `state/facts/<id>` cannot be removed. `purge` ends 2 with no note. Then `sync` 0, `fetch` 0, the file is still there, and `status` has no row for it.

**3. Rule 3 needs a ref.**
- A clone at level `ledger` knows the session but has no ref of it. Killed between tombstone and note: tombstone yes, note no, ref no. `fetch` ends 0, `status` says nothing, and the remote still has the session ref and no tombstone. By reading, a `sync` with a valid consent would finish it, so the gap is a remote without consent.

**4. Rule 3, "no remote's ledger has the tombstone, so it was written here"** (reading only): with two remotes, a cut-short purge whose tombstone also came through one of them counts as received. The note then has no remote, and the other remote is not visited unless it has a consent.

**Wording of rule 2:** a ref under `refs/register/remotes/<refused name>/…` or `refs/register/other` must count as unknown. The text says so, but `leaving::refs` skips such names silently. With an earlier commit under `remotes/-odd/…`, `purge` ends 0 and the text is held.

## Findings

**MAJOR 1. The new pack rule can destroy the store while the user runs `git gc` in it.** `crates/host/src/store_io/leftovers.rs:340-347`
- Window: Git gives `pack-X.pack` its name before `pack-X.idx`. Every writer of ours, also the drain in a hook, removes a pack whose index is not listed. The gc then deletes the old packs.
- What the lock covers: our own `fetch`, `index-pack`, `fast-import` and gc. Not a gc or repack that the user started. The listing is also not atomic.
- Real Git: a real `git gc -q` against a loop that applies the product's rule damaged the store in 3 of 3 tries with each Git (gc status 128, `fsck` status 2, no `.pack` left). In the control, which only looks, the window was seen in 75 of 76 tries with no damage.
- Built binary: with the gc's state between the two renames set up by hand, `import` ends 0 and removes the new pack. After the old pack and the loose objects go, `sessions` ends 2, `verify` 1, `repair` says "4 sessions not valid". Both Gits.
- Likelihood: the product looks once per write, so one gc is unlikely to be hit. The loss is the whole store.
- Fix: this follows ARCHITECTURE 5.1 ("a pack without its index"), so the specification changes too. For ordinary writers an age limit, or keep away while a live `gc.pid` exists.

**MAJOR 2. A session that is not purged loses its capture when its parent is purged.** `crates/core/src/drain/round/finish.rs:327`
- `outcome()` settles the event before it looks at the sub-agent sessions. If the child's transcript is unreadable once, or the store write fails once, the event is gone and nothing tries again (in the second case with no log line).
- `the_event_of_a_purged_session_is_dropped_whatever_is_wrong` fixes this behaviour for an unreadable child, so that expectation has to change.
- Fix: ignore only faults of the main session's own files. A child's fault still counts.

**MINOR 1. Paths that no test the auditor ran would miss** (one line broken each time): `leaving.rs:123` (drafts noted in `forget`); `pushed.rs:81-85` (the check of the drafts); `unreferenced.rs` (the error of `remove_crash_files`); `leaving.rs:315` and `:327` (errors of `forget` and `remove_objects` in `again`). These ran without the slow sweeps, which may catch some.

**MINOR 2.** `leaving.rs:216` advises `update-ref -d <ref>`. Elsewhere the advice is `update-ref --no-deref -d`. On a symbolic ref the first deletes the ref it points to.

## The six points asked
1. M1 a and b: closed. The remaining paths to status 0 are holes 1 and 2 and the refused remote name.
2. m1 closed but see MAJOR 1; m2, m3, m6 closed; m4 closed (with the old Git, a purge inside `sync` at 17 sampled places gave no bad end); m5 closed for the purged session but see MAJOR 2; m7 closed except MINOR 1.
3. The two mistakes of round 1: both fixes are right and tested.
4. New surface: `still_here`, `holders`, `drafts` and `remove_unreferenced` do what they say. The pack rule is MAJOR 1.
5. Changed expectations: no weakened test found.
6. Privacy: no transcript text in any message of `purge`, `sync`, `fetch` or `status` seen; they hold paths, ref names, keys and counts.

## Not verified
`purge::gaps`, the end-to-end tests, the gate, and the full `sync::`, `fetch::`, `drain` and `status` tests on unbroken code; the cost per event by measurement; hole 4; index, worktree and `.promisor` as keepers of an earlier commit; Linux; file systems without locks; round 3.

25 breaks: 20 caught, 5 not (MINOR 1).
