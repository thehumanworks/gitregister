MODEL: purge
STATUS: done
REQS: REQ-VER-007. The promises come from REQ-PRIV-002, REQ-PRIV-003, REQ-STORE-007, REQ-SYNC-006 and REQ-SYNC-007.

## Round 3 (2026-12-27)

The delivered model is the text of D75, and all eleven configurations pass. Your decisions 1 and 2 are in it, `Exempt` is only the kill, and decision 1 has a promise of its own, `KnownThereIsSaid`. One new fault came out, in `scrub`: it brings back into the store what it has just removed. That needs your decision before M4-4b is built. Round 4 of M4-4a is not touched by it.

### Needs a decision

**1. A scrub brings the old snapshot back into the store (trace of 14 states, no kill).** §5.6 removes the old snapshot here and then goes to the remotes. The session ref there has to be rewritten, and for that §5.5 step 7 fetches it. A clone that shared the session itself has to fetch it too: the removal took that commit away, and a ref is replaced only when the store holds its old value (§5.5, Transport). So the fetch puts the old snapshot, with the secret in it, into the store again. Nothing removes it afterwards, and `scrub` says that it is finished.

- *The trace.* A clone captured a session and shared it. `scrub` writes the file, the new snapshot and the tombstone, and removes the old objects (state 8). It publishes the tombstone (10), fetches the remote's ref (12), rewrites it (13), and the file goes (14).
- *The code that M4-4b will call does this,* as I read it in `/Users/tomas/experiments/gitregister/.work/m44a`: `bring_locked` (`crates/cli/src/sync/there.rs`) fetches the whole commit when no ref of the store names it. `may_keep` then refuses the ref, and the objects stay: the store's removal runs after a merge and for a late purge, not after this fetch. The drain's packing keeps such objects for two weeks (§5.1).
- *It happens without a `scrub` too.* The scrub is finished and its file is gone. A clone that has not learned of it sends the old snapshot again, and the next `sync` here fetches it to rewrite the ref (trace of 21, no kill). A receiving clone whose `sync` rewrites the ref is in the same place; that one I only read, because clone B sends nothing in `Scrub.tla`. `transcript --fetch` (M4-5a) removes the objects of a tree that it refuses before it ends, so there only a kill in between leaves them.

*Change, for §5.6 "Scrub" and §5.5 step 7:* "Whoever fetches the session ref of a remote for a session with a scrubbed snapshot writes `here` into the session's file first, in the same hold of the lock (a new file when there is none), and does the removal here once more after the push." *Cost:* one write of the file and one removal more, only where such a ref has to be fetched. With it every promise holds (18,970 states), and `FinishedHereIsGoneHere` holds with the late sender too (35,362 states). I recommend it. Two other ways are worse. With the removal behind the remotes there is one removal less, but a slow remote keeps the secret here for as long, and the later `sync` needs the rule all the same. Deleting the ref unseen, as for a purge, loses a snapshot that only the remote has.

The delivered `Scrub.tla` already has this rule, and its header says that it is more than the text.

**2. Does D75, 4 hold for a scrub?** It says "purged here". §5.6 says that what it has for a clone that a tombstone reaches "holds for a scrub too", which can be read both ways. The case: a remote had nothing when the session was scrubbed, and a clone that had not learned of it shares the old snapshot there. With a consent for that remote the next `sync` publishes the tombstone, because it is a record to send (§5.5, step 5). Without one, nobody says that the old text is there. I recommend yes, in one clause: "and so does a merge that brings the entry of a snapshot which is scrubbed here". `Scrub.tla` leaves the case out.

### Where your words still say something else

| Where | What it says | What the model has |
|---|---|---|
| §5.5, step 6 | "merge the pushed commit into the local ledger […], as step 4 does" | This merge needs the file for records that come back as well. A `sync` publishes the records of a session on a remote that had nothing, and the clone purges meanwhile. The purge finds no remote; then the merge lets the clone know of records that no file names (trace of 12, no kill). I would add: "with the file of §5.6 first" |
| §5.6, "a merge that brings records of a session which is purged here" | leaves open what they are new to | New to the store's copy of that remote's ledger. To the local ledger they are not new, because the purging clone has them. I would write: "that brings records which the store's copy of that remote's ledger did not have" |
| §5.5, step 4 | "A purge tombstone among the new records gets its file before any ref moves" | So does the file for records that come back. Once the copy has moved they are not new any more, and a kill in between loses the file for good (trace of 14, one kill). Also, a comma too many before "(§5.6)" |
| §5.6, the second of the two things that stay open | "or when the purging clone next merges that remote's ledger" | True only where the remote has no tombstone. Where it has one, which is the usual case, that merge brings nothing and says nothing (trace of 20). There only a `sync` of the purging clone with a consent finds the late push, as your paragraph "Why a later sync cannot undo either" says. I would write: "or when a `sync` of the purging clone with a consent there next looks, or, where the remote has no tombstone, when that clone next merges its ledger" |
| §5.6, "Two things stay open, and `docs/guide` says them" | two | D70 lists two more, which the model leaves out: a push that a server applies after the connection was cut (now: after the sender has asked), and a lost ledger that a clone restores which has not learned of the purge. The guide should have all four |
| FORMATS §6 | a remote leaves the array "when it is done, has nothing of the session, or is given up, and only when its `noted` is what the purge read before the look" | Giving up has no look and compares nothing. The condition belongs to the first two only |

Otherwise §5.5, §5.6 and FORMATS §6 say what the model has. I checked two of your choices again. Keeping "the store's copy has not moved" was right: with D75, 4 it catches records that come back while the remote is still in the file (trace of 23 without it, one kill). And the stamp has to be read *before* the look, as you wrote (trace of 20 otherwise).

### What changed

All in `/Users/tomas/experiments/gitregister/.work/model-purge`, nothing committed.

- `Purge.tla`: `ComesBack` is D75, 4, for the merge of step 4 and for that of step 6. `Unanswered` is a push without an answer, which landed or not; its sender goes on to `Keep` and asks. `Exempt` is only a sender that was killed after its push.
- `KnownThereIsSaid`, new: a remote whose ledger this clone knows to have records of a session that is purged here, and no tombstone, is in the file, or was given up.
- `ALatePushIsUndone` says more than before: also a transcript that came to a remote which had nothing of the session when it was purged is deleted in the end. Without D75, 4 it fails.
- `Scrub.tla`: the sender without an answer asks there too, and the fetch of point 1 with its rule. `APurgeStaysAPurge` is stricter: only the purge itself takes the remote out of its file.
- `Purge.back.cfg`, new and fast: records that come back to a clone without a consent. The file is not staged.
- The tables in both headers are run again on this text, every row: 49 for a purge, 14 for a scrub.
- `verification/models/README.md` is that of dev at `83137c0` with my rows changed. They name the tests of round 4 that are there now. The headers say 2cfe32c for the specification, which has not changed since.
- `docs/plan/reports/MODEL-purge.md`: this round first, rounds 2 and 1 unchanged below it.

