PACKET: M4-3-signing

This is the report of the model `Signing`, before part 2 of the packet.

STATUS: done, with one decision for the architect (the rules below) and three smaller ones
REQS: REQ-LEDGER-004, REQ-PRIV-002, REQ-VER-007
GATE: not run. I was told to run no cargo here. Only TLC on the new model, and trials with both Gits.

## The answer

**C, in this form: sign without the lock, in a directory that only this run has and that has the tree and the parent in it, and bring the one commit into the store with the lock.** All promises hold.

| | Design | Holds? | What fails |
|---|---|---|---|
| A | with the lock in hand | no | Every other command is refused as long as the key waits (4 states). Another run waits for ever (8) |
| B | without the lock, into the store | no | A sweep takes the file that Git is about to name. Git ends with 1, as it does for a No, and `unsigned` is remembered for it (9). A purge finds something in the store and denies that it is finished (9) |
| B with one rule more | a failure is not the key's when somebody swept meanwhile | no | A real No after any drain is asked again (7). The purge stays denied (9) |
| C with the store as alternate | | nearly | The tree was gone when Git started (128), another sync makes the same tree again before the run asks: `unsigned` is remembered (9) |
| **C with its own copies** | | **yes** | nothing |

**The sentence of D31 stays as it is,** and so does that of §5.6 ("whoever writes to it holds its lock"): this Git does not write to the store. B would need an exception in both. What changes is "with the store as the object directory: the one object it writes lands in the store" in §5.5 "Signing", the same words in D47 point 2, and the bullet "Signing" of the packet's Design. New are three exact commands (§7.1) and the directory (§4.5, §5.1 "Leftovers").

## The rules, for §5.5 "Signing"

1. The key is asked without `lock` and before the last look. The order is: tree, signature, last look, push, take.
2. In the hold of `lock` in which it makes the tree, the run makes a directory of its own under the register's directory, with a name that no other run has. It keeps a lock of the operating system on a file in it until it ends, and puts the tree and the parent there (`git pack-objects` with the two IDs).
3. An automatic sync reads `error` once more just before it starts Git, and ends when one is there (other than `incomplete`).
4. `git commit-tree -S` runs without `lock`, with that directory as its only object directory and no alternate.
5. The commit that comes back is read. It is taken only when it has a signature and is otherwise what was asked for.
6. Anything else is `not signed`: `unsigned` is remembered and the run ends for this remote, also when the ledger moved meanwhile. The one exception is a directory that is gone or takes no file any more: then nothing is remembered and the run starts again.
7. In a hold of `lock` of its own, the run writes the commit into the store (`git hash-object -t commit -w --stdin`, with the same `core.fsync` as the other writers), and its directory goes.
8. The last look comes after that. Besides what it compares now, it asks whether commits are to be signed.
9. A run that starts again, at most five tries as now, and comes to the same tree on the same parent, uses the signed commit that it has. Otherwise it asks the key again.
10. A writer that takes leftovers away takes each such directory whose lock it gets (on a file system without locks: each that is older than an hour).

They need two rules that are there already: the expected old value of the push, and "taken only when the copy and `trusted` are still what this run left there" (D83).

## Purged while the key waits

The commit does not bring back what was purged meanwhile. Each way has one rule that carries it. I took each back alone, with all others in place:

| What happens while the key waits | The rule that carries it | Without it |
|---|---|---|
| A purge here, or another `sync` brings the tombstone from another remote. This remote has nothing of the session | The last look compares the ledger of this clone, **after** the signing | The entry is published after the purge (11 states) |
| Another clone purges at this remote. The ledger of this clone has not moved | The expected old value of the push | The push takes the tombstone off the remote (11) |
| The push landed, another clone purges there, another `sync` here accepts that, and then this run takes what it pushed | "Taken only when copy and `trusted` are as this run left them" | The copy and `trusted` lose the tombstone (13) |

- For the first row the expected old value does nothing, and for the second the look at the ledger does nothing. Both are needed.
- The ledger of this clone never loses anything, because it is a union.
- For a purge here there is a second net: its removal takes the tree away, and the push refuses what is not whole. It does not help for a tombstone that a `sync` brought, because the removal comes later. So it is no rule to rely on.
- The commit of a purge's own visit may compare the place only, as it does now: it has what the remote had and the tombstone.

## How often a touch is asked for

**At most five times for each remote in a run** (for a purge: for each remote and session). As the packet has it ("a run that starts again signs again"), one drain while the key waits costs a touch, whatever it recorded. With five of them the run ends with nothing published.

| Does one touch suffice when, meanwhile, ... | packet | rule 9 | another last look |
|---|---|---|---|
| a drain records what does not go there yet | no | yes | yes |
| a drain records something that goes there | no | no | yes |
| a removal takes the tree | no | yes | yes |
| something in the commit is purged or made private | no | no | no |
| the remote moves | no | no | no |

No order of the steps asks less. Another last look does: it asks whether all that the commit adds may still go, not whether the ledger is the same. All promises of this model hold with it (588,026 states). It changes the look before every push, so `Sharing` would have to be checked again, and I left it out of the rules.

## The traces that decided

