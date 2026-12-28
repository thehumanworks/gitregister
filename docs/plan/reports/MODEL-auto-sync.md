PACKET: M4-5b-auto-status

This is the report of the model `AutoSync` (`verification/models/sharing/AutoSync.tla`), before the packet is built.

STATUS: partial. The model, its rows and this report are complete. The gate is red until the architect adds the eight lines below, and the rules wait for a decision
REQS: REQ-SYNC-005, REQ-SYNC-008, REQ-QUERY-009, REQ-VER-007
GATE: not run. I was told to run one TLC at a time beside another agent's cargo. By reading `scripts/qa/tla.sh`: it refuses a configuration that `models.txt` does not list.

The lead reran the eight configurations (same state counts) and one counterexample (`Way = "marker"` fails), and ran the eight lines below, all marked `fast` for the trial, through `scripts/qa/tla.sh fast` on a copy of the tree: all pass. The full gate was not run with these files. One thing to settle for rule 1 before it is built: the trial for `pusher` read `/proc`, so macOS needs another way to ask for the ancestors (the packet allows `ps`), and that was not tried.

## The answer

**Both ways that the packet names for rule 11 lose a push. A third one keeps every promise: a run that has finished with a remote reads the markers there once more, and begins again when a push is over that it did not know of.**

The simpler way, in which the marker waits for the next automatic sync, fails while every program ends well (16 states):

1. Push 1 lands. Its automatic sync A reads the markers, looks at the remote and selects.
2. Push 2 lands. Its commits were linked before, so no ledger moves.
3. A asks the key. B, the automatic sync of push 2, sees that and steps back.
4. The key says yes. A sends what it selected, clears the marker of push 1 and ends.

What push 2 made shareable is not on the remote. `status` shows a push that waits and no reason, and nobody comes before the next push.

The packet's other way fails by the same steps (17 states). A marker is written when its push begins. So the marker of push 2 can be older than A's selection, although the push ended after it.

| Way | Who follows the push of a run that stepped back | What fails, and states in the trace |
|---|---|---|
| marker | the next automatic sync | `EveryPushIsFollowed` 16 |
| newer | the last look of the run that waited, for a marker newer than its selection | `EveryPushIsFollowed` 17, `EverySignatureGoes` 10 |
| last look | the same, for a push that is over now and was not when the run read the markers | `EveryPushIsFollowed` 22, `EverySignatureGoes` 10 |
| once | the run that waited, after its push, with one more round at most | `EveryPushIsFollowed` 21 |
| waits | nobody steps back: the second sync waits for the first one's answer | `EveryPushIsFollowed` 20 |
| **rounds** | **every run, after its push, as often as there is such a push** | **nothing** |

All but the last also fail `NothingWaitsWithoutAReason` (10 states, `once` 17).

**Why not the last look.** Nobody looks after it. Push 2 can end just then, and its own sync does not step back but is refused. A moment later the push of A is taken, which removes that failure, and A ends (22 states). The last look also throws away what the key has just signed and asks for it again.

**Why every run, and not only one that waited.** An automatic sync also ends because of a failure that is remembered, and a run at work can take that failure away. So the same fault is there for somebody who signs nothing (18 states).

**Why it holds.** The run takes its directory away before it reads the markers for the last time. Whoever stepped back saw the directory, so its push was over before that, and the run finds it.

**What it costs.** One more reading of the markers at the end of each run. The key is asked again when the pushes that came meanwhile bring something new; no way that follows them asks less. `waits` with the same reading at the end holds too, but keeps one process for each push for as long as the key waits.

**A second fault, beside rule 11: the drain of the sync.** Every `sync` drains first, and goes on when that drain did not come to its end, for example because the lock stayed busy for 10 seconds. It then finds no link for the commit that was just pushed, finishes, and clears its marker (8 states). A later drain records the link and nobody sends it: shown as done and not done. So such a run may clear no marker. The order counts too: the markers have to be read before the drain, not after it (11).

## The seven questions