Three trials that are not in the delivered model:

- *D75, 5.* A sender that finds a file which it cannot write deletes at once. Every promise holds (973,973 and 358,507 states).
- *Records that come back do not need `here`.* Nothing of the session comes into the clone, so the file could name the remote alone and save a removal (167,195 and 226,372 states, no error). I would leave it: the text then has one kind of file less to explain.
- *Three programs in one clone with a mishap*, too large for a gate: 10,151,602 states, no error.

### Evidence

Each configuration was run on the installed files with `scripts/qa/tla.sh one`, one TLC at a time with two workers, at a load of 29 to 107.

| Configuration | What it has | States | Depth | TLC took |
|---|---|---|---|---|
| `Purge.cfg` (fast) | one program in each clone, one remote, `purge` in both, one mishap | 240,787 | 57 | 28 s |
| `Purge.pair.cfg` (fast) | two programs in one clone, one mishap | 88,167 | 46 | 4 s |
| `Purge.here.cfg` (fast) | one clone, everything that it can have of the session at the start, two mishaps | 18,904 | 40 | 2 s |
| `Purge.back.cfg` (fast) | records that come back to a clone without a consent, one mishap | 14,478 | 46 | 2 s |
| `Scrub.cfg` (fast) | a scrub, a purge of the same session, two mishaps | 18,970 | 35 | 5 s |
| `Purge.remotes.cfg` (full) | a second remote that only B uses, `purge` in both | 1,233,149 | 68 | 1 min 38 s |
| `Purge.senders.cfg` (full) | three programs at work in one clone, no mishap | 1,397,228 | 54 | 1 min 54 s |
| `Purge.starts.cfg` (full) | every start of A, six of B, capture in both, two mishaps | 4,305,993 | 71 | 1 min 57 s |
| `Purge.full.cfg` (full) | two programs in A and one in B; `purge`, readers and capture in both; one mishap | 3,654,060 | 74 | 2 min 26 s |
| `Purge.fair.cfg` (full) | the promises that need fairness, one program in each clone | 54,038 | 48 | 57 s |
| `Purge.push.cfg` (full) | the same, two programs in one clone that shares | 32,144 | 42 | 35 s |

The fast lines together took 41 s. The lines below for `verification/models.txt` take the place of those of round 2 and have to land with the model: it has fewer states now, so the old least numbers (267000 for `Purge.cfg`) would fail.

```
fast verification/models/purge/Purge.tla Purge.cfg 240000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered KnownThereIsSaid WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
fast verification/models/purge/Purge.tla Purge.pair.cfg 88100 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered KnownThereIsSaid WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
fast verification/models/purge/Purge.tla Purge.here.cfg 18900 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered KnownThereIsSaid WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
fast verification/models/purge/Purge.tla Purge.back.cfg 14400 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered KnownThereIsSaid WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
fast verification/models/purge/Scrub.tla Scrub.cfg 18900 TypeOK NeverNowhere FinishedHereIsGoneHere WhatStaysThereIsSaid APurgeStaysAPurge PurgedStaysAway
full verification/models/purge/Purge.tla Purge.remotes.cfg 1230000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered KnownThereIsSaid WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
full verification/models/purge/Purge.tla Purge.senders.cfg 1390000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered KnownThereIsSaid WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
full verification/models/purge/Purge.tla Purge.starts.cfg 4300000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered KnownThereIsSaid WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
full verification/models/purge/Purge.tla Purge.full.cfg 3650000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered KnownThereIsSaid WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
full verification/models/purge/Purge.tla Purge.fair.cfg 54000 CommandsEnd APurgeIsFinished OwedIsDone EveryCloneLearns ALatePushIsUndone
full verification/models/purge/Purge.tla Purge.push.cfg 32100 CommandsEnd APurgeIsFinished OwedIsDone ALatePushIsUndone
```

### M4-4a, as I read it at 02:17 on 2026-12-27

I ran nothing there. The code has both rules as the model has them:

- The stamp is read before the look and compared with the lock held (`remove` in `removal.rs`, `settle_locked` in `purging.rs`), and it has a property (`no_entry_is_one_that_it_was_before`).
- The rule for records that come back compares with the store's copy (`Copies::brings`). Steps 4 and 6 go through the same `merge`, so the trace of 12 should not happen.

One test is missing for that trace: in `records_that_come_back_name_their_remote` the records come from another clone, not from the clone's own `sync`. The index names it as still to write. The `model:` line of that test can now say `KnownThereIsSaid`.

### Not done / known gaps

- `scripts/gate fast` was not run: it builds with cargo, and the task forbids builds. The lines above were checked against the files by reading only.
- The model is bounded and checks the design, not the code. What it leaves out is in the two headers.

### Out-of-scope observations

- `verification/models/README.md` on dev has a line `||||||| base` (line 33), left by a merge in 2cfe32c. It cuts the table in two. My version is without it.
- One cost of D75, 4 that a user will see: a new clone that fetches two remotes, one with the tombstone and one that never got it, now has one waiting deletion for each such session, whichever it fetches first. That is right, because the records are still there without a tombstone.

Rounds 2 and 1 follow as they were delivered. Where round 3 says something else, round 3 holds; the lines for `verification/models.txt` and the rows of the index are those of round 3.

## Round 2 (2026-12-27)

### Two rules change

The delivered model is the design of D70 and D71 with two rules changed. With them every configuration passes, and way b holds with fairness too. Round 4 of M4-4a needs the first one now.

**1. Rule 5 of D70: how a purge sees that a remote's entry is still what it was.** §5.6 takes a remote out of the file "only when the remote's entry is what it was at the last look". Nothing that an entry has in FORMATS §6 is sure to change when a `sync` notes a push: a session commit has fixed bytes (FORMATS §4), so a second push of the session notes the same `ref`. The purge then takes the remote out after that push, and the transcript stays there with no file that says so. No kill is needed:

- Trace of 20 states: the store still knows the commit as this remote's, the remote has lost the ref, and a `sync` sends it again while the clone purges.
- Trace of 24 states: two `sync`s of one clone decided to send before the purge began. (The lock is not held during a look or a push, so there can be two.) The purge deletes what the first one brought, and the second one lands after that.

The code of round 4 has seen a part of this. `Purging::sent` in `/Users/tomas/experiments/gitregister/.work/m44a/crates/core/src/sync/purge.rs` flips `last` when a note would leave the entry as it is. With one sender and no kill that holds (14,787 states). It fails in two cases:

- *Two senders.* The second note flips the word back. When a sender ends right after its note, which §5.6 allows, no kill is needed (trace of 24). When a sender always goes on in the same run, as the code does, it holds without a kill (2,079,217 states) and fails with one (trace of 36): a `fetch` has looked at the first sender's entry, that entry is taken out, and the second sender puts the same entry back and is killed.
- *One sender, one kill.* The remote is given up, and a second `purge` that is killed puts it back, while the first `purge` still goes by its old look (trace of 24).