**B, a failure that was not the key's (9 states).** An automatic sync makes the tree and gives the lock back. Its Git asks the key, and the person agrees. Git writes `objects/xx/tmp_obj_*`. A drain of a hook takes the lock and removes leftovers, that file too. Git cannot name it and ends with status 1. Tree and parent are there, so the sync remembers `unsigned`, and no automatic sync runs any more. With real Git and a sweep in a tight loop this happened in 23 of 300 signings (2.56.1) and 17 of 300 (2.34.8); with a sweep every 100 ms in none of 300. So it is rare, and real.

**B, a purge that is denied (9).** A purge has removed everything and is about to ask the store. In that moment the person touches the key, and Git writes its commit. The purge finds an object that no ref leads to and says that something else keeps it. The next run finishes it.

**C with the store as alternate (9).** A sync makes its tree. A removal takes it before Git has started, so Git ends with 128. Another sync makes the same tree. The first one asks whether it is there: yes, so the failure counts as the key's.

**The packet's pointer to `or_moved` (7).** `or_moved` calls a try "moved" when the ledger moved. Used for a failed signature it asks again after a No. With rule 6 it is not needed there; for the push it stays.

## Evidence

On the final files, two workers, no error:

| Configuration | Gate | Distinct states | Depth | Time |
|---|---|---|---|---|
| `Signing.cfg` | fast | 482,574 | 25 | 24 s |
| `Signing.ends.cfg` (two at once, kills, promises over time) | fast | 19,684 | 52 | 5 s |

Once, and not for the gate: two real syncs at once with a drain, a purge, `private` and other clones (2,519,626 states, 67 s), and a sync beside the visit of a purge (448,706 states, 12 s). They show nothing more. A run with nearly every event and two at once passed 20 million states without an error when I stopped it; it was too large.

I took 21 rules back alone, and each fails its promise. The table is in the header of the model.

Trials with Git 2.56.1 and 2.34.8 and an SSH key, the same in both:

- With only the tree and the parent in the directory: signs, status 0; the commit gets the same name in the store. Also when both leave the store before Git starts, or a `gc --prune=now` runs there meanwhile.
- The key says No: 1. Unknown `gpg.format`: 128. The directory is taken away meanwhile: 1, and Git does not make it again.
- `pack-objects` for the two takes 2 to 3 ms.
- In a partial clone, a Git that lacks the tree tries to fetch it from the user's remote. With its own copies it lacks nothing.
- A signed commit without its tree, unreached in the store, disturbs none of our `gc` calls.

For one trial (which calls Git makes at its end) I used the machine's `strace`, which is not in the dev shell. Another trial shows the same failure without it. For a few seconds two TLC ran at once, by my mistake.

## Lines for `verification/models.txt`

```
fast verification/models/sharing/Signing.tla Signing.cfg 480000 TypeOK NobodyIsRefusedForAKey OnlyTheKeysFailureIsRemembered ASyncByHandAsksAgain ARemovalIsNotDenied NothingUnsignedLands WhatLandsIsWhole WhatWasDecidedMeanwhileCounts WhatWasPurgedMeanwhileIsNotPublished WhatWasPurgedMeanwhileIsNotTakenBack ANoIsHeeded AnAutomaticSyncDoesNotAskAgain TheSameIsSignedOnce
fast verification/models/sharing/Signing.tla Signing.ends.cfg 19000 TypeOK NobodyIsRefusedForAKey OnlyTheKeysFailureIsRemembered ASyncByHandAsksAgain ARemovalIsNotDenied NothingUnsignedLands WhatLandsIsWhole WhatWasDecidedMeanwhileCounts WhatWasPurgedMeanwhileIsNotPublished WhatWasPurgedMeanwhileIsNotTakenBack ANoIsHeeded AnAutomaticSyncDoesNotAskAgain TheSameIsSignedOnce ARunEnds NothingStaysOfAKilledRun
```

## Needs a decision

1. **The ten rules** in §5.5, with the changes to D47, §4.5, §5.1 and §7.1 named above.
2. **Rule 9 or the other last look.** I propose rule 9: it compares two IDs. When a session goes on after its push, its next snapshot can still cost a second touch.
3. **Automatic syncs pile up.** While a key only waits, nothing is in `error`. Each further push starts another sync that asks as well. The specification does not say whether that is meant. A time limit for the automatic sync would end it, and would count a person who is away as a failure.
4. **A signature is lost when the run does not get the lock in its 10 seconds** (rule 7). The next run asks again.

## Not done / known gaps

- Files: `verification/models/sharing/Signing.tla`, `Signing.cfg`, `Signing.ends.cfg`, 13 rows in `verification/models/README.md` with a test for each promise, this report. `models.txt` is as it was, so the gate will say that two configurations have no line until you add them.
- Not modelled: a full disk when the commit is brought in (a fault of this clone, not of the key); a Git that a signal ends; step 7 and other remotes; a push without an answer; what is decided after the last look (the known limit of §5.5).
- On a file system without locks a run can lose its directory after an hour. It then starts again, and a No in that moment is asked once more.
- `--restore` signs a joining commit. Rules 1 to 10 fit it, but its own last look is not modelled.
- Not tried: OpenPGP and X.509.
