# Audit: M5-10a part C (`forge comment`, points 21 to 26)

2026-12-27, the `spec-auditor` agent (read-only; saved by the architect as received). Copy: `.work/accept-m510a`; probes and logs: `.work/_scratch/audit-m510b/`.

VERDICT: **FIX** (narrow: finding 1 is new in part C, finding 2 is a gap in point 24, finding 3 is missing tests)

Part C makes none of the parts waiting for part D worse. `q1.py` (findings 1, 2 and 6a) behaves exactly as with part B. See finding 5 for one wording effect.

| Point | Met | Tested | Evidence |
|---|---|---|---|
| 21, every comment that stays | yes | yes; the "2 of them show" form is not | `c2.log`; breaks 1 to 6 |
| 22, the true words | as asked; finding 5 | yes | Probe D; break 7: 3 e2e tests red |
| 23, two stay after `created` | yes | yes: the old survivor is caught | Break 8: `two_stay_after_the_run_created_one` red |
| 24, counts only when it goes | mostly; findings 1, 2, 4 | core yes, shell in part (finding 3) | Probe J is now 2 and 2; `g2.log`; breaks 9 to 16 |
| 25, `HeadTooLarge` | yes | yes, for both ways | Breaks 17, 18 |
| 26, row 47's excuse | yes | yes | Question 4 |

The part B probes for findings 3, 4 and 6b behave now. Finding 5 is caught by break 8. Finding 6c is checked by the host test, not by hand.

## Findings, most severe first

**1. A state file of any remote that cannot be read now stops `forge comment`. Reproduced; new in part C.**
- **Where:** `crates/cli/src/forge/comment/shared.rs:29` and `:32` pass the error on, and `crates/cli/src/forge/comment.rs:263` ends the run with it.
- **Reproduction** (`g2.py`, `g3.py`): the comment goes to `origin`. A second remote `up` has a ledger copy, and a session is private. `chmod 000` on `state/remotes/up/consent`, or on its directory.
- **Result:** "Cannot read ... permission denied", and no comment. With the part B binary the same state gives a comment (checked for the consent file).
- `sync` sends nothing to `up` in this state, so the answer to "would it send" is no.

**2. `shared.rs` says yes where `sync` refuses, when `register.<remote>.commits` names a remote that cannot be used. Reproduced.**
- **Reproduction:** `share up ledger --commits upstream`, sync, `private`, `unlink`, then `git remote remove upstream` (or `remote.upstream.vcs=ext`).
- **Result:** the withdrawal counts (2 becomes 3). `sync up` ends with `unfit`: "the branches of 'upstream' say which commits are published, and they could not be read".
- Both cases can be told from the configuration, without the network.
- A damaged `trusted` file gives the same mismatch: `sync` says "not tried" and the comment counts 3.

**3. Four conditions in `shared.rs` have no test, and neither has one printed form.** The conditions work by hand (question 3), but taking each out leaves e2e `forge_comment` green:
- an invalid level (break 12)
- an invalid `commits` (break 13)
- a symbolic link (break 14)
- two push URLs (break 15)
- the form "2 of them show ... those comments ... them" (`crates/cli/src/forge/comment/page.rs:103`, break 5)

The implementer names the first four; the fifth is not in the report.

**4. Until M4-7 is built, `sync` never sends the withdrawal of a private session, but the comment counts it. Reproduced.**
- A real `sync` to a local bare remote after `private` and `unlink` sent 0 voids and listed the void as held, `private`. The comment counts 3 records and the remote has 2.
- The comment follows §5.5 as written. `crates/core/src/sync/select.rs` (`may_go`) has the old rule, and M4-7 changes it. This is not a fault of part C, but until then this number is one too high.

**5. Low: "a remote has it, or another clone wrote it" can still be untrue. Reproduced.**
- It happens in finding 1 of part B, when the session also has a link to a commit that is still in the request (`c2.py`, part g). This clone wrote the line and no remote has it.
- The way out that the sentence gives is right all the same. Part D should remove the case.

## The seven questions

**1.** See the table.

**2. The counts are right in every arrangement I made** (`c2.log`), but for the newer-format case below:

| Arrangement | Says |
|---|---|
| the first shows it, the newer second does not (both forges, also dry) | "One of them" |
| only the newer second shows it | "One of them" |
| both show it | "2 of them" |
| three stay, two show it | "2 of them" |
| three stay, the first has no hidden line, one shows it | "One of them" |
| the first is replaced, the second shows it | "One of them", after "Another one has a newer text" |
| an older second one shows it and is deleted | nothing, rightly |
| the run created one | the two cli tests |