**1. Rule 3.** `AnAutomaticSyncDoesNotAskAgain` holds with everything below, on three conditions. The text or the code of M4-3 has each of them otherwise:

- The No is written not later than the directory goes. Today the directory goes first, and a run that looks in between asks the key (13 states).
- Only a signature, or a `sync` that a person begins, takes the No away. Today any run that finishes does (17), and any run whose look finds nothing wrong (13).
- No other failure is written over it. Today the last one wins (18).

The second look at `error` belongs in the hold of `lock` that makes the directory. The packet's place, just after that hold, keeps the promise too.

**2. Rule 11.** As above: `rounds`.

**3. The promise in full** holds with the rules: `EveryPushIsFollowed`, `ShownAsDoneIsDone`, `NothingWaitsWithoutAReason`, and over time `EveryPushIsDecided`. Three cases remain that no rule for a sync closes. In the first two the push is shown as waiting and the state files do not say why, so `status` has to name the command beside every push that waits (rule 13):

- A `fetch` by hand takes away the failure behind which the push waits, and sends nothing (7 states).
- A push whose marker has no `pusher` takes longer than the fixed time. Its sync came too early.
- A commit waits for its transcript (§5.2, "Decided again"). The drain came to its end, so the marker goes. Better evidence and the newer transcript are recorded later, and no push follows them. An agent that commits and pushes in one call is such a case. `status` counts them in `notThere`, and the next push takes them. (By reading. The model does not have it.)

**4. Markers.** The rule of D78 is right, and each half of it is needed: a run that clears what is over when it finishes hides a push (8 states), and so does one that clears a push still under way (7). What it does not say yet:

- *The drain.* See the second fault above. With the wrong order, a push that ends between the drain and the look counts as seen while its commit is still in the queue. When its own sync is then killed, nobody follows it and `status` says nothing (12). A further round has to drain too (14).
- *Which process `pusher` is.* It has to be the Git that pushes. The parent of our program is the shell of the hook, which ends before anything is sent. With that one the marker goes too early (9), and the push can stay unfollowed for good (12). The nearest ancestor with the name `git` is not always right either: a hook manager that is called as `git <name>` stands nearer. I tried six shapes of a hook with Git 2.56.1. Right in all of them is the farthest ancestor that is a `git` and whose child on the way names `pre-push` in its arguments.
- *No `pusher`.* After the fixed time such a push may count as over, but its marker may not be cleared yet (9). After an hour it may.
- *A push that takes very long.* A process that syncs before its Git is gone finds nothing, and nobody follows the push (8). After the packet's ten minutes it has to end without a sync.
- *A second remote.* Everything counts for one remote only. A push is lost when a waiting run counts for all remotes (12), when a run clears the markers of all (11), when stepping back at one ends the process (11), or when a failure at one does (9).
- *A rejected push.* Its own sync finds nothing to send and clears the marker.
- *Several pushes in a row.* One further round follows all that are over by then.
- *Two automatic syncs, one waiting for the lock.* The questions and the directory are in one hold, so only one of them asks the key. One that does not get the lock in its time ends for now, and its marker stays.
- *A person's `sync`* never steps back. Others step back for it, so it does further rounds too. They have to behave as automatic ones, or two questions for one remote are open at once (16).

**5. Remembered failures.** Today both can happen. A No is lost, and the next push asks the key again (13, 17, 18 above). And a failure stays for a remote that takes everything: `sync` writes a failure of its look a second time at its very end, without the lock, after somebody else has disproved it (10 states, 11 without a kill). Neither happens when each failure goes only with the success that disproves it:

| Kind | Who writes it | Who takes it away |
|---|---|---|
| `unsigned` | the run whose key said no, over whatever is there | the run whose key has just signed |
| `refused` | the run whose push was refused, but not over `unsigned` | the run whose push of that ref was just taken |
| `invalid`, `replaced`, `missing` | the run or `fetch` whose look found it, but over none of the two above | the run or `fetch` whose steps 1 to 4 find nothing wrong |
| `incomplete` | only where nothing else is remembered | the same, as now |

