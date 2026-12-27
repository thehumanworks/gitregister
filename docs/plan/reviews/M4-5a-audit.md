# Audit of M4-5a (`transcript --fetch`), round 1

Auditor: spec-auditor `a5f96de7b6f7c7821`, 2026-12-27. Saved by the architect from the auditor's answer (the auditor writes no files). Audited: the staged change of `.work/m45a`, saved as `.work/_architect/m45a-r1.patch`.

**Verdict: FIX.** Must fix: finding 1. Fix or decide: findings 2, 3 and 4. Finding 5 is a false sentence in the packet and the report. The architect's decisions are in DECISIONS D93 and in the packet's "Round 2".

"Run" means reproduced with a probe test in the copy. "Read" means from the code only.

| Requirement | Met | Tested | Evidence |
|---|---|---|---|
| REQ-SYNC-007 (on demand) | Except finding 1 | Yes, but no test has finding 1's interleaving | `transcript::`, 51 passed |
| REQ-SYNC-006 (checked, kept apart) | Except finding 1 (unjudged objects stay) and 3 | Yes | break 6: 10 tests red |
| REQ-PRIV-002 | With locks yes; without locks not after a kill (finding 4) | With locks yes | breaks 0 and 1 red |
| REQ-QUERY-005, REQ-QUERY-009 (`older`) | Yes | Yes | breaks 7, 8 and 9 red |
| REQ-NFR-009 | Except finding 1 (it says "only an older state" when the newer one was just fetched) | Partly | finding 1 |

## Findings

**1. MEDIUM-HIGH, run. A newer transcript is fetched, not judged, and left in the store without a ref. The command then says there is only an older state.**
- Where: `crates/cli/src/transcript/bring.rs`, `fetch_and_keep` and the `!is_kept || is_scrubbed` condition in `bring_locked`. The cause is `Transport::fetch` in `crates/host/src/transport/fetch.rs`: it answers `Whole` when the store has the commit of the look, even if it had it before and Git brought another one.
- Interleaving (one lock, no kill, only honest clones):
  1. B already has the session at commit W, as a kept ref of `origin` or as its own older ref.
  2. A captures more. The remote's ledger has the new entry and its session ref is still W. (Set by hand with `update-ref`; taken to be the state between A's two pushes; the push order in `sync` was not checked.)
  3. B runs `transcript <s> --fetch`. The look sees W.
  4. A's session ref moves to N.
  5. B fetches by name, and Git brings N. The store has W, so the answer is `Whole`. W is judged and passes, and the result is `Kept`.
- Output: status 2, `origin: has only an older state.` N's commit, trees and blobs are in B's store with no ref (`git fsck --unreachable` lists 6 objects). It happened at both lock requests, with W as a kept ref and with W as B's own ref.
- Against: the packet, "After the model of sharing", point 3 ("start again, do not judge it by the old look"), and §5.5 (what is not kept is removed before the command ends).
- Reasoned, not run: a tampered N would stay in the same way. A later purge would remove it, because its `gc` removes everything without a ref.
- Why no test sees it: `a_ref_that_moves_after_the_look_is_looked_at_again` starts from a clone that does not have W. In `steps.rs`, A's whole `sync` runs at one point, so ledger and ref move together.

**2. MEDIUM against the rule of the audit's brief, run. `error` carries Git's raw stderr and the remote's URL. No credential got through.**
- Where: `bring.rs`, `failed()` and `of_transport()`.
- Seen on stderr and in `--json` `error`: `Git: fatal: unable to access 'http://127.0.0.1:9/group/secret-project.git/': Failed to connect ...`, and for a file remote its path.
- Credentials: with `someuser:hunter22@` the words are held back whole. With `glpat-...@` the token is stripped.
- Compared with `fetch`: it keeps Git's words out of its error sentence and prints them as `Git:` lines on stdout.
- Specification: §5.5 allows Git's words once credentials are stripped, so this breaks the rule of the brief and not the text.
- Read: the words of a failed session fetch are not shortened. Those that come through `receive` are (`cut_words`). A remote's own `remote:` lines can hold anything.

**3. MEDIUM-LOW, run. A small hostile tree ends the whole command, and the next remote is not asked.**
- Case: `beta` has a session tree of 23 nested levels that share subtrees, so its listing is endless. `origin` has the honest transcript.
- Output: status 2 after 1.5 s: `"git" wrote more than 268435456 bytes and was stopped. Run 'gitregister doctor' to check the register.` There is no `beta: refused (over a limit)`, and the transcript was not printed. The objects were removed.
- Cause: `refusal_of` in `bring.rs` does not know `StoreError::Host(HostError::OutputTooLarge)`, so it counts as a fault of this clone. `receive.rs` (`of_ledger`) already treats the same error as the remote's fault.

**4. MEDIUM-LOW, needs a decision, run. On a file system without locks, a transcript survives a purge that has ended.**
- Interleaving: `--fetch` asks for the tombstone and finds none. A purge in the same clone runs whole. `--fetch` fetches and is killed right after.
- Afterwards the transcript is in the store. The purge's file names only the remote, without `here`.
  - `sync` ends with status 0, removes the file and leaves the transcript.
  - `fetch` and `repair` end with status 0 and leave it.
  - `transcript --fetch` says "was purged" and leaves it.
  - Only `purge` again removes it.