- **Too low in one case:** a comment of a newer format is not read. If it shows the link too, "One of them" stands where two do; if it is alone, nothing is said.
- **Disclosure:** I found no form that tells more about the session than the comment shows. The sentence goes to whoever runs the command, not to the page.
- **Usability:** with two or more comments, neither the text nor `--json` says which one to delete.

**3. The gate and `shared.rs`, state by state.** I ran 30 states against `sync up --dry-run`.
- **Same answer (22):**
  - Yes in both: shared; a level lower than agreed; a working remote for commits.
  - No in both: level `none`, unset, invalid or higher than agreed; `commits` invalid, empty or changed; the consent, the remote's directory or another state file as a link; two push URLs, also the same one twice; two fetch URLs; a mirror; a `vcs` helper; `insteadOf`; a damaged or missing consent; a removed remote; a remote renamed in other letters.
- **`sync` refuses and `shared.rs` says yes (4):** the remote for commits removed; the same refused; the same not answering (needs the network, so it cannot be known here); `trusted` damaged.
- **The reverse:** none found.
- **The command ends with an error (3):** the consent file unreadable; its directory unreadable; `state/remotes` itself a link, where `sync` refuses as a whole too.
- That makes 29; the last is `commits` naming another remote than agreed, also no in both.
- The three conditions that the implementer names all behave like `sync`.

**4. The excuse is not wider than it must be, as far as I can tell.** Without it the test fails at seed 4. Two narrower versions of mine fail as well (seeds 45 and 4). It is now narrower than the model, which clears all of `best`.

The tests still bite: of 24 breaks, 19 are caught and 5 stay green (finding 3).
- All 13 breaks of the core rules are caught.
- `a_clone_that_holds_back_counts_as_another_does` goes red for all three wrong counts.
- The model's properties go red for all six broken decision rules (19 to 24).
- Breaks 1 to 4, about the new count, are caught by named tests only.

**5. I found nothing else switched off, narrowed or excused.** With `loses` on in the two worlds with a held session, the 21 properties still pass at 4,000 cases, as the report says. So part D does need a start of its own. The changed expectations follow points 21, 22, 24 and 25.

**6. Scope: clean.** No new command, flag, key, format or dependency, and every file is within the packet's lists (`scripts/remote` is the architect's). The two sentence forms for several comments are the implementer's own and are named in the report.

**7. The note is true.** `crates/core/src/forge/keeping.rs:301` lets `left` win over `created`, and `the_comment_that_the_run_created_shows_a_link_of_a_held_session` pins it.
- It is not against FORMATS §8: "a comment there has another text ..." fits, and `found` is the comment that was left.
- §5.11 does not speak of the case.
- The run did write to the page, though, and neither the text nor `--json` says so. I would add a sentence to §5.11 and to the output.

## What I ran
- **Filtered tests** in my copy, all passed: core `forge_comment` 36 and properties 21, host `forge` 15, render `comment` 8, cli `forge` 3, e2e `forge` 28 and `forge_comment` 34.
- **In the audited tree:** `forbidden`, `perimeter`, `deps` and `req-trace` exit 0. The added lines have no new `allow`, `ignore` or `unsafe`.
- `sync` went only to local bare repositories, and no forge was contacted.
- One break of mine (6) did not compile at first. I corrected it, and it is caught.

## Not verified
- The gate, the whole suite, Linux, TLC, the 200,000-case run and a real forge.
- A tombstone's way to a remote through a real `sync`; I tried only the withdrawal.

The audited tree has no unstaged change, and its staged diff has the same checksum as when I began. My copy equalled it after the breaks, its `target` is removed, and nothing I started still runs.

## The architect's answers (2026-12-27)
- Finding 1: a remote whose state cannot be read gets nothing from `sync`, so the answer is no and the command goes on (packet point 27).
- Finding 2: one function for `sync`'s gate and for this question, for everything that can be told without the network: `crates/cli/src/sync/gate.rs` goes on the file list, `sync` behaves as before (point 28). A remote for commits that does not answer cannot be known without the network: accepted, in the known gaps.
- Finding 3: the five tests (point 29).
- Finding 4: known; M4-7 follows the purge and M4-8. Until then the number in the comment can be one too high; it is in the known gaps of the landing.
- Finding 5: part D.
- Question 2: the sentence names the comments by their IDs, and `--json` has them (FORMATS §8 `showingHeld`; point 30); a comment of a newer format that stays is said not to have been read (point 31).
- Question 7: the output says that this run created the comment that was left (FORMATS §8 `found.isOfThisRun`; point 32).