A `sync` that a person typed takes any kind away when it begins, and no longer when it has finished. An unfit remote is not remembered. Each push then starts a run that looks and ends, no key is asked, the marker stays, and `doctor` says why.

**6. Without locks** nobody can tell that a run waits, so nobody steps back. Every push is still followed and shown, and no signature is thrown away. Two promises do not hold: two runs can ask the key for one remote at the same time (13 states), and one can still ask just after the key said no to the other (14). ARCHITECTURE does not say so. The proposed sentence is number 10 below.

**7. How a run learns that another one waits.** A file `remote` in `register/signing/<run>/`, with the name of the remote and nothing else. It is written in the hold of `lock` that makes the directory, after the run has the lock on the file `lock` in it. A run that was killed leaves a directory whose lock is free. That counts as nobody; if it counted, every later push would step back for a dead run (11 states). A note that the run which steps back leaves for the other one, in the place of the second reading of the markers, is not enough (20).

The order inside the hold matters for a reason that is in the code and not in the model: `probe_lock` takes the lock for a moment, and the run that is just making its directory would then find it busy. Where only a directory with `remote` in it is asked, that cannot happen, also outside of a hold.

## The rules

1. **The hook.** `pre-push` to R writes one `pushed` event for each remote whose `commits` remote is R, and then starts one process for those with `auto` (D83). `pusher` is the process ID of the Git that pushes: of the ancestors of the program, the farthest that is a `git` and whose child on the way names `pre-push` in its arguments. Where there is none the event has no `pusher`. No lock.
2. **Waiting.** The process waits until that Git is gone, or without `pusher` for the fixed time. A Git that has ended and that its parent has not collected yet is gone. If it gives up earlier, it writes its line to `log` and ends. It runs no step, and the markers stay.
3. **The markers, then the drain.** Every `sync` reads the `pushed` events of all remotes that it will do, before the drain with which it begins. It *knows* each whose push is over: `pusher` is gone, or there is no `pusher` and `at` is older than the fixed time. Of those it may *clear* later the ones with a `pusher`, and the ones without that are older than an hour. When its drain does not come to its end, it may clear none. It does not read them again before a further try, because there is no drain in between (22 states). No lock for the reading.
4. **One remote after another.** What ends the work at one remote (a failure, a remembered failure, a key that another run waits for, an end for now) ends it for that remote only.
5. **Beginning at a remote.** An automatic sync reads `error` and `auto`. With a kind other than `incomplete`, or when `auto` is no longer true, it is done there. It may also step back here already, by rule 7. A `sync` that a person typed removes `error` instead, whatever its kind. No lock.
6. **Before the key.** In the hold of `lock` in which it makes the tree, and before it makes its own directory, an automatic sync asks two things. Does another run wait for the key of this remote (rule 7)? Is there a failure in `error` of a kind other than `incomplete`? If either is so, it is done with this remote. A run that needs no key asks neither: nothing to send, no signing, or a signature that it has already (rule 9 of D99). A person's `sync` asks neither.
7. **The sign.** Every `sync` that asks a key, a person's too, puts the file `remote` into its directory as described under question 7. Another run waits for the key of R when some directory has a `remote` that names R and somebody holds its `lock`. Any other directory says nothing. That of a killed run goes with the next writer (rule 10 of D99).
8. **The answer.** In one hold of `lock` the run notes the answer, and its directory goes. If the directory cannot be removed, the run at least releases the lock in it, because that lock is the sign. After a Yes it writes the commit into the store and removes `error` if that is `unsigned`. After a No it writes `unsigned`. When it does not get the lock in its 10 seconds: after a Yes the directory goes and the signature is lost, as now; after a No it writes `error` first and removes the directory then. (After a Yes the directory may also go a little later, as long as it is gone before rule 10.)
9. **Remembered failures** are written and removed as in the table under question 5: once, by the run that failed, and always in a hold of `lock`. The removal is in the hold in which the success is noted. A refusal whose run does not get the lock is not remembered, and the next push tries once more. Written without the lock it could take the place of a No that comes in the same moment (16 states).
10. **The end at a remote.** A run that finished there (nothing is left to send, also because the remote is not shared) removes the markers that it may clear, and then reads the markers of this remote again. When one is of a push that is over and that it does not know, it begins a further round there: rule 3 with its drain, then rule 5, with five new tries and as an automatic sync, whoever typed it. It does so until there is none. A marker that it knows and may not clear is no reason. No lock.
11. **Other ends.** A run that ended otherwise, a dry run, and `fetch` leave all markers and do not look again.
12. **The log** gets one line for each remote at which an automatic sync or a further round ended, also when it stepped back.
13. **`status`** names `gitregister sync <remote>` beside every push that waits. It can say the reason where one is there: the remembered failure, a run that waits for the key (rule 7), events that wait, a push that is still under way.
14. **Without locks** the first question of rule 6 is always answered with no. The rest stays.