*Change:* each entry gets a stamp, a value that no entry had before. Words for FORMATS §6: "`noted`, `<time>-<pid>-<n>` as in the name of an event, new whenever the remote is put into the file and whenever a `sync` notes a push there". For §5.6: "a purge reads `noted` before its last look, and takes the remote out only when it is still the same". What is not enough: a time in whole seconds, a number that each note raises (trace of 27), the time of the last note alone (trace of 24, one kill). *Cost:* one field in each entry. The delivered model has it (`Renew`), and every promise holds.

*The other way*, checked too: the last look is made in the same hold of the lock in which the remote leaves the file. Then neither the entry nor the store's copy of the ledger has to be compared, and FORMATS stays as it is (993,338, 1,355,740 and 706,428 states, no error). But a remote that does not answer then keeps every other command of the clone waiting. I recommend the stamp.

**2. Rule 6 of D70: ask first, and ask also before the tree for a push is made.** The code of round 4 does both already; the text does not say them. Two places of §5.5:

- *The order, for M4-5a.* "A transcript that is not here" fetches the ref and then "asks the ledger for the purge tombstone again in that same hold". A kill between the two leaves the transcript in a clone that says finished (trace of 17, one kill): the purge has ended, no ref leads to the objects, and nothing looks again. The fetch in step 7 of `sync` asks first (`bring_locked` in `sync/there.rs`). The Model section of M4-5a leaves the order open and should name it.
- *A third place, in step 7 of `sync`.* The tree for a push is written into the store in a hold of the lock of its own, and no ref leads to it. A purge that ended before that has asked the store already. If this step does not ask, the objects stay in a clone that says finished (trace of 19, no kill). The code asks (`make_locked` in `sync/pushed.rs`, with the test `nothing_of_a_purged_session_is_made_for_a_push`). §5.5 and rule 6 name only a fetch and a ref.

*Change,* one sentence for both, in §5.5 step 7 and in rule 6: "Whoever writes content of a session into the store (a fetch, the tree for a push, a ref) asks for the purge tombstone first, in the hold of the lock in which it writes." *Cost:* none.

### What changed

All in `/Users/tomas/experiments/gitregister/.work/model-purge`, nothing committed.

- `verification/models/purge/Purge.tla` is the design of D70 as §5.5, §5.6 and FORMATS §6 have it at 68a82c2 (no commit up to db36e35 changes them), with the two changes above (`Renew`; `Bring` and `Make`): the seven rules; the sender that asks after its push (way b) in place of the wait for a lock; a deletion that a tombstone brought is carried on only with a consent or by a person's `purge`; no file where a clone has nothing of the session.
- The exception of way b is one definition, `Exempt`: a sender that is killed after its push landed and before it asks, in a clone that is purged. It stands in `WhatStaysThereIsSaid` and `FinishedEverywhereIsNowhere`, and is said in the header and in the README rows. `ALatePushIsUndone` holds without it.
- `NothingUnasked` is new: a clone writes to a remote only with a consent, or when a person ran `purge` for the session in that clone. `WhatStaysThereIsSaid` is stricter than in round 1: a sender that has not learned of the purge excuses a transcript only where the tombstone waits for it on that remote.
- The constant `Rules` is out, every rule is always there. To see a trace again, make the change that the table in the header names (41 lines, each with the promise that fails and the length of the trace). The ten traces of round 1 are tests now (`purge/traces.rs`, round 4).
- `Scrub.tla` has the order of D71 only, and new: a `purge` of the same session at any moment, and the promises `APurgeStaysAPurge` and `PurgedStaysAway`.
- The configurations are cut anew. `Purge.cfg` of round 1 (two programs in A, one in B) grew to 1.2 million states and took 3 min 33 s at today's load, and the fast gate stops at 180 s. `Purge.cfg` now has one program in each clone, and the new `Purge.pair.cfg` two programs in one clone. The old shape, with `purge`, readers and the agent in both clones, is `Purge.full.cfg`. (With a second program in B too, an earlier text of this round had 11,718,215 states and held. That is too large for a gate. On the delivered text I stopped it after 3,951,411 states, without an error so far.) `Purge.senders.cfg` and `Purge.push.cfg` are new as well. The three new files are not staged.
- `verification/models/README.md`: rows in the form of the `comment` model, to go below those. They name the tests of M4-4a as they are in `.work/m44a` now, and six that are still to write (one for purge, five for M4-4b).
- `docs/plan/reports/MODEL-purge.md`: this round first, the text of round 1 unchanged below it.

The lines for `verification/models.txt`, in place of those of round 1:

```
fast verification/models/purge/Purge.tla Purge.cfg 267000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
fast verification/models/purge/Purge.tla Purge.pair.cfg 96000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
fast verification/models/purge/Purge.tla Purge.here.cfg 19800 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
fast verification/models/purge/Scrub.tla Scrub.cfg 17700 TypeOK NeverNowhere FinishedHereIsGoneHere WhatStaysThereIsSaid APurgeStaysAPurge PurgedStaysAway
full verification/models/purge/Purge.tla Purge.remotes.cfg 1340000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
full verification/models/purge/Purge.tla Purge.senders.cfg 1440000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
full verification/models/purge/Purge.tla Purge.starts.cfg 5650000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
full verification/models/purge/Purge.tla Purge.full.cfg 4420000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays NothingUnasked PurgedStaysAway
full verification/models/purge/Purge.tla Purge.fair.cfg 46000 CommandsEnd APurgeIsFinished OwedIsDone EveryCloneLearns ALatePushIsUndone
full verification/models/purge/Purge.tla Purge.push.cfg 32000 CommandsEnd APurgeIsFinished OwedIsDone ALatePushIsUndone
```

### Your points

1. **Digits name a session once:** agreed, and I see no trace against it. The model has one session, so names are not in it. It needs no step that removes a file, because a file without its tombstone is always gone on from.
2. **`nothing there` counts after the tombstone is in this clone:** yes, that is the model's last look, and it asks for nothing more. Two changes show what breaks otherwise, both without a kill: `nothing there` from a look before the tombstone is in this clone (trace of 16), and `done` without the tombstone on the remote (trace of 16).
3. **A damaged file, a newer file:** neither is in the model, and the header says so. The first is not simply the net, which asks for "no file" and for a ref of the session here. So I tried it: a file is damaged at any moment, `purge` replaces it, and a tombstone that arrives and a sender write it anew, with none ordered. In one clone every promise holds (627,804 states, two mishaps). With `purge` in both clones all hold (2,460,509 states) but `OwedIsRemembered` (trace of 36): a receiving clone is killed between its file and its merge, and then that file is damaged, the only thing there that knew the remote. The other clone's file still names it. I would change nothing for that.
4. **D72:** the model never had the young pack as a reason. The two new reasons are in it: an index that cannot be made is something hidden that holds content, and a removal whose own `gc` Git refuses is one that failed. The header says so now. The new order of a capture leaves a new state after a kill, a session ref without its entry. I added it as a start for both clones, and every promise holds.

