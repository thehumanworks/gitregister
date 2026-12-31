MODEL: Scan
PACKET: M3-7b-scan (its section "Model")
STATUS: done
REQS: REQ-CAPTURE-007, REQ-CAPTURE-009, REQ-LINK-007, REQ-LINK-008, REQ-LINK-009, REQ-PRIV-002, REQ-PRIV-004, REQ-VER-007

## Answers

Decisions 3 and 4 have to change. Decision 2 holds with additions. Decisions 5 and 6 hold, and one word of 6 has to be made exact. With the rules in this table every promise of the model holds. With decisions 2 to 6 as the packet has them, five promises fail (`CapturedMeansTold`, `NoNewsIsHidden`, `WhatIsThereIsFound`, `AmendedKeepsItsSession`, `ASecondScanWritesNothing`), in 12 of 17 scenarios.

| Decision | Verdict | Exact rule |
|---|---|---|
| 2, reads without the lock and captures in rounds | holds, with additions | (a) Between two holds the scan leaves `lock` alone for at least 100 ms, twice the time after which a waiting drain asks again. (b) After its last capture and before the commits it drains once more, as a reader does. (c) What it read without the lock says only where to look. Each hold asks anew for `state/paused`, the tombstones, `tried`, the queue and the ledger, and the commits are decided with the sessions that the ledger has in that hold, by what is stored of them (`stored_facts` in `drain/look/facts.rs` reads that). (d) The commits are decided also when nothing was captured. They can take several holds, with the bounds of a drain's round; the pairs come last. |
| 3, what a capture leaves in `state/` | must change | A capture is news when its snapshot is not the one that `captured/<id>` names. Then, in one hold and in this order: `state/tried` with `decided` emptied (the counts and `unreached` stay); the store; `captured/` and `facts/`, for every session, with or without a file in `state/sessions/`. When `tried` cannot be written the scan ends there with status 2, as a drain stops there. A `tried` that cannot be read, or is of a newer version, is left alone. Where there are no locks the scan writes the store and none of these files. As decided, `scan` writes no file in `state/sessions/`. |
| 4, a commit whose event waits is the drain's | must change | It is the drain's only until `state/tried` names that event, in `decided` or in `unreached`. From then on the scan decides it too, with the markers of the event. A commit of `Reflog::made` (`crates/core/src/scan/reflog.rs`) that an amend of the reflog replaced is decided although nothing reaches it. A replaced commit that is not in `made` was not made here and is not decided. The pair of every amend in `made` is handled, whatever the queue has. |
| 5, what is not written again | holds | As written. The rule of ARCHITECTURE 4.3 alone is not enough: `scan` is evidence that no hook wrote, so every commit that a hook has linked would get a second record. A void also stops the copy of a pair. |
| 6, with which sessions, `Presence::Open` | holds | "Sessions of the store" has to mean the sessions that this clone captured, which have a ref under `refs/register/sessions/`. An open session is behind while its transcript, as stored, stops before the commit. |

## What goes wrong with decisions 3 and 4 as written

The number is that of the states until a promise is broken. What follows from there is told with it.

**Decision 3, first trace** (`Family`, 9 states). An agent S has started a sub-agent T, and T runs `git commit`. A drain decides the commit while T's transcript does not show the call's output yet, so the commit waits for S. T writes on. Somebody types `scan`. T has no file in `state/sessions/`, because hooks told only of S, so the scan writes `captured/T`, and by decision 4 it leaves the commit to the drain. From here on nothing says that T is news. T ends, and `SubagentStop` writes an event for S. The drain looks at S and T, finds both as `captured/` has them, and leaves the commit alone. It is decided only when S itself has written on and has its next event. When S is killed before that, the commit has no link until its day is over.

**Decision 3, second trace** (`Waits`, 7 states). S has a state file, and a commit waits for the rest of its transcript. S's next event never comes: a hook failed, or the agent was killed. `scan` puts the transcript into the store and leaves `captured/S` as it was, so that the next event would tell. There is no next event. The commit waits until its day is over for something that the store has.