## What the specification says otherwise

For each: the sentence that is there, what is wrong or missing, the states of the trace, and the proposed text.

1. **§5.5 "Auto"**, rule 11 is missing (16, 17). Proposed, as a fourth difference: "An automatic sync steps back at a remote when another run of the clone waits for the key of that remote: it ends there and goes on with the next one. It asks this in the hold of `lock` in which it would make its own directory ("Signing"). The run that waits follows its push. A `sync` that has finished with a remote clears its markers and then reads the markers of that remote once more; when one is of a push that is over and that was not over when it read them before its drain, it begins again there, with a drain and five new tries, and so on until there is none. Such a round is an automatic sync, also when a person typed the command. The last look does not ask for markers: a push is no reason to throw a signature away (model `AutoSync`)."
2. **§5.5 "Auto"**, "clears only that remote's markers, those that it read before its look at the remote": the order is wrong (11), and a case is missing (8). Proposed: "those that it read before the drain with which it began (a push that ends between that drain and the look can have a commit in the queue, which the look does not find)", and at the end: "A run whose drain did not come to its end clears none." FORMATS §6 `pushed` has "before its look" too.
3. **§5.5 "Auto"**, "it does nothing when `remotes/<remote>/error` exists with a kind other than `incomplete`": the second time is missing (13). Add: "It asks this when it begins with the remote, and again in the hold of `lock` before it has a commit signed."
4. **§5.5 "Auto"**, "and one without it counts as ended after the fixed time that the automatic sync waits": wrong, it loses the marker of a longer push (9). Proposed: "One without it counts as ended after the fixed time that the automatic sync waits, but is cleared only when it is older than one hour, because nobody can tell whether its push is still under way."
5. **§5.5 "Auto"**, "That process waits until the pushing Git process is gone": what it does when it gives up is missing (8). Add: "When it stops waiting before that, it runs no step: it writes its line to `log` and leaves the marker."
6. **§5.5**, "A plain `sync` removes a remembered refusal (`remotes/<remote>/error`) before it tries, and once more when it has finished with the remote, because another run of the clone can have failed meanwhile": the second half is wrong (17). Proposed: "A `sync` that a person typed removes what is remembered (`remotes/<remote>/error`) before it tries. After that a failure is removed only by the success that disproves it, in the hold of `lock` in which that is noted: steps 1 to 4 without a fault remove `invalid`, `replaced`, `missing` and `incomplete`, a signature removes `unsigned`, and a push that was taken removes `refused` for that ref."
7. **FORMATS §6 `remote-error`**, "Removed by the next run that finishes with that remote, and by a `sync` by hand before it tries": wrong (17), and which failure stays is missing (18). Proposed: "Written once by the run that failed, in a hold of `lock`, and never over a kind that stands before its own in this order: `unsigned`, `refused`, then `invalid`, `replaced` and `missing`, then `incomplete`. Removed by the run that succeeds in what had failed (ARCHITECTURE §5.5), and by a `sync` by hand before it tries." The file then says why *a* `fetch` or `sync` did not finish, and not "the last" one.
8. **§5.5 "Signing"**, "(4) In a hold of `lock` of its own the run writes the commit into the store": the No and the directory are missing (13 for a No, 21 for a Yes). Proposed: "(4) In one hold of `lock` the run notes what came of it, and its directory goes. With a signature it writes the commit into the store and removes a remembered `unsigned`; without one it writes `unsigned`. When it does not get `lock` in its time, the signature is lost, and the person is told that a new `sync` asks again; an `unsigned` is then written without `lock`, before the directory goes."
9. **§4.5**, the directory of a run that waits, "It goes when that Git has ended": wrong (13), and the name of the remote is missing. Proposed: add "`remote` (the name of the remote, written when the run has the lock on `lock`)" to its files, and "It goes in the hold of the register's lock in which the run notes what came of the signature. A directory with `remote` whose `lock` somebody holds says that a run waits for the key of that remote."
10. **§5.5 "Auto"**, without locks: missing (13, 14). Proposed: "On a file system without locks nobody can tell that a run waits. Automatic syncs do not step back there, so two runs can ask the key for one remote at the same time, and one can still ask when the key has just said no to the other."
11. **FORMATS §6 `pushed`**, "the process ID of the Git that pushes, when the hook could learn it": right, but easily built wrong (9, 12). Add: "It is not the parent of the program that the hook runs, which is the shell of the hook and ends before the push does, but the farthest ancestor that is a `git` and whose child on the way names `pre-push` in its arguments."
12. **§5.5 "Signing"**, "So a key is asked at most five times for each remote": no longer true. Proposed: "at most five times for each remote in one round ("Auto")".
13. **§5.5 "Auto"**, "a `pushed` marker that nothing handled is shown by `status`": add "with the command that follows it, `gitregister sync <remote>`, whatever the reason: a `fetch` that took a failure away sends nothing" (7). And in FORMATS §8 `hasPushWaiting` is "the remote has a `pushed` marker". "No sync finished for the remote since" is not the same: a sync leaves the marker of a push that it saw under way.
14. **§5.5 "Auto"**, what is recorded after the sync of a push: missing (question 3, the third case). Proposed: "What a later drain records about a pushed commit (§5.2, "Decided again") goes with the next push or `sync`; `status` counts it in `notThere`."
15. **FORMATS §8 `sync`**, `published` has no value for a run that stepped back, and the log line needs one. Proposed: "`left to another` (an automatic sync only, so only in `log`: another run waits for the key of this remote and follows the push)".
16. **§4.5**, the line "`remotes/<remote>/pushed` present when a push to that remote was attempted and no sync has run since": the marker is an event (the table of §5.1, FORMATS §6). The line goes.
17. **The packet**, "Rules 3 and 11 of D99": its two ways for rule 11, and "ends" where it means "is done with this remote". Its point 2 "After the model of sharing" has "before its look".