### Where the text says something else than the model

Beside the two rules above:

| Where | What it says | What the model has |
|---|---|---|
| §5.6, first paragraph | the tombstone first, no file; "retried by `purge` and `sync`" | the file first; `fetch` looks too |
| §5.6, "`purge <session>` again, and every `sync` …" | "`fetch` sends nothing and does not" | `fetch` looks, and takes the remote out when nothing is left to do; the paragraph on receiving clones says so |
| §5.6, "A purge that was cut short" and "A clone that a tombstone reaches" | "the removal here and the remotes"; "and the remotes of the file" | `purge` goes to all of them, a `sync` or `fetch` only to the remote that it is at. The code does the same |
| §5.6, "Two things stay open", the first | "while a purge of the same clone makes its last look" | *after* a purge of the same clone looked there for the last time; that purge can have ended long before |
| §5.6, the second of them, and "Why a later sync cannot undo either"; D70 "until it next fetches" | "it is put right when that clone next fetches (its file then names the remote)" | only where that remote's ledger has the tombstone. One that was `nothing there` got none: decision 1 below |
| §5.6, "Why a later sync …", last sentence | "The purging clone does not look again once its file is gone" | with a consent that stands, its next `sync` looks and deletes (§5.5, step 7) |
| §5.5, step 4 | "A purge tombstone among the new records gets its file before any ref moves" | not in a clone that has nothing of the session |
| FORMATS §6, `held` | dropped with the file, because "every remote of the session then has them" | a remote to which nothing was sent has not. §5.6 is right ("kept here whenever this run sent it to no remote"); by the words of FORMATS the transcript is lost (trace of 12) |
| FORMATS §6, `remotes` | "leaves the array when it is done or given up" | or when it is `nothing there` |
| §5.6 and FORMATS §6, `isOrdered` | nothing about an entry that is added later | ordered when an entry of the file is, or when the file has no tombstone yet and names no remote. The code of round 4 has the same rule |
| §5.6, the sender that asks afterwards | nothing about a file that is damaged or newer | not in the model. The code writes a damaged one anew. At a newer one it stops with status 2 and leaves the transcript there; I would delete the ref at once, because it is what this run sent |
| D70, point 5 | "after the tombstone is there and here" | there only for `done`, as §5.6 says now |
| §4.5, `purging/<session id>` | "remotes on which a purge or scrub is not finished" | also the removal in this clone |
| §8.5, the row `purge` | "§5.6, D65: tombstone, the `purging` list, …" | D70 and D71: the file, the removal, the remotes, a push or a fetch that crosses a purge; the order of a scrub |
| D70 and M4-4a | the file is in "FORMATS §7" | it is in §6, "Local files". My first report had that wrong too |
| M4-4a and M4-4b, Model sections | the lists of promises | also `NothingUnasked` (M4-4a), `APurgeStaysAPurge` and `PurgedStaysAway` (M4-4b) |
| M4-4a, round 4 | "The interim rule of the hour for a pack without its index stays" | D72 took the hour away, and M2-9 expects that round 4 gives the pack its index. The code does that already |

### Evidence

**Gate.** `scripts/gate fast` was not run: it builds with cargo, and this task starts no builds. I checked the lines above by reading only (every configuration has one, names the listed properties and reaches the number), because the list is not mine to change.

**The configurations,** each run on the delivered text through `scripts/qa/tla.sh one`, one at a time with two workers, at a load of 43 to 282. The time is TLC's own.

| Configuration | What it is for | Distinct states | Depth | Time |
|---|---|---|---|---|
| `Purge.cfg` | one program in each clone, one remote, `purge` in both, one mishap | 267,090 | 54 | 37 s |
| `Purge.pair.cfg` | two programs in one clone, one mishap | 96,013 | 46 | 7 s |
| `Purge.here.cfg` | one clone, everything that it can have of the session at the start, two mishaps | 19,886 | 32 | 2 s |
| `Scrub.cfg` | a scrub, a purge of the same session, two kills | 17,776 | 31 | 1 s |
| `Purge.remotes.cfg` | a second remote that only B uses, `purge` in both | 1,345,389 | 63 | 34 s |
| `Purge.senders.cfg` | three programs at work in one clone, no mishap | 1,447,626 | 54 | 49 s |
| `Purge.starts.cfg` | every start of A, six of B, capture in both, two mishaps | 5,656,251 | 65 | 3 min 25 s |
| `Purge.full.cfg` | two programs in A and one in B; `purge`, readers and capture in both; one mishap | 4,421,393 | 66 | 3 min 40 s |
| `Purge.fair.cfg` | the promises that need fairness, one program in each clone | 46,091 | 46 | 35 s |
| `Purge.push.cfg` | the same, two programs in one clone that shares | 32,020 | 42 | 23 s |

**Way b and the promises that need fairness** (your point c): checked, and they hold. `Purge.push.cfg` is the shape that matters, a sender beside a purge in one clone; it does not ask for `EveryCloneLearns`, because clone B has no program there. Two trials beside it hold too: two mishaps (194,062 states), and clone B as well (161,600 states).

**Three programs in one clone.** `Purge.senders.cfg` has no mishap, to keep it short. With one it holds too (10,640,564 states).

**That it bites:** every line of the tables in the two headers ran on the delivered text. So did every trial that this report names, but the one with two programs in each clone, which I stopped. The header of `Purge.tla` got its table after the runs above; the four `fast` configurations ran once more on the file as it is now, with the same numbers of states.

**Corrections to round 1**

- "The sender writes the commit that it pushed into `ref`, so that needs no new field" (decision 4) was wrong, already with two programs: the first rule at the top.
- The trace of 31 states for "the store's copy of its ledger has not moved since the look" was a fault of my model, which took `nothing there` for `done`. No promise of the delivered model needs that condition (without it 1,270,998 states and no error). Keep it: it costs nothing, and decision 1 needs it.

### Not done / known gaps

- The model is bounded: two clones, one session, two remotes, three programs at work, two mishaps. It checks the design and not the code, and knows the order of steps, not time.
- Open by design, as D70 says: the exception; a clone that has not learned and pushes after everybody's last look; a push that a server applies after the connection was cut; a remote whose ledger was lost and is restored by a clone that has not learned. The last two are not in the model.
- Not modelled, with the reasons in the header: damaged and newer files, a power loss that reorders writes, file systems without locks, a consent that comes or goes on the way, a third clone, a Git that a person starts in the store. One atomic push (way c) is not in the delivered model either.
- No test has two senders beside a purge. `purge/steps.rs` lets one command cross another, so it cannot find the first fault at the top. A property test of `Purging` alone can: after any sequence of `add`, `sent` and `end`, an entry is never one that it was before. The README rows name a test of the whole command too, `two_senders_and_a_purge_do_not_lose_the_remote`: two `sync`s that push the same commit while the clone purges, each killed after its note.