**Decision 4** (`Beside`, 13 states with every other rule in place). D is an agent with hooks, open and idle. S works in the same worktree. No hook told of S, and its marker names no session. S commits, and Git's hook writes the event. A drain knows only D, finds no link, and the commit waits for D. Somebody types `scan`. It captures S and leaves the commit alone, because its event is in the queue. The person reads "1 session, 0 links", and only a `scan` on another day finds the link. To find this session is what the command is for.

**Decision 4, the pair** (`AmendBeside`, 16 states). As before, and a person has amended the commit; the `rewrite` event waits with it. The scan finds S for the old commit and leaves the pair to the drain. No drain looks at the pair again until the old commit has left the queue. So the new commit, the only one that anybody sees, has no session after the scan.

None of these four links is lost for good: a drain decides the commit one last time when its day is over, or a later scan finds it. One case is lost for good (`AmendMark`, "Needs a decision", 3).

**Question 1, the three variants.** The scenarios in which a promise fails, with the length of the trace:

| The scan writes `captured/` and `facts/` | and tells nobody | and empties `decided` first |
|---|---|---|
| for every session | `CapturedMeansTold`: Waits, Silent, Family, Paused 7, Named, Beside 9, Late 10, Words 11. `NoNewsIsHidden`: the same scenarios, 6 to 11 | holds |
| only for one without a state file (decision 3) | `CapturedMeansTold`: Family, Named 9. `NoNewsIsHidden`: Waits, Named, Family, Paused 7, Beside 9, Late 10, Words 11 | holds |
| never | `CapturedMeansTold` holds. `NoNewsIsHidden`: as in the row above | `ASecondScanWritesNothing`: Beside, Begins, AmendBeside 18, Words 20 |

Where `CapturedMeansTold` fails, the next event of the session helps only when its transcript has grown once more. Where only `NoNewsIsHidden` fails, any next event would help, and it may never come. So it matters little for which sessions the scan writes `captured/`. What matters is that it tells the commits that wait. Once it does, "every session" is the simplest rule and saves reading the files again.

## A scan, step by step

1. Drain, as a reader does.
2. Without `lock`: read the reflogs from the bound on, and the files that the adapters name. Keep of each file its path, its session, whether it worked here, its first and last time. What Git says of the commits can be read here too.
3. In rounds of at most 64 MiB, each in one hold of `lock`: ask for the pause and the tombstones, read, redact, compare with `captured/`. When something is news: `tried` with `decided` emptied, the store, `captured/` and `facts/`. Give `lock` back and leave it alone for 100 ms.
4. Drain, as a reader does.
5. In one hold of `lock`, or in several with the bounds of a drain's round: decide the commits and write what is missing. The pairs come last, after all decisions.

A kill between any two writes, or a lock that stays busy for 10 seconds, leaves nothing that the next scan does not complete.

## The other questions

2. **A link lost, or written twice:** neither, in either order, with an open session that is still behind, and with a kill at every write. One thing can stay open after a whole scan: words alone do not count while an open session is behind ("Needs a decision", 2).
3. **A scan that was cut:** the next one completes it. That needs 2 (d), because the first can have ended right after its captures. A scan over an unchanged world writes nothing, not even in `state/`.
4. **The amend pair:** complete after a whole scan, whether the event was lost, waits or comes meanwhile. With decision 4 as written it is not (`Amend` 12, `AmendBeside` 14 and 16).
5. **Pause and purge in between** hold when each hold asks for them. When the scan trusts what it saw earlier, both are broken after 8 states.
6. **The lock.** Giving it back is not enough. A drain that waits asks every 50 ms (`LOCK_PAUSE` in `place.rs`) and gives no sign, so without the 100 ms it can meet round after round and give up after its 10 seconds (8 states). The scan itself always comes to its end, because it signs `lock.wait` as every command does.