## What the code of M4-3 does otherwise

For whoever builds the packet:

- `Action::Sync` (`crates/cli/src/lib.rs`) drains before anything of `sync` runs, and does not hand on whether that drain came to its end (`up_to_date`, `|machine, _|`). Rule 3 needs the reading before it, and that answer.
- `Store::sign` (`crates/host/src/store_io/sign.rs`) takes its directory away before it returns. It has to stay until the caller has noted the answer in its hold.
- `sync` (`crates/cli/src/sync/publish.rs`) calls `remember` at its very end without the lock, also for a failure that `receive` has written in its hold already.
- `finish` (`crates/cli/src/sync/stop.rs`) removes `error` of any kind. It is called before the first try, which is right for a person only, after each good look in `receive.rs`, and at the end of `sync`.
- `sync` removes a state file `pushed` that nobody writes. The events stay.
- `pre_push` (`crates/cli/src/hook/git.rs`) writes no `pusher`, and one event for the pushed remote only.

## A purge that signs

It is not in the model. These of its steps touch the rules. The first is a change that I checked, the others follow by reading:

1. **Its directory** must not have the file `remote`. A purge does not read the markers at its end, so a sync that stepped back for it would leave its push behind (17 states). It follows that a purge and an automatic sync can ask the key at the same time.
2. **Its No** may be written as `unsigned`, in the hold in which its directory goes. The automatic syncs then stop, as after any No.
3. **Its steps 1 to 4** at the remote may remove `invalid`, `replaced`, `missing` and `incomplete`. A push that waited behind that is then in the case of `fetch`, which rule 13 covers.
4. **Its Yes and its push** must leave `unsigned` and `refused` alone, or it has to read the markers at its end as a `sync` does.
5. **It clears no marker,** because its commit brings only tombstones.