### Needs a decision

Beside the two rules at the top:

1. **A remote that gets the session after it was `nothing there`.** Clone A purges; R knows nothing of the session, so no tombstone goes there. Then clone B, which has not learned, shares the session on R. A `sync` of A with a consent for R puts that right. Without one, A's `fetch` merges the records of a session that is purged here, and nothing says so (trace of 17, no kill). B never learns of it from R. No promise of the delivered model covers this; the header says so. *Recommendation:* a merge that brings records of a session which is purged here, from a remote without its tombstone, writes the file for that remote as for a tombstone that arrives. That holds (308,557 states). *Cost:* one more reason to write a file, and the condition that the store's copy has not moved is then needed (without it a trace of 23).
2. **The sender asks also after a push that ended without an answer.** Then "or cut off from the remote's answer" goes from the exception of §5.6, and only a kill is left. That holds (1,262,466 states). *Cost:* one look at the ledger under the lock, which the run takes anyway for the refs that were taken. I recommend it.
3. **One `isOrdered` for the whole file.** In the model the entries of a file have the mark all or none (checked, 1,345,389 states). One key beside `here` would say the same, and would outlive the last remote while `here` is still there. Only worth it if round 4 has not settled the format.

### Out-of-scope observations

- **For round 4 of M4-4a.** In `/Users/tomas/experiments/gitregister/.work/m44a/crates/cli/src/sync/leaving.rs`, as it was at 01:17, `remove` swallows an error of `unreached()` (line 242, `Err(_) => {}`) and then drops `here`. So a purge whose question to the store failed calls itself finished, against rules 2 and 3 of D70. It may be a trial in passing: by reading, the test `others::a_look_that_fails_is_no_answer` fails on it. Please see that it is gone before round 4 is accepted.
- `scripts/qa/tla.sh` stops a `fast` run after 180 s of wall-clock time, and TLC's speed changes a lot with the load of this machine: `Purge.cfg` took 9 s once and 37 s an hour later, and its form of round 1 took 3 min 33 s. The four `fast` lines above have room. A line that takes a minute on a quiet machine can fail on a busy one.

## Round 1, as it was delivered

Where round 2 says something else, round 2 holds. The model, the configurations, the gate lines and the rows of the index are those of round 2.

**In short**

- The three rules of D65 are not enough. TLC has a trace for each of the four holes of the second audit.
- A, B and C close all four. In a clone that knows the session and is alone at work they keep every promise, also when it is killed twice. With a second clone or a second program, or when the clone meets the session in a `fetch` that is killed, they do not: a transcript stays on a remote, or comes back into a clone, while everything says finished. Five of the six traces need no crash.
- Four more rules close these: a clone that a tombstone reaches visits remotes too; a remote is done only after a last look; whoever fetches content asks for the tombstone under the lock; a merge moves the store's copy of the remote's ledger first. With all seven, every promise holds in every configuration, up to 5.6 million states. The model I leave behind is the one of these seven rules.
- For a push that is still under way when the purge looks for the last time there are three ways (decision 2). I recommend a small one for M4-4a now, and later one atomic push of transcript and ledger, which also closes the window that §5.6 accepts today.
- `scrub`, in the order of writes that §5.6 gives, can lose the redacted transcript for good after one kill (decision 6).

## What changed

In `/Users/tomas/experiments/gitregister/.work/model-purge`, nothing committed:

- `verification/models/purge/Purge.tla`: the model. The constant `Rules` names the seven rules; every configuration has all of them, and `Rules = {}` is the specification at 37f6a4b. It is there so that each trace below can be seen again. When the rules are decided it can go.
- `Purge.cfg`, `Purge.here.cfg`, `Purge.fair.cfg`, `Purge.remotes.cfg`, `Purge.starts.cfg`, `Purge.full.cfg` beside it.
- `Scrub.tla`, `Scrub.cfg`: a second, small module for the order of the writes of `scrub`. The rest of a scrub goes "as for purge".
- `verification/models/README.md`: 15 rows, each promise with the tests that carry a part of it and the property test to write.
- `docs/plan/reports/MODEL-purge.md`: this report.

The lines for `verification/models.txt`:

```
fast verification/models/purge/Purge.tla Purge.cfg 479000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays PurgedStaysAway
fast verification/models/purge/Purge.tla Purge.here.cfg 23000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays PurgedStaysAway
fast verification/models/purge/Scrub.tla Scrub.cfg 1100 TypeOK NeverNowhere FinishedHereIsGoneHere WhatStaysThereIsSaid
full verification/models/purge/Purge.tla Purge.remotes.cfg 187000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays PurgedStaysAway
full verification/models/purge/Purge.tla Purge.fair.cfg 56000 CommandsEnd APurgeIsFinished OwedIsDone EveryCloneLearns ALatePushIsUndone
full verification/models/purge/Purge.tla Purge.starts.cfg 5550000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays PurgedStaysAway
full verification/models/purge/Purge.tla Purge.full.cfg 3900000 TypeOK FinishedHereIsGoneHere FinishedEverywhereIsNowhere DoneThereIsGoneThere OwedIsRemembered WhatStaysThereIsSaid WhatIsHeldIsSaid OtherSessionStays PurgedStaysAway
```

## Evidence

**Gate.** `scripts/gate fast` was not run: it builds with cargo, and this task starts no builds. Every configuration ran through `scripts/qa/tla.sh one` on the delivered model. I checked the lines above by reading only (every configuration has one, names the listed properties and reaches the number), because the list is not mine to change.

**The configurations**, all run once more at the end on the delivered text, with two workers, on a machine with a load of 64 to 114. The time is TLC's own:

| Configuration | What it is for | Distinct states | Depth | Time |
|---|---|---|---|---|
| `Purge.cfg` | two programs in A, one in B, one remote, one mishap | 479,586 | 50 | 15 s |
| `Purge.here.cfg` | one clone that knows the session, everything it can have of it, two mishaps | 23,723 | 32 | 1 s |
| `Purge.remotes.cfg` | a second remote that only B uses | 187,623 | 46 | 7 s |
| `Purge.fair.cfg` | the promises that need fairness, also for a clone that does not know the session | 56,908 | 45 | 52 s |
| `Purge.starts.cfg` | every start of A, also without the session, and five of B; capture in both; two mishaps | 5,557,789 | 64 | 2 min 47 s |
| `Purge.full.cfg` | two programs in each clone, `purge` in both, one mishap | 3,905,775 | 53 | 2 min 40 s |
| `Scrub.cfg` | the writes of a scrub, two kills | 1,157 | 19 | under 1 s |

**Which promises each set of rules keeps.** The number is the length of the trace, the first state included: the shortest one, in the shapes of the two fast configurations. The last five promises need fairness and were checked in the shape of `Purge.fair.cfg` (23,838, 54,917 and 56,908 states). There the trace need not be the shortest, and TLC's last line, "Stuttering", is counted.