**A simpler rule for decision 4 holds in the model too.** The scan decides every commit of `made`, whatever the queue has, with the markers of its event when one waits. Then it need not look at `tried`. The second drain has to stay: without it a second scan writes in `state/` (`Amend`, 11 states). I recommend the rule of the table all the same, because of a rebase, which the model does not have: its temporary commits wait in the queue until it has ended, and a link of their own would make them origins (5.4).

## What changed

- New: `verification/models/drain/Scan.tla` with `Scan.cfg`, `Scan.full.cfg`, `Scan.anew.cfg` and `Scan.ends.cfg`. It has 18 scenarios, 14 rules that can be switched off and 14 promises beside `TypeOK`.
- `verification/models/README.md`: 14 rows for `drain/Scan.tla`, and nothing else.
- `Drain.tla` and its configurations are untouched. A round of a drain is one step in the new model, taken over from there.
- The five files in `drain/` and this report are new to Git: the architect stages them.

## Evidence

| Configuration | Gate | What | Distinct states | Depth | Time, 2 workers |
|---|---|---|---|---|---|
| `Scan.cfg` | fast | 17 scenarios, one cut, two scans, every promise but `AScanEnds` | 268,287 | 34 | 14 s |
| `Scan.full.cfg` | full | the same with two cuts and three scans | 931,237 | 48 | 53 s |
| `Scan.anew.cfg` | full | `Anew`: from an empty register, so that every state comes about by itself | 1,420,829 | 37 | 1 min 02 s |
| `Scan.ends.cfg` | full | 17 scenarios, `AScanEnds` | 268,287 | 34 | 30 s |

Every promise bites. The header has the table with the scenarios; here is the shortest trace for each promise and each rule that it needs:

| Promise | Fails without | Scenario and states |
|---|---|---|
| `CapturedMeansTold` | `tells` | Waits 7 |
| `NoNewsIsHidden` | `tells`; `tells-first` | Paused 6; Paused 6 |
| `WhatIsThereIsFound` | `commits-always`; `drains-again`; `looked-too` | Amend 7; Amend 9; Beside 13 |
| `AmendedKeepsItsSession` | `commits-always`; `drains-again`; `looked-too`; `old-too`; `marks`; `pairs-always` | AmendMark 8; AmendMark 10; Amend 12; Amend 12; AmendMark 12; AmendBeside 16 |
| `ASecondScanWritesNothing` | `commits-always`; `captured/` that is never written | Waits 9; Beside 18 |
| `NothingIsWrittenTwice` | `adds-only` | Waits 10 |
| `NoWordsBeforeTheMaker` | `open-counts` | Words 12 |
| `AWithdrawalStands` | `heeds-voids` | Withdrawn 10 |
| `NothingIsCapturedWhilePaused` | `asks-in-hold` | Paused 8 |
| `PurgedStaysAway` | `asks-in-hold`; `by-the-store` | Purged 8; Purged 12 |
| `NoLinkWithoutItsSession` | `by-the-store` | Named 9 |
| `ADrainWaitsForOneRound` | `leaves-lock` | Rounds 8 |
| `AnEntryHasItsSnapshot` | on a copy: the ledger moves before the session ref | Late 6 |
| `AScanEnds` | on a copy: a scan that gives no sign | Paused 18, a loop |

**Without scenarios chosen by hand.** Once, on a copy: 97 worlds that begin with an empty register, 39.8 million states, 38 minutes. They have one commit and two sessions of a worktree, or a session and its sub-session. They differ in who made the commit, what the transcript has of the call, whom the marker names, who edited files of it, and whose words name a Git command. Some have an amend, a withdrawn link, a pause, a purge, the end of a session, a second write, a second scan or a second cut. They showed one thing that no scenario shows, the purge in "Needs a decision", 5. With that exception every promise holds in all of them (`AScanEnds` was not asked there).

**The gate.** In the repository: the four configurations with `scripts/qa/tla.sh one` (the table above), and `deps.sh`, `forbidden.sh`, `perimeter.sh`, `req-trace.sh`, `shell-lint.sh` and `own-repo.sh` all pass. `scripts/qa/tla.sh fast` fails there, and only because the four new configurations have no line yet. In a temporary copy with the lines below in the list, the whole fast list passes in about two and a half minutes, of which `Scan.cfg` takes 15 s. Not run: the `cargo` steps and `scripts/gate full`, because no code changed.