A visit of a purge inside a `sync` may have the file `remote`, because that run reads the markers again.

## What changed

- `verification/models/sharing/AutoSync.tla` and its eight configurations: new.
- `verification/models/README.md`: nine rows, with a name for the property test of each promise.
- This report. The specification, `models.txt`, the code and the tests are as they were.

## Evidence

On the final files, two workers, beside the other agent's work, no error:

| Configuration | Gate | Distinct states | Depth | Time |
|---|---|---|---|---|
| `AutoSync.cfg`: two pushes and a sync by hand | fast | 185,261 | 35 | 9 s |
| `AutoSync.follow.cfg`: a second remote | fast | 6,050 | 27 | 1 s |
| `AutoSync.unsigned.cfg`: nobody signs | fast | 113,891 | 31 | 4 s |
| `AutoSync.unlocked.cfg`: no locks | fast | 250,590 | 42 | 10 s |
| `AutoSync.fresh.cfg`: two pushes of commits that no drain has linked yet | fast | 7,913 | 26 | 1 s |
| `AutoSync.ends.cfg`: the promises over time, one push without `pusher` | fast | 17,269 | 27 | 6 s |
| `AutoSync.three.cfg`: three pushes | full | 1,286,764 | 41 | 56 s |
| `AutoSync.full.cfg`: two pushes and two remotes | full | 1,933,753 | 47 | 71 s |

The six fast ones took 41 s together, with the start of Java.

- Once, and not for the gate: fourteen larger or other settings, up to 12,886,950 states. All promises hold. They are listed in the header of the model.
- I took 31 rules back alone, and dropped the fairness of the key. Each time a promise fails. That table, and the one of the ways, is in the header too.
- `AutoSync` is a model of its own because `Sharing` has the pushes and no key, and `Signing` the key and no push. The header says what it takes from them.
- The trial for `pusher`: a scratch repository with Git 2.56.1 on Linux, reading `/proc`. The hook ran the program, a second script, or a manager called as `git mgr`; the push came from an alias, from an alias that is a shell command; the hook stood in the configuration. Git 2.34.8 and macOS were not tried.

## Lines for `verification/models.txt`