| Promise | Property | D65 as written | A, B and C | All seven |
|---|---|---|---|---|
| 1, 3 what a clone calls finished is gone there | `FinishedHereIsGoneHere` | breaks, 3 | breaks, 13 | holds |
| 1 when every clone says so, it is nowhere | `FinishedEverywhereIsNowhere` | breaks, 18 | breaks, 19 | holds |
| 1 a remote that is `done` has no transcript | `DoneThereIsGoneThere` | breaks, 13 | breaks, 16 | holds |
| 1, 2 what stays on a remote is said | `WhatStaysThereIsSaid` | breaks, 3 | breaks, 10 | holds |
| 2 nothing comes back into a clone | `PurgedStaysAway` | breaks, 5 | breaks, 6 | holds |
| 3 a remote that waits is not forgotten | `OwedIsRemembered` | breaks, 3 | breaks, 10 | holds |
| 4 what something else holds is said | `WhatIsHeldIsSaid` | breaks, 3 | holds | holds |
| 5 another session stays | `OtherSessionStays` | holds | holds | holds |
| 3 a purge that was begun is finished in its clone | `APurgeIsFinished` | breaks, 16 | holds | holds |
| 3 every remote that waits is visited | `OwedIsDone` | breaks, 8 | breaks, 17 | holds |
| 6 every clone learns and has nothing left | `EveryCloneLearns` | breaks, 23 | holds | holds |
| 2 a push that lands late is undone | `ALatePushIsUndone` | holds | holds | holds |
| a command ends | `CommandsEnd` | holds | holds | holds |

In the shape of `Purge.here.cfg` (one clone that knows the session, one program, two mishaps) A, B and C keep the first eight of these promises (23,279 states).

**D65 as written: the four holes**

1. *Something that is no ref holds an earlier commit* (8 states, no mishap). A reflog, `HEAD` or a pack that Git keeps whole holds a transcript of the session. `purge` writes the tombstone and the file, drops the refs, removes the objects. The commit of the list is gone and no ref of somebody else is there, so the file goes. The transcript is in the store. When the person later removes what held it, nothing removes it any more.
2. *A state file stays and the list is empty* (13 states, one failure). The clone has the records and a state file, no ref. The file names the remote and no commit. The state file cannot be removed. The remote gets done, the file goes with it, and the state file stays.
3. *Killed between the tombstone and the note* (3 states, one kill). The clone has only the ledger; the remote has the transcript and no consent. Tombstone, kill. No file and no ref: `fetch` and `sync` find nothing to finish, and the remote is never visited.
4. *"It was written here" is wrong* (10 states, one kill). A `fetch` has looked at R1 when a `purge` in the same clone is killed after its tombstone. The `fetch` goes on, finds the tombstone in its own ledger, and removes the session as a receiving clone does, with a file that names no remote. R1 and R2 both keep the transcript, and nothing says so. One remote is enough for this. The audit's form (the tombstone came back through one of two remotes) needs a second purge of the session in another clone; the wrong conclusion is the same.

**A, B and C: what still breaks**

1. *A push crosses the purge* (16 states, no mishap). A and B have the session, the remote only its records. A purges, removes its copy, looks at the remote and sees no session ref. B's `sync`, which merged the same ledger, pushes the transcript. A publishes the tombstone: the ledger has not moved, so it is taken. A saw no ref and deletes none. The remote is `done`, the file goes, the transcript is there.
2. *The clone's own push* (19 states, no mishap; also with a look after the tombstone). A `sync` in A has decided to push the transcript. Before the push lands, `purge` in the same clone runs to its end. Then the push lands. This is the person who pushes a commit, sees the secret, and purges while the automatic `sync` is still sending.
3. *A remote that only the receiver knows* (21 states, no mishap). B also uses S. A purges, R is `done`. B's `fetch` from R brings the tombstone, B removes its copy, and its file names no remote and goes. S keeps the transcript. With a consent for S, B's next `sync` there deletes it; without one nobody does.
4. *The same with one remote* (26 states, no mishap). B's push lands after A's last look. B learns of the purge by `fetch`, removes its copy and says finished. So does A.
5. *A fetch on demand crosses the purge* (10 states, 17 until it says finished, no mishap). `transcript --fetch` has asked the ledger and found no tombstone. `purge` runs in the same clone. The fetch then gets the lock, brings the transcript and writes its ref.
6. *A merge that was killed halfway* (10 states, one kill). A `fetch` in a clone that does not know the session is killed inside the ref transaction (D29): the local ledger has moved, the store's copy of the remote's ledger has not. The person purges. No copy has a record of the session, so the file names no remote.

**Three details of A and B that TLC asked for**

- A file without its tombstone: the remotes have to be looked up again (19 states without that, one kill). A `sync` that was at work when the purge was killed can have sent the session since.
- A remote leaves the file only when the store's copy of its ledger has not moved since the look (31 states without that, one kill).
- B has to ask for everything that no ref of gitregister reaches. A check that asks only for what this run found below the refs that it dropped is blind in the run after a kill, because the refs are gone (11 states). A check that takes a ref which gitregister does not know for one of its own fails too (8 states): that is C.

**That it bites**

| Rule left out, or change of the model | What failed | States |
|---|---|---|
| "note first" | `OwedIsRemembered` | 3 |
| "note until done" | `FinishedHereIsGoneHere` | 15 |
| "absence" | `FinishedHereIsGoneHere`, `WhatIsHeldIsSaid` | 8 |
| "receivers visit", one remote / two | `WhatStaysThereIsSaid` / `FinishedEverywhereIsNowhere` | 26 / 21 |
| "look last" | `DoneThereIsGoneThere` | 16 |
| "ask under the lock" | `PurgedStaysAway` / `FinishedHereIsGoneHere` | 10 / 17 |
| "copy first" | `OwedIsRemembered` | 10 |
| a deletion does not wait for a push of its own clone | `WhatStaysThereIsSaid` | 19 |
| an old look takes a remote out of the file | `DoneThereIsGoneThere` | 31 |
| a file without its tombstone, remotes not looked up again | `WhatStaysThereIsSaid` | 19 |
| the store is asked only by a run that had a ref to drop | `FinishedHereIsGoneHere` | 11 |
| an unknown ref counts as one of gitregister's | `FinishedHereIsGoneHere` | 8 |
| the removal takes the blob that both sessions have | `OtherSessionStays` | 7 |
| a word in the file that it does not have | `TypeOK` | 8 |
| the store's lock is held while a purge waits for a push | the deadlock check | 11 |
| no fairness for commands / `sync` / `fetch` / the person | `CommandsEnd` / `OwedIsDone` / `EveryCloneLearns` / `APurgeIsFinished` | 8 / 10 / 15 / 12 |
| the tombstone alone makes a remote `done` | `ALatePushIsUndone` | 26 |
| `Scrub`: without both rules | `NeverNowhere` / `FinishedHereIsGoneHere`, `WhatStaysThereIsSaid` | 7 / 5 |
| `Scrub`: without "new content first" / "note first" | `NeverNowhere` / `FinishedHereIsGoneHere`, `WhatStaysThereIsSaid` | 8 / 6 |
| `Scrub`: `held` is dropped though no remote took it | `NeverNowhere` | 12 |