## The promises, and the property test that should carry each

All in `crates/cli/tests/cli/scan/steps.rs`: generated steps of agents that write, hooks, a drain, `scan`, `pause`, `purge`, with a kill at every write of a scan. The comment of a test is `// model: Scan.<promise>`. The same names are in the index.

| Promise | Property test |
|---|---|
| `CapturedMeansTold` | `what_a_scan_captures_is_told_to_the_commits_that_wait` |
| `NoNewsIsHidden` | `a_scan_that_ends_anywhere_hides_no_news` |
| `WhatIsThereIsFound` | `a_whole_scan_finds_what_the_transcripts_show` |
| `AmendedKeepsItsSession` | `an_amended_commit_keeps_its_session_after_a_scan` |
| `ASecondScanWritesNothing` | `a_second_scan_writes_nothing` |
| `NothingIsWrittenTwice` | `a_scan_and_a_drain_in_any_order_write_nothing_twice` |
| `NoWordsBeforeTheMaker` | `words_alone_do_not_count_while_an_open_session_is_behind` |
| `AWithdrawalStands` | `a_scan_leaves_a_withdrawn_link_withdrawn` |
| `NothingIsCapturedWhilePaused` | `a_pause_that_comes_during_a_scan_holds` |
| `PurgedStaysAway` | `a_session_that_is_purged_during_a_scan_stays_away` |
| `NoLinkWithoutItsSession` | `a_scan_links_only_sessions_of_the_ledger` |
| `AnEntryHasItsSnapshot` | that of `Drain.tla`, and the kills of `steps.rs` |
| `ADrainWaitsForOneRound` | `a_drain_gets_its_turn_between_two_rounds_of_a_scan` |
| `AScanEnds` | none of its own: a scan that does not end hangs the tests of `steps.rs` |

Three traces deserve a test of their own beside these, with the names of the scenarios: `family`, `waits` and `beside`. They are the ones that the packet's rules would have failed.

Two points of the packet's acceptance change with decision 4. "When the drain later drops such an event without a link, the next `scan` finds the commit" still holds, and is now the weaker one: the first scan has to find it. And the test of a commit that was fetched gets a second half: somebody amends that commit here, and still no session is linked to the fetched one.

## Lines for `verification/models.txt`

```
fast verification/models/drain/Scan.tla Scan.cfg 268000 TypeOK CapturedMeansTold NoNewsIsHidden WhatIsThereIsFound AmendedKeepsItsSession NoLinkWithoutItsSession AnEntryHasItsSnapshot ADrainWaitsForOneRound NothingIsWrittenTwice ASecondScanWritesNothing NothingIsCapturedWhilePaused PurgedStaysAway AWithdrawalStands NoWordsBeforeTheMaker
full verification/models/drain/Scan.tla Scan.full.cfg 931000 TypeOK CapturedMeansTold NoNewsIsHidden WhatIsThereIsFound AmendedKeepsItsSession NoLinkWithoutItsSession AnEntryHasItsSnapshot ADrainWaitsForOneRound NothingIsWrittenTwice ASecondScanWritesNothing NothingIsCapturedWhilePaused PurgedStaysAway AWithdrawalStands NoWordsBeforeTheMaker
full verification/models/drain/Scan.tla Scan.anew.cfg 1420000 TypeOK CapturedMeansTold NoNewsIsHidden WhatIsThereIsFound AmendedKeepsItsSession NoLinkWithoutItsSession AnEntryHasItsSnapshot ADrainWaitsForOneRound NothingIsWrittenTwice ASecondScanWritesNothing NothingIsCapturedWhilePaused PurgedStaysAway AWithdrawalStands NoWordsBeforeTheMaker
full verification/models/drain/Scan.tla Scan.ends.cfg 268000 TypeOK AScanEnds
```