```
fast verification/models/sharing/AutoSync.tla AutoSync.cfg 180000 TypeOK ShownAsDoneIsDone EveryPushIsFollowed NothingWaitsWithoutAReason ANoIsKept NoFailureIsStale OneAutomaticQuestion AnAutomaticSyncDoesNotAskAgain APersonIsNeverTurnedAway EverySignatureGoes
fast verification/models/sharing/AutoSync.tla AutoSync.follow.cfg 6000 TypeOK ShownAsDoneIsDone EveryPushIsFollowed NothingWaitsWithoutAReason ANoIsKept NoFailureIsStale OneAutomaticQuestion AnAutomaticSyncDoesNotAskAgain APersonIsNeverTurnedAway EverySignatureGoes
fast verification/models/sharing/AutoSync.tla AutoSync.unsigned.cfg 110000 TypeOK ShownAsDoneIsDone EveryPushIsFollowed NothingWaitsWithoutAReason ANoIsKept NoFailureIsStale APersonIsNeverTurnedAway
fast verification/models/sharing/AutoSync.tla AutoSync.unlocked.cfg 250000 TypeOK ShownAsDoneIsDone EveryPushIsFollowed NothingWaitsWithoutAReason ANoIsKept NoFailureIsStale APersonIsNeverTurnedAway EverySignatureGoes
fast verification/models/sharing/AutoSync.tla AutoSync.fresh.cfg 7900 TypeOK ShownAsDoneIsDone EveryPushIsFollowed NothingWaitsWithoutAReason ANoIsKept NoFailureIsStale OneAutomaticQuestion AnAutomaticSyncDoesNotAskAgain APersonIsNeverTurnedAway EverySignatureGoes
fast verification/models/sharing/AutoSync.tla AutoSync.ends.cfg 17000 TypeOK ShownAsDoneIsDone EveryPushIsFollowed NothingWaitsWithoutAReason ANoIsKept NoFailureIsStale OneAutomaticQuestion AnAutomaticSyncDoesNotAskAgain APersonIsNeverTurnedAway EverySignatureGoes EveryRunEnds EveryPushIsDecided
full verification/models/sharing/AutoSync.tla AutoSync.three.cfg 1200000 TypeOK ShownAsDoneIsDone EveryPushIsFollowed NothingWaitsWithoutAReason ANoIsKept NoFailureIsStale OneAutomaticQuestion AnAutomaticSyncDoesNotAskAgain APersonIsNeverTurnedAway EverySignatureGoes
full verification/models/sharing/AutoSync.tla AutoSync.full.cfg 1900000 TypeOK ShownAsDoneIsDone EveryPushIsFollowed NothingWaitsWithoutAReason ANoIsKept NoFailureIsStale OneAutomaticQuestion AnAutomaticSyncDoesNotAskAgain APersonIsNeverTurnedAway EverySignatureGoes
```

The fast gate will check the other models in `sharing/` once more, because what it remembers of a pass depends on every `.tla` file of the directory.

## Needs a decision

1. **The 14 rules,** with the sentences above. `rounds` is my proposal; `waits` with the second reading is the alternative.
2. **What is recorded after the sync of a push** (sentence 14). I took it that the next push brings it, because no hook's own work may publish (REQ-SYNC-008).
3. **The order of the kinds in `error`.** The promises need only that nothing is written over a No. The full order also keeps a refusal when a later look fails.
4. **A No to an older question.** An automatic sync waits for the key, the person types `sync`, agrees there, and then refuses the older question. The remote has everything, but `unsigned` is remembered and the automatic syncs stop until the next `sync` by hand. Rule 6 of D99 has it so, and I left it.
5. **A process ID that belongs to somebody else by now,** for example after a restart, or because the push ran in a container. The push then looks as if it were under way for as long as that program runs. This is not in the model. Proposal: a marker older than a day counts as over.
6. **How long a process waits for its Git.** After the packet's ten minutes a longer push waits for a person. To ask more seldom after that, for up to a day, would follow it.
7. **What a person sees of a further round.** Proposal: nothing. The command answers for its own round, and the further one leaves its line in `log`.

## Not done / known gaps

- Not modelled: how a run looks, merges and pushes (the two other models have it); a `fetch` by hand, but for the one trace above; `auto` switched off meanwhile; which ref was refused; whether a marker is on the disk after a power failure; what `status`, `doctor` and the log print.
- That the key answers at last is an assumption. A key that never answers keeps its run, and the pushes that stepped back for it wait with it. `status` can say so by rule 13.
- Without locks, reading a failure and removing it are two steps, and another run can write in between. The model takes them as one.
- After a No without the lock (rule 8) a push can be left waiting without a reason if another whole `sync` fits between the two writes (13 states with a kill, 19 without).

## Out-of-scope observations

- Nobody removes the marker of a remote for which no `sync` runs: one that is not shared, or was renamed. Each push leaves one more file in `events/`. I found no rule for it.