## Answers to the questions

**What "finished" means.** In a clone: the tombstone is in its ledger, no file `purging/<session id>` is there, no command is at work. At a remote: `done` (its ledger has the tombstone and it has no ref of the session) or `nothing there`, at the moment of the last look. Everywhere: every clone says so; then no clone has the content, and no remote but one that was given up.

**With A, is there still a point after which content stays and no file says so?** Yes, the six above. With the seven rules there is none in these configurations. One window stays by design: a clone that has not learned of the purge can push after the last look, and until it learns nobody knows. When it learns, its file names the remote. If it never runs again, the transcript stays. Decision 2 can close this.

**Is a purge that was cut short in X finished only by X, and is that enough?** Only X can finish it while its tombstone has reached no remote, because nobody else knows of it. X's file says so, and for the remotes that X knows that is enough. For promise 1 it is not: a receiving clone has to carry the deletion on (traces 3 and 4). A `sync` with a consent does that already today, by the Tombstone row of §5.5. What is missing is that it is remembered and said.

**A crash between the receiver's file and its ref move.** The next `purge`, `sync` or `fetch` goes on from the file: it writes the tombstone itself, removes, and looks at the remotes. That is right because the file is written only after step 3 of §5.5 accepted the ledger. With the `at` of the tombstone that arrived it is the same record.

**Which promises need fairness.** Only "is finished by the next command" (3), "learns when it syncs" (6) and the undoing of a late push (2). They need that a started command goes on (the operating system), that somebody runs `sync` or `fetch` again in that clone (a person, or the automatic sync, which stops after a refusal), and that a person removes what else holds an object (the message names it). Everything that says "never" needs none.

**What M4-5a must respect**

1. Ask for the tombstone again under the lock, and write the ref in the same hold as the fetch. The packet asks only before the network, and §5.5 does not say that both are one hold. On a file system without locks, the ledger's old value goes into the ref transaction.
2. The same holds for every other place that brings a session ref: step 7 of `sync`, which fetches and keeps in two holds today (`add_sessions`, `keep_sessions`).
3. A refused tree's objects go before the command ends, as the packet says. A fetch that is killed before that leaves objects without a ref; rule 3 below makes the next removal take them.
4. Its acceptance 5 says "objects included at the next packing". §5.6 wants them gone before the command ends.

**What M4-4b must respect:** decision 6.

## Needs a decision

**1. D67 with seven rules.** I recommend to decide them together; each one is needed (the table above). Wording for §5.6 and §5.5:

1. *The file first.* `purge` writes `purging/<session id>` before the tombstone, with every remote that may hold something. So does a clone that a tombstone reaches, after step 3 of §5.5 and before step 4 moves a ref. `purge`, every `sync` and every `fetch` go on from a file that they find, before anything else. When the ledger has no tombstone yet, they look up again which remotes may hold something and write the tombstone with the `session` and `at` of the file. Nothing is concluded from which ledger has the tombstone. *Cost:* the order of two writes.
2. *The file stays until the removal here has ended without a failure*, also when there is no commit to name. *Cost:* a removal in each clone that a purge reaches, also in one that has no ref to drop.
3. *Absence.* After a removal without a failure the store is asked for every object that no ref of gitregister reaches, without the code repository as alternate. While there is one, the removal is not finished, whatever keeps it. A ref that gitregister neither reads nor deletes is none of its refs, also below `refs/register/`. *Cost:* one walk of the store in each command that has a purge to finish; and, as with D65 today, an object that has nothing to do with the session keeps the purge open.
4. *A clone that a tombstone reaches visits remotes too*, in place of "with no remotes to visit". Its file names every remote that may hold something, and the one that the tombstone came from. `fetch` takes a remote out when a look finds it clean, `sync` also deletes there. *Cost:* one look more at the remote after such a merge, and decision 3.
5. *A last look.* A remote leaves the file after a deletion of the ref there, or after a look that finds nothing left to do. That look comes after the tombstone is on the remote and in this clone, and after every push of this clone to it has ended; and the store's copy of the remote's ledger has not moved since. *Cost:* one `ls-remote` where no ref was seen, and a way to know that no push of this clone is under way: decision 2.
6. *Ask under the lock.* Whoever fetches content of a session, or writes a ref of it, looks for the tombstone under the lock that covers the fetch and the ref. *Cost:* none.
7. *The copy first.* A merge moves `refs/register/remotes/<remote>/ledger` before the local ledger. *Cost:* one `update-ref` more as a transaction of its own. In one transaction it depends on the order in which Git moves the refs, which it does not promise.

D65's third rule goes: with the file first, its state cannot come up, except in a store of an earlier version or after a power loss that reorders writes. It can stay as a net for these two cases, with a file that names every remote that may hold something.

*An exception that holds* (checked, up to 370,466 states): a clone needs no file for a tombstone when neither its ledger nor any copy of a remote's ledger has a record of the session, it has no ref and no file of it, and the look that brought the tombstone saw no session ref. So the first `fetch` of a new clone does not write a file for every old purge. Asking the clone's own ledger alone is not enough (20 states).

**2. A push that is under way when the purge looks for the last time.** Trace 2 needs one of these beside the last look:

| | What it does | What stays open |
|---|---|---|
| a. A lock for each remote | A push holds it from its last look at the ledger to its end, and Git inherits it (as in D31). A purge waits for it before its last look, without the store's lock. This is what the delivered model has | nothing in this clone. Costs a new lock and a wait |
| b. The sender asks after its push | `sync` takes the store's lock after a push already, to write the store's ref (`keep_sessions`). There it looks for the tombstone. If the session was purged meanwhile, it writes into the file, at this remote, what it sent, and deletes it there (in the model the next run deletes). A purge takes a remote out only when its entry is what it was at the last look | a `sync` that is killed or cut off between the landing of its push and that note, while a purge of the same clone makes its last look (`WhatStaysThereIsSaid`, 19 states, and `FinishedEverywhereIsNowhere`, 29, with one kill). Nothing else: with a kill at any other point the promises that need no fairness hold (658,818 and 1,995,968 states) |
| c. One push | Step 7 sends the transcript in one `git push --atomic` with the ledger, which moves in it (with an empty commit when there are no records to send), each ref with its expected old value. A transcript lands only when no tombstone came in between, from this clone or any other | nothing, for clones that do this. It also closes the window at the end of "Why a later sync cannot undo either", and `done` is final (410,931, 137,485 and 3,286,457 states) |

In b the comparison of the entry is needed: without it the purge takes out what the sender has just written (19 states, no mishap). In c the last look goes, and the rest stays needed: the other six rules, and the check that the copy has not moved (31 states without it).