- Scope: a purge was tried before every host call, with and without a kill. This was the only point that left anything.
- Not in this copy: D89 and D90. By reading, D89's `here` would not help, because at the moment of the purge nothing is unreached yet. §5.5 promises this order only "in the hold of the lock".

**5. LOW, run. "The next `--fetch` of that session removes them" is not always true** (report, decision 1; packet, "After round 1", point 1).
- The removal runs only inside the hold of the lock. When the remote answers `no such ref`, the command returns before that.
- After a kill with a scrubbed snapshot, the text stayed through `transcript --fetch`, `fetch`, `sync` and `transcript`, and `status` showed nothing.
- The gap belongs to M4-4b, but the sentence should be corrected. Until then nothing reliably cleans up.

**6. LOW, run. Two tests carry less than `verification/models/README.md` says.**
- `an_honest_transcript_is_neither_refused_nor_sent_on` stays green when the command refuses at the first look. `an_entry_that_comes_between_two_looks_is_seen` and `a_snapshot_without_an_entry_is_refused_after_a_second_look` catch that.
- `a_purge_after_a_fetch_that_was_killed_leaves_nothing` can go red: at `purged.rs:152`, when the purge's `gc` is taken out, and also with `--prune=1.day.ago`. So it tests the purge's removal routine and not the order in `bring.rs`. For that order only `a_purge_between_the_look_and_the_fetch_holds` counts.

## The questions of the brief
1. **Order in the hold:** right on every path with locks. Each try takes the lock, reads the ledger head again, asks for the tombstone, and only then fetches. All remotes and all repeats go through `bring_locked`. Git holds the lock too, so a killed gitregister does not free it while `git fetch` runs. The exception that `real.rs` documents remains: if `git fetch` itself is killed, `index-pack` can write for a moment without the lock.
2. **A tree that fails:** no ref, objects gone and no content in the message, for all seven words of the list. When the removal fails the command says "may still be in the store" and ends with 2. Exceptions: findings 1 and 3.
3. **Messages:** finding 2.
4. **Not sent on:** `sync` selects from this clone's own session refs only. Read: `sync --restore <remote>` can put a kept ref back to that same remote, which D78 point 9 allows. Nothing purged came back with locks.
5. **Second look:** yes, a real second `ls-remote`. The test counts 2 looks and 1 fetch.
6. **`older`:** right in `show`, `sessions`, `status`, `transcript` and the viewer page, and `status` counts as the report says. For a large ledger the Git calls are the same in number, and no record is opened. Read: `show` and `sessions` run one more `for-each-ref` when a transcript is missing, and `status` on a ledger that it opens reads more when an own ref lacks the current state.
7. **Scope:** nothing beyond the report. No new `allow`, dependency, configuration key or command. The changed expectations are the ones it lists; none is weakened. FORMATS §8 still needs `older`, `olderSnapshot`, `sessionsWithOlderTranscript`, `current` and `snapshot`.

## Breaks
Ten breaks, all red, each file restored with the same SHA-256.

| # | Break | Red |
|---|---|---|
| 0 | No question for the tombstone | `a_purge_between_the_look_and_the_fetch_holds` |
| 1 | Fetch before the question | the same |
| 2 | Refused at the first look | 2 |
| 3 | `sync` also reads kept refs | 8, among them `a_fetched_transcript_is_not_sent_on` |
| 4, 5 | The purge's `gc` removed; or prunes only old objects | the killed-fetch test, each time |
| 6 | No removal after a refusal | 10 |
| 7 | `older` although the current state is here | 2 (`demand`) |
| 8 | Lists read the own ref only | 4 |
| 9 | `status` ignores kept refs | 2 |

## State of the copy
The probe is removed. The staged diff is byte for byte `m45a-r1.patch`, and there are no unstaged changes. On the restored tree `transcript::` (51) and `counting::` (11) pass. Nothing the auditor started still runs. No hook refused a command. The only network use was refused connections to 127.0.0.1.

Probes, outputs and the break script are in `.work/_scratch/audit-m45a/`: `probe.diff`, `moved.txt`, `probe_words.txt`, `probe_bomb.txt`, `probe_without_locks.txt`, `probe_without_locks_later.txt`, `probe_scrubbed_left.txt`, `breaks.py`, `breaks.txt`.

## Not verified
- The gate, the whole suite, Linux, `nix build`, the end-to-end tests and the implementer's hand trial.
- TLC on the models.
- The purge with D89 and D90 joined.
- `index-pack` outliving a killed `git fetch`.
- A real network remote.
- `--fetch` while an earlier purge or scrub file is still open.

## The auditor's questions
1. Finding 2: should `error` drop Git's words, as `fetch` does, or does the §5.5 rule for stripped words apply here too?
2. Finding 4: does `--fetch` without locks need a rule in §5.5, for example `here` written before the fetch or a refusal to fetch?