A new file in `drain/` changes the cache key of that directory, so the fast lines of `Drain.tla` and `Announce.tla` run once more. (On this machine they have, and passed.)

## Sentences of ARCHITECTURE 5.10 that should change

1. In the first paragraph, instead of "It is a person's command: it drains first, holds `lock` for what it writes, and no hook ever starts it.":

> It is a person's command, and no hook ever starts it. It drains first, as a command that reads does; looks for sessions without `lock`; captures them in rounds of at most 64 MiB of transcripts; drains again; and then decides the commits. Each round is one hold of `lock`. The commits are decided in one hold, or in several with the bounds of a drain's round. Between two holds it leaves `lock` alone for at least 100 ms, because a drain that waits asks only every 50 ms and gives no sign (§5.1). What it read without `lock` says only where to look: each hold asks anew for the pause, the tombstones, the ledger, the queue and `state/tried`. A scan that is killed, that cannot write a file, or that does not get `lock` ends there, and leaves nothing that the next one does not complete.

2. A new paragraph after "Which sessions are this repository's.":

> **What it leaves in `state/`** (model `drain/Scan.tla`). A capture is news when its snapshot is not the one that `state/captured/<session id>` names. Then, in the hold that stores it, `scan` first takes all names out of `decided` in `state/tried` (the counts and `unreached` stay), so that the next drain decides once more every commit that waits; then it writes the store; then `captured/` and `facts/`, for every session, whether or not `state/sessions/` has a file of it. In a round of a drain `tried` comes after the store (§5.1). Here it comes first, because no event stays in the queue to bring the work back when a scan is killed. When `tried` cannot be written, the scan ends there. A `tried` that cannot be read or is of a newer version is left alone: every drain then decides the commits that wait. Where there are no locks `scan` writes the store and none of these files (as `import`, DECISIONS D89). `scan` never writes a file in `state/sessions/`: only what a hook or a marker said stands there.

3. In "Which commits.", instead of "Each one that is still reachable from `HEAD` or a ref is decided by the function of §5.2 with the sessions of the store, as observed by a scan: no markers, the commit's committer time, and the evidence `scan` on what it adds.":

> Each one that is still reachable from `HEAD` or a ref, or that a later entry `commit (amend)` replaced, is decided by the function of §5.2, as observed by a scan: the commit's committer time, no markers, and the evidence `scan` on what it adds. The sessions of the decision are those that this clone captured (a ref under `refs/register/sessions/`) and the ledger has, by what is stored of them. One that is open by its state file is waited for as a drain does it (§5.2, decided again). A commit whose `commit` event is still in the queue is left to the drain until `state/tried` names that event, in `decided` or in `unreached`; from then on `scan` decides it too, with the markers of the event, because a drain knows only the sessions that a hook or a marker told of.

4. There, instead of "An entry `commit (amend)` also names the commit it replaced: its pair is handled as a `rewrite` event with `amend` is (§5.4), which completes what a lost `post-rewrite` event left. A link that the ledger already has is not written again.":

> An entry `commit (amend)` also names the commit it replaced. After the decisions its pair is handled as a `rewrite` event with `amend` is (§5.4), whether or not the queue has such an event: this completes what a lost `post-rewrite` event left. A replaced commit that no entry names as made here (it was fetched, or a rebase picked it) is not decided, and only passes on the links that it has. Nothing is written for a commit and a session when the pair has a Void, when the ledger has a record of the same logical link with all of the new evidence but `scan`, or, for an `assisted` link, when the pair has an `agent` link.

5. In "Which sessions are this repository's.", after "While capture is paused `scan` captures nothing and says so.": "It still decides the commits, by what the store has."

Two sentences elsewhere follow from this. §5.2, the input of the decision: "(empty for `scan`)" becomes "(for `scan` those of the commit's event while the queue has it, otherwise none)". FORMATS 6, `tried`: "A name goes when news arrives that a round cannot use: ..." gets the addition "and `scan` takes all names out when it has captured something new (ARCHITECTURE §5.10)".