What I know of c beside the model:

- With real Git 2.56.1 and 2.34.8 and a local bare repository as the remote, the remote took both refs or neither, also when the tombstone landed in the middle of the push. Without `--atomic` the transcript landed after it.
- It saves a connection where a new transcript goes with its entry, which by reading is the usual `sync`.
- It changes step 7 of the accepted `sync`. One refused ref refuses all, so a transcript that a remote refuses needs a second push for the ledger alone. Clones that push at the same time retry more often. The remote must take atomic pushes; I could not try GitLab or GitHub.

I recommend b for M4-4a now, and c as a packet of its own that starts in the `Sharing` model, if a trial against GitLab and GitHub works. If c is not possible, a closes what b leaves open. The variants are `Purge.tla` in `x7` (b) and `x4` (c) under `/Users/tomas/experiments/gitregister/.work/_scratch/model-purge/`; the trial with Git is `x4/atomic.sh`. When b is decided, the wait goes from the delivered model, and `WhatStaysThereIsSaid` and `FinishedEverywhereIsNowhere` get that one exception; I can do that in a second round.

**3. Who may order a deletion in a clone that only received the tombstone.** With rule 4 as it stands, whoever may push to one remote makes `sync` delete on another one, also where the user gave no consent. "This needs no consent: the user named the session" does not hold for a tombstone that arrived. I recommend: for such a remote `sync` deletes with a standing consent only. Without one it looks, leaves the remote in the file, and says that `purge <session>` deletes it there. The promises that need no fairness hold with that too (214,943 and 29,274 states).

**4. The fields of `purging` (FORMATS §7).** The least that the rules need:

| Field | |
|---|---|
| `session` | new: the session key. Before the tombstone nothing else names it; the file name is a hash |
| `at` | becomes the tombstone's `at`; for one that arrived, its `at`. A second run then writes the same record |
| `kind` | as now |
| `here` | a flag in place of the list: the removal here is not known to be finished. Absent when only remotes wait, or every `sync` and `fetch` would remove again |
| `remotes` | as now, and for each whether a person ordered the deletion here (decision 3). With way b of decision 2 the sender writes the commit that it pushed into `ref`, so that needs no new field |
| `held` | as now, for a scrub |

**5. A file that cannot be read or written.** §5.6 has to say it for the new order. I recommend: a damaged file is replaced by `purge` (the remotes are looked up again); one of a newer version stops `purge` before anything is written; when the file cannot be written, nothing is purged. The message "nothing was purged. Run the command again" is wrong once the file is there: the next `sync` purges.

**6. The order of `scrub`.** Trace (7 states, one kill): the redacted objects are in the store; the ledger commit names the new snapshot and tombstones the old one; kill. The session ref still names the old snapshot, and nothing names the new objects. The next `sync` drops the old snapshot, because it is scrubbed, and then the objects that nothing refers to, the new ones among them. Where a remote has the old transcript, the next `sync` deletes that too (12 states). Then it exists nowhere, unless the agent's own file is still there or another clone has not learned yet. One transaction for both refs does not help (D29). This order holds: the file; the session ref with the new snapshots beside the old ones; the ledger commit; the session ref without the old ones; the objects; the remotes.

§5.6 does not say these yet, and the model leaves them out:

- When the file of a scrub is written, and what a `sync` does that finds one without its tombstones. It cannot redact, so I recommend that it says "run `scrub <session>` again" and leaves the file.
- Purge and scrub share one file for each session. A purge has to take over a waiting scrub's file with its remotes. A scrub has to refuse when the file is a purge's, also before the tombstone is there.
- A scrub has to ask for the purge tombstone again under the lock in which it writes its entries. Rules 3 to 7 apply to it as to a purge; a remote is `done` when a last look finds no old snapshot in the tree.
- A scrub with a rule of this clone's configuration is undone by the next capture in the clone where the session was recorded, when that clone does not have the rule: the new snapshot has another ID, which no tombstone names. `scrub` should say so.

**7. Sentences of ARCHITECTURE that do not hold**

- §5.6, "its next sync, and the purger's, delete the ref again": only a `sync` with a consent does. `fetch` and `status` say nothing of it, and the purger's file is gone.
- §5.6, "A `sync` whose draft was removed by a purge ends as one that found the register moved ("run it again")": the code starts the overtaken try again by itself, which is better.
- §5.5 step 7 fetches a remote's session ref that differs from what was last seen, by the letter also that of a purged session. It should be deleted unseen, as the code does.
- §5.5 step 1 and §5.6 should say that the ledger and the session refs come from one answer, or the refs from a later one. When a look reads the refs first and the ledger after them, a remote is called `done` with the transcript on it (27 states without a mishap, 19 with one).

**8. The gate.** I marked the three small configurations `fast`. `Purge.fair.cfg` takes up to a minute on this machine, so it is `full`.

## Not done / known gaps

- The model is bounded: two clones, one session, two remotes, two programs at work, two mishaps. It checks the design and not the code, and knows the order of steps, not time.
- Left out, with the reasons in the header: damaged files; the order in which writes reach the disk after a power loss; a third clone; events that a hook writes after the purge.
- Left out, and a real gap: a remote whose ledger was lost. A clone that has not learned of a purge can put the session back with `sync --restore`.
- A push that the server applies after the connection was cut is covered neither by a lock nor by a sender that asks afterwards. One push covers it.
- Two programs in one clone were not checked for the promises that need fairness: there two runs without any work can take turns for ever, which is an artefact of the model.
- The ways b and c of decision 2 were not checked for the promises that need fairness.
- Not tried: the order in which Git moves the refs of one transaction; atomic pushes over ssh or https; anything on Linux.
- No property test exists yet for these promises. The rows of the index name them. Those of a purge go to `crates/cli/tests/cli/purge/steps.rs`: generated steps of two clones with a kill at every write, on the harness that `gaps.rs` and `meanwhile.rs` have. Those of a scrub go to `crates/cli/tests/cli/scrub/steps.rs`.

## Out-of-scope observations

- **The code differs from §5.6** (`crates/cli/src/sync/receive.rs`, `has_removed`, in the copy of round 3 as it was today). A clone that receives a tombstone removes the objects only when a ref went, a list is left or an earlier run was cut short. A clone with objects and no ref (after `sync --dry-run`, or a fetch that was killed) keeps the content and says finished. In the model with D65 that is a trace of 18 states without a mishap. With the seven rules the file stays and the next run removes them.
- Round 4 of M4-4a has to turn these around: the tests of `purge/cut.rs`, and `a_note_about_a_session_that_is_not_purged_deletes_nothing` in `purge/left.rs`, which says the opposite of rule 1.
- `purge` of a key that the register does not know visits no remote, also when one has the session. The message says that no record was here; it could add that no remote was asked.
- After `--give-up`, a plain `purge` of the session goes to that remote again, because the copy of its ledger still names the session. §5.6 does not say whether that is meant. I think it is right: a person orders it again.