## Needs a decision

1. **Decisions 3 and 4** as above. The cost of the new rules: one small state file more in a round that captured something new, one more decision of each commit that waits, and one more drain, which has nothing to do when the queue is empty.
2. **What the output says of commits that wait.** Two kinds are open after a whole scan: a commit whose event no drain has settled (a pause, a rebase, a transcript that cannot be read), and one without an event for which words alone did not count because an open session is behind. Nobody but a later scan looks at the second kind again. Neither 5.10 nor FORMATS 8 has a number for them. I recommend one line in the text, "N commits wait for a session that is still open; scan again later", and nothing in `--json` until somebody asks.
3. **The marker of an event that waits** (rule `marks`) is the least important rule. Only `AmendMark` needs it (12 states): a script of the agent makes a commit, a person amends it before any drain has decided it, the `rewrite` event is lost, and the scan runs in the minute before the drain drops the first commit's event. Without the rule that link is lost for good. With it, it costs one argument and the change in §5.2. I recommend taking it.
4. **`--dry-run`.** "Its numbers equal those of the real run" can hold only when the queue is empty, because the real run drains and the dry run must not. The text of 5.10 should say that.
5. **Two things are no news for a commit that waits** (rules of the drain, 5.2). In both the commit is decided late, when its day is over, and a whole scan finds its link at once. The model has both as exceptions of `CapturedMeansTold` and `NoNewsIsHidden`. Each goes away with one line, checked on a copy. Both lines belong to whoever has `Drain.tla` and the purge now, not to this packet.
   - *The first event of a session.* A scan or an `import` captures a session of which no hook has told, and the scan is cut before its commits. Then the session's first event comes. Its transcript is the one that `captured/` names, so a commit that waits for another session is not decided again, though this session made it (`Begins`, 10 states). The line: the first event of a session counts as news.
   - *A purge.* A commit waits for a session that its marker names and nobody has found, or that is open and behind. Somebody purges that session. The commit goes on waiting, for nobody (7 states, no scan needed; found by the 97 worlds of "Evidence"). The line: a purge takes the names out of `decided` too.

## Not done / known gaps

- The model is small and says nothing of the code. The property tests above tie the two together; none is written yet.
- Read, not checked by the model:
  - "Sessions of the store" (decision 6), and which entries of a reflog count.
  - A scan without locks. With the lock, a scan that leaves out `tried`, `captured/` and `facts/` keeps `CapturedMeansTold` and `WhatIsThereIsFound`; what several programs at once do without it is not in the model.
  - A worktree in the middle of a rebase. By the texts it needs no rule of its own. The drain leaves the events of that worktree in the queue, `tried` does not name them, and so they are not the scan's. A commit without an event is better decided at once: after the rebase nothing reaches it, and no scan takes it any more, while a link that is there goes on with the pairs of the rebase.
- Left out, with the reasons in the header: the bound, places, `mixed`, exclusion, limits, unpacking, the output; rounds with several sessions; two scans at once; several amends in a row; a power cut, which can keep `captured/` and lose `tried`, as after a drain.
- The packet's point about `rebase -i` with two fixups and a `reset` is not in the model. By the rules of 5.10 the scan cannot find that commit, since its entry of the reflog begins with `rebase`.
- Tried on copies and without effect on any promise: leaving out the first drain, reading the reflogs in the hold of the commits, and a hold for each commit. The first drain stays, because an event can say that a session also worked outside this repository, and then the session must not be shared.

## Out-of-scope observations

- `import` hides news today. `crates/cli/src/import.rs` writes `state/captured/<id>` and does not touch `state/tried`. That is the first row of the table above: a commit that waits for a session whose transcript somebody imports is not decided with it before its day is over. The rule for `scan` would do here too. Read in the code, not run.

GATE-BLOCKED: `scripts/qa/tla.sh fast` refuses the four new configurations until `verification/models.txt` has their lines (above), which only the architect may add. Until then `scripts/gate fast` is red in this checkout for everybody.
