MODEL: sharing
STATUS: partial, for one reason: the gate is red until `verification/models.txt` has the six lines below, and only you may edit that file. The model itself is finished, and all six configurations pass.
REQS: modelled, none newly tested: REQ-SYNC-001, 002, 004, 005, 006, 007, 008; REQ-PRIV-004; REQ-LINK-009; REQ-LEDGER-001, 002, 005; REQ-STORE-007

The two questions first.

**Is there an order of steps in which something private or above the level reaches a remote, a withdrawal comes back, or two clones never converge?**

| Question | Answer |
|---|---|
| Something private, or above the level | No, counted from the last look before each push. What the user decides between that look and the end of the push is not seen by it (item 8) |
| A withdrawal is undone by a merge | No. But a remote, and everybody who reads it, can go on calling a pair linked that was withdrawn, for good (finding 1) |
| Two clones never converge | Yes, after a remote lost its register: when the clone that is behind restores first, the one that is ahead is told `replaced` for ever (finding 2). Without a loss they converge |

**What must the next packets respect?** M4-5a asks for a check that refuses honest transcripts (finding 4), and acceptance 7 of M4-5b asks for two things that cannot both hold (finding 5): both need a decision before they go out. M4-3 needs one only if you take change 2. Round 4 of M4-4a builds the merge that finding 7 and item 68 of M7-5 are about. The section "For the next packets" has the rest.

**Your two messages.** Of the four results of the purge model two are in this model, and two belong to the other one; the section "The results of the purge model" says which, and what one push for transcript and ledger would change. Rule 5 of D72 has no case in a merge, and nothing here needs another order. `repair` may end a merge without the remote, but only by going through step 4 (section "D72, and `repair`", with two remarks for M2-10).

## What changed

All in the copy `/Users/tomas/experiments/gitregister/.work/model-sharing`. No product code, no test, no specification. The model follows the specification of 37f6a4b, and for what came after it the text of 2cfe32c in the main repository (D70, D72, D75, D76). D75 is about a purge and D76 about a person's `git gc`: neither changes a step or a promise of this model.

- `verification/models/sharing/Sharing.tla`: the model.
- `verification/models/sharing/Sharing.cfg`: two clones, one session with two commits, everything, two things in all (fast gate).
- `verification/models/sharing/Sharing.both.cfg`: a session that both clones captured, two things in all (fast gate).
- `verification/models/sharing/Sharing.beside.cfg`: two programs of one clone beside each other, two things in all (fast gate).
- `verification/models/sharing/Sharing.ends.cfg`: the temporal properties, a session that both clones captured, one thing (fast gate).
- `verification/models/sharing/Sharing.two.cfg`: two sessions, one of mixed scope, and two remotes, each with any level (full gate).
- `verification/models/sharing/Sharing.full.cfg`: the world of Sharing.cfg without LocalFirst (full gate).
- `verification/models/README.md`: 17 rows, one for each invariant and property. dev has rows for `purge` in the same place since: keep both.
- `docs/plan/reports/MODEL-sharing.md`: this report.

Lines for `verification/models.txt` (the gate refuses a `.cfg` without its line):

```
fast verification/models/sharing/Sharing.tla Sharing.cfg 340000 TypeOK NothingStaysWithoutAReason AFinishedSyncLeavesNothing ATranscriptHasItsEntry AWithdrawalStands NoRecordIsLost NothingPrivateIsSent NothingAboveTheLevelIsSent OnlyPublishedCommitsAreSent PendingWorkIsHeldBack NothingIsSentTwice NoTranscriptIsLost OnlyOwnTranscriptsAreSent ADoneSyncIsNoted TrustedNeverGoesBack NoFalseAlarm
fast verification/models/sharing/Sharing.tla Sharing.both.cfg 110000 TypeOK NothingStaysWithoutAReason AFinishedSyncLeavesNothing ATranscriptHasItsEntry AWithdrawalStands NoRecordIsLost NothingPrivateIsSent NothingAboveTheLevelIsSent OnlyPublishedCommitsAreSent PendingWorkIsHeldBack NothingIsSentTwice NoTranscriptIsLost OnlyOwnTranscriptsAreSent ADoneSyncIsNoted TrustedNeverGoesBack NoFalseAlarm
fast verification/models/sharing/Sharing.tla Sharing.beside.cfg 410000 TypeOK NothingStaysWithoutAReason AFinishedSyncLeavesNothing ATranscriptHasItsEntry AWithdrawalStands NoRecordIsLost NothingPrivateIsSent NothingAboveTheLevelIsSent OnlyPublishedCommitsAreSent PendingWorkIsHeldBack NothingIsSentTwice NoTranscriptIsLost OnlyOwnTranscriptsAreSent ADoneSyncIsNoted TrustedNeverGoesBack NoFalseAlarm
fast verification/models/sharing/Sharing.tla Sharing.ends.cfg 24000 ASyncEnds ClonesSettle
full verification/models/sharing/Sharing.tla Sharing.two.cfg 2100000 TypeOK NothingStaysWithoutAReason AFinishedSyncLeavesNothing ATranscriptHasItsEntry AWithdrawalStands NoRecordIsLost NothingPrivateIsSent NothingAboveTheLevelIsSent OnlyPublishedCommitsAreSent PendingWorkIsHeldBack NothingIsSentTwice NoTranscriptIsLost OnlyOwnTranscriptsAreSent ADoneSyncIsNoted TrustedNeverGoesBack NoFalseAlarm
full verification/models/sharing/Sharing.tla Sharing.full.cfg 510000 TypeOK NothingStaysWithoutAReason AFinishedSyncLeavesNothing ATranscriptHasItsEntry AWithdrawalStands NoRecordIsLost NothingPrivateIsSent NothingAboveTheLevelIsSent OnlyPublishedCommitsAreSent PendingWorkIsHeldBack NothingIsSentTwice NoTranscriptIsLost OnlyOwnTranscriptsAreSent ADoneSyncIsNoted TrustedNeverGoesBack NoFalseAlarm
```

## Evidence

- gate: red until `models.txt` has the lines above. `scripts/qa/tla.sh fast` ends with status 1 and names the six configurations as "without a line", and that is a step of `scripts/gate fast`. I did not run the other steps: this work starts no cargo build. Each configuration ran by itself with `scripts/qa/tla.sh one`.
- TLC 2.19, 2 workers, on a machine that other agents kept busy (load 30 to 400 on 28 cores), so the times are high:

| Configuration | What it is for | Distinct states | Depth | Time |
|---|---|---|---|---|
| `Sharing.cfg` (fast) | two clones, one session with two commits, everything, two things in all | 340,978 | 56 | 40 s |
| `Sharing.both.cfg` (fast) | a session that both clones captured, two things in all | 115,254 | 57 | 13 s |
| `Sharing.beside.cfg` (fast) | two programs of one clone beside each other, two things in all | 416,285 | 56 | 36 s |
| `Sharing.ends.cfg` (fast) | the temporal properties, a session that both clones captured, one thing | 24,599 | 52 | 16 s |
| `Sharing.two.cfg` (full) | two sessions, one of mixed scope, and two remotes, each with any level | 2,196,312 | 67 | 376 s |
| `Sharing.full.cfg` (full) | the world of Sharing.cfg without LocalFirst | 517,604 | 59 | 59 s |
| once, no file | the world of `Sharing.cfg` with three things | 9,898,045 | 73 | 1156 s |
| once, no file | the world of `Sharing.both.cfg` with everything that can happen | 2,273,581 | 81 | 173 s |
| once, no file | the temporal properties, a session of each clone | 55,210 | 44 | 41 s |
| once, no file | the temporal properties, two programs of one clone (`LockSpec`) | 29,767 | 31 | 81 s |
| once, no file | three programs in two clones, one thing | 987,516 | 56 | 141 s |

**It bites.** Each change was made in a scratch copy, checked and thrown away. "States" is the length of the trace (with two workers it can be a step longer than the shortest).

| Change, as the product could be wrong | Property that fails | States |
|---|---|---|
| The pushed commit holds the selection only | `TypeOK` | 22 |
| A withdrawal is not selected | `NothingStaysWithoutAReason` | 9 |
| Step 7 goes only to sessions with something to send | `NothingStaysWithoutAReason` | 20 |
| Step 4 is skipped when the kept ref is what the remote has | `AFinishedSyncLeavesNothing` | 13 |
| Step 7 goes on after a push of step 6 that lost the race | `ATranscriptHasItsEntry` | 31 |
| A manual link counts whichever withdrawals it names | `AWithdrawalStands` | 3 |
| Step 4 takes the remote's ledger instead of the union | `NoRecordIsLost` | 10 |
| The ledger is pushed without an expected value | `NoRecordIsLost` | 26 |
| No look at marks and level before the push of the ledger | `NothingPrivateIsSent` | 7 |
| `--restore` does not ask for private sessions | `NothingPrivateIsSent` | 16 |
| No such look before the push of a session ref | `NothingAboveTheLevelIsSent` | 11 |
| The level is not asked for a transcript | `NothingAboveTheLevelIsSent` | 11 |
| `--restore` puts transcripts back at any level | `NothingAboveTheLevelIsSent` | 17 |
| A commit need not be on the remote | `OnlyPublishedCommitsAreSent` | 7 |
| Nobody asks for pending work | `PendingWorkIsHeldBack` | 7 |
| All eligible records go, not only those that are lacking | `NothingIsSentTwice` | 13 |
| A session ref is pushed without an expected value | `NoTranscriptIsLost` | 28 |
| A sync also sends what the store keeps of others | `OnlyOwnTranscriptsAreSent` | 23 |
| A ledger that is gone is taken for an empty one | `TrustedNeverGoesBack` | 11 |
| A transcript without an entry is dropped at the first look | `NoTranscriptIsLost` | 23 |
| The tree of step 7 holds only what this clone sends | `NoTranscriptIsLost` | 20 |
| Step 6 notes nothing when the kept ref moved (as the code does) | `ADoneSyncIsNoted` | 18 |
| Step 6 notes its commit whatever was accepted meanwhile | `TrustedNeverGoesBack` | 15 |
| Step 3 judges by a look that is older than `trusted` | `NoFalseAlarm` | 10 |
| A program that was started need not go on | `ASyncEnds` | 20, then nothing more |
| Nobody runs `sync` again | `ClonesSettle` | 23, then nothing more |
| A push that lost the race is made again without a look | `ClonesSettle` | 25, then nothing more |

**The findings, run by run.** The length of the trace with the specification as it stands; the states that TLC looked at with the proposed rule, without an error; and the least change of a configuration of the gate that shows the fault (name the promise in it). Most runs for findings 1 to 6, and the first three "once" runs above, are from before the rules of finding 7 and item 68 went into the model. With these two rules off it has the same states: the configurations of the gate gave the same numbers before and after.

| Finding | Promise | As specified, it fails after | With the rule, no error in | To see it fail |
|---|---|---|---|---|
| 1 | `AWithdrawalReachesTheOthers` | branch gone: 18 states; private: 18 states; mixed scope: 18 states | 341,398 | `Sharing.cfg` as it is |
| 1 | `ALinkMadeAgainReachesTheOthers` | 17 states | 115,402 | `Sharing.cfg`, `MaxEvents = 3` |
| 2 | `ClonesSettle` | 35 states, then back to 34 | 8,178; with everything that can happen (without the temporal properties) 414,066 | `Sharing.cfg` with `RestoreSpec`, `LocalFirst = FALSE`, `Does = {"sync", "restore", "unlink", "lose"}` |
| 3 | `ARestoreLeavesNothingBehind` | cut short: 26 states; somebody else was first: 30 states | 1,549,700 | `Sharing.cfg` as it is |
| 3 | `ARestoredTranscriptHasItsEntry` | 35 states | 143,764 | `Sharing.cfg`, `MaxEvents = 3`, `Does = {"sync", "restore", "get", "capture", "lose", "cut"}` |
| 4 | `NoHonestTranscriptIsRefused` | 27 states | 109,408; a second program that syncs beside it: 211,618 | `Sharing.cfg` as it is |
| 5 | `EveryPushIsFollowed` | a drain: 6 states; two pushes: 11 states | with (a): 132,902 | `Sharing.beside.cfg`, `StartHeads = {{}}`, `MaxEvents = 3`, in `Does` "commit", "auto" and "drain" for "cut" |
| 5 | `AWaitingPushIsShown` | 11 states; with (a) alone: 9 states; with (a) and the first half of (b): 9 states | with (a) and (b): 200,455 | the same, with "cut" |
| 6 | `ARestoreBringsTheNewest` | a kill: 21 states; another program at work: 20 states | 699,757; two programs: 842,506 | `Sharing.beside.cfg` as it is |
| 7 | `WhatCameInStays` | accept: 14 states; restore: 32 states | 1,093,554 | `Sharing.cfg` as it is |
| M7-5, item 68 | every promise, with "repair merges" |  | 1,100,443; two programs of one clone: 125,162; the temporal properties: 17,420 |  |
| all | every promise, with all rules together |  | 476,174; two programs: 462,986, with three things 3,481,518; a session of two clones: 1,780,781; the temporal properties: 85,254, of two programs of one clone 15,408, after a loss 58,647 |  |

## The results of the purge model (D70)

| Result | In this model |
|---|---|
| 1. A merge moves the copy of the remote's ledger first | **Yes.** `Merge` takes both moves in one step, because the run holds the lock for both, and `CutInMerge` is the kill between them. A run that finds the copy ahead merges all the same; a copy of the model that skips the merge there fails `AFinishedSyncLeavesNothing`. The code of dev merges in that case too. Nothing here needs either order: with the two moves as two steps every promise of the gate holds, with the copy first (411,942 states) and with the local ledger first (417,473). But the copy first, which a purge needs, makes finding 7 possible |
| 2. Whoever writes a session ref asks for the tombstone in the same hold; since D75, whoever writes content of a session, and before the write | **No.** No session is purged here. The places are `SelectAndGate` (the refs that step 7 fetches), `PushRef` (the tree for a push) and `TakeTranscript`. Each checks and writes in one step, which is what the rule asks for |
| 3. The sender asks once more after its push; since D75, also when no answer came | **No,** for the same reason. The place is `PushRef`. From reading: `--restore` sends session refs too, and keeps nothing after its push, so the rule in step 7 does not reach it. A purge of the same clone that makes its last look during such a push says finished. The plain sync that follows deletes the ref again, unless the run is cut before that. The rule should name `--restore`, which D75 does not either |
| 4. The session refs are not older than the ledger | **Yes.** `SelectAndGate` reads them after the ledger. The other order breaks no promise here either (704,590 states), because every write of a sync names the value that it replaces. Only a conclusion that writes nothing at the remote, as `done` does, needs this order |

For whoever builds result 1: the loop in `merge` (`crates/cli/src/sync/receive.rs`) plans both refs together, up to three times. With the copy in a transaction of its own, a second try must not expect the copy's old value again. Where the file system has no locks, one other writer in between would then make every try fail.

**One push for transcript and ledger (not decided).** I built it as a scratch variant, `/Users/tomas/experiments/gitregister/.work/_scratch/model-sharing/mut/atomic.tla`. One push carries the ledger, with an empty commit when there is no record to send, and any number of session refs, each with its expected old value. `--restore` pushes the same way.

- **It closes the window of §5.6.** A transcript lands only on the ledger that the run has read, so whatever came in between is merged first, a tombstone too. Today it can land after the ledger has moved (a trace of 18 states).
- **Every promise holds** in the four worlds of the fast gate (852,589, 464,032, 1,315,548 and 112,984 states) and in every order of steps (1,445,056). `ATranscriptHasItsEntry` and `NoTranscriptIsLost` then hold after a loss too, the second look of step 7 can go, and a `--restore` that is cut short leaves nothing half done.
- **A transcript then depends on everybody.** Today only somebody who writes the same session can stop one. Then anybody who pushes a record to that remote during the upload throws it back, and it goes up again. The clones still settle. But the model has no time: whether five tries are enough for a large transcript and a busy remote has to be measured.
- **A refusal takes the records with it.** When a remote refuses a transcript, the run has to push the ledger alone. That order is in the variant too, and it is safe.
- **If it is built:** one session in each push, the records with the first. After a lost race the records go alone and at once, so that they do not wait for an upload. An empty commit needs a signature where signing is required. A remote that takes no atomic push keeps today's order, and the window.

I agree with the purge report: a packet of its own, after a trial against the forges.

## D72, and `repair`

**Rule 5 has no case in `fetch` and `sync`.** None of their writes adds a session ref and moves the ledger. Their order is this one, and nothing in the model needs another:

1. the file `purging/<session id>`, when a tombstone arrives (D70, rule 1);
2. the copy of the remote's ledger (D70, rule 7);
3. the local ledger;
4. the refs that a tombstone takes away;
5. `trusted`;
6. in a write of its own, the store's refs of the remote's sessions.

Your message has "the copy of the remote's ledger [...], then the session refs, then the local ledger". For the refs of write 6 that would be a change without a gain: an entry without its snapshot is the ordinary state of a session that somebody else captured. It also has a trap. The refs would have to be checked against both ledgers together, or a tombstone that the same merge brings is missed. (From reasoning, not from TLC.) Write 4 has to follow the ledger, as in a purge.

For the packet M2-10, as it is since 791403d:

- Its design makes one exception, "for what takes content away: a purge and a scrub". A merge that brings a tombstone belongs there too. `merge` in `crates/cli/src/sync/receive.rs` puts the ledger and the session refs that the tombstone changes into one plan, so a host that splits every plan into session refs and then the ledger would delete a transcript before the ledger says why.
- **"Never an entry without its snapshot" does not hold for a session that is captured again.** (From reading; no model has it.) The new session tree leaves out the snapshot that is replaced (§5.3 step 8). The session ref moves, then comes the kill: the older entry is still current, and its snapshot is gone from the ref. The harm is small, because the new snapshot continues the older one and `repair` adds its entry. But the packet's property test fails there. What holds: every current entry that this clone wrote has its snapshot under the session's ref, or a snapshot there names it in `replaces`. The store model cannot see this, because its session ref only grows.

**`repair` may run the local half of a merge (M7-5, item 68), if it goes through step 4.**

| What `repair` does with a copy that is ahead | Without a tombstone (this model) | With one (a scratch copy of the purge model) |
|---|---|---|
| It adds the records to the ledger | Every promise holds (1,100,443 states; two programs of one clone 125,162; the temporal properties 17,420) | `FinishedHereIsGoneHere` fails after 21 states |
| It gives the copy to step 4 as if it had just been fetched: the file first, then the ledger, then the removal. The remote stays in the file | The same step | Every promise holds in the nine worlds that dev has for that model and in two made for this question (up to 7,438,554 states), those that need fairness too |

In five of the eleven worlds one clone begins with nothing of the session, and there `repair` ends the merge itself. In the other six no merge is cut short without a file, and `repair` goes on from the file, as `sync` and `fetch` do. Rule 4 of D75 (records that come back to a clone that purged the session get a file) belongs to step 4 too, so `repair` has to follow it. The purge model on dev does not have that rule, so these runs do not show it.

The trace of the bare records:

1. A purged a session. The tombstone is on remote S and not yet on R.
2. B knows nothing of the session. Its `fetch` from S is killed between the copy and the ledger. There is no file, because B had nothing to remove (§5.6).
3. B fetches from R and learns of the session. A `sync --dry-run`, or a `transcript --fetch` that is killed, brings the transcript into the store without a ref.
4. `repair` adds the tombstone to the ledger. B has no file and no ref, so it says that the purge is finished. The transcript is in its store.

**I recommend the second way.** It contacts nobody and needs no consent, because a merge sends nothing. And when the remote is gone, no `fetch` can end that merge. `trusted` need not move: the clone is then where a run leaves it that was killed before it wrote `trusted`. The variants are in `/Users/tomas/experiments/gitregister/.work/_scratch/model-sharing/purge2/`, made by `tools/purge_repair2.py` beside it from the purge model that dev has.

§4.3 now says "`repair` does not merge by itself", and item 4 of M2-9 lets `repair` and `doctor` name such a remote. With the second way `doctor` names it and `repair` ends the merge. So decide this before M2-9 goes out.

## Needs a decision

Order: 7 and item 68 of M7-5 now, because round 4 of M4-4a builds that part of the merge and M2-9 what `repair` says about it; 4 before M4-5a; 5, 11 and 14 before M4-5b; 2 before M4-3; the others at any time.

Findings 1 to 7 each have a promise in the last section of `Sharing.tla` that fails with the specification as it stands. TLC finds no error with the proposed rule: neither in that promise nor in any other that was checked with it. No configuration of the gate names these promises, so all six pass as they are.

### 1. A withdrawal does not reach a remote that has the pair

1. Clone A syncs. The link of commit k with session s is on the remote, and B fetched it.
2. The branch with k is deleted on the remote, as after a merge that squashes it. (Or A runs `private s`; or s is of mixed scope in the clone that withdraws.)
3. A runs `unlink k s` and syncs. The Void is held back. The remote and B call the pair linked for good.

The same happens to a link that is made again after its withdrawal was sent.

- **Rule that allows it:** ARCHITECTURE §5.5, "Eligible for R", row "Link, Void". A Tombstone goes "whatever the sharing state is"; a Void does not.
- **Change:** a Link or Void is also eligible when R already has a link of the pair; a Void then whatever the sharing state is, a Link unless it is `never`.
- **Cost:** R learns when a pair that it already has was withdrawn. REQ-SYNC-004 and REQ-PRIV-004 need a few words, and the property test `of_a_private_session_nothing_goes_but_a_tombstone_to_a_remote_that_knows_it` changes with them.
- **I recommend it.** A person who corrects a wrong link expects the correction to arrive where the link did.

### 2. After a loss, two clones can stay apart for ever

1. A and B sync. B withdraws a link and syncs. A has not looked since.
2. A mirror push deletes the register on the remote.
3. A runs `sync --restore` and puts back its older ledger.
4. B's `sync` says `replaced`, and will say so every time. B's `sync --restore` says that there is nothing to restore.

`--accept` is all that is left to B. It then sends only what is eligible now, so B's withdrawal or links on deleted branches can stay away (finding 1).

- **Rule that allows it:** §5.5, "`--restore` pushes the last trusted ledger commit to a remote whose ledger is missing", and step 3.
- **Change:** where the remote has a ledger that does not descend from `trusted`, `--restore` checks that ledger as step 3 does and pushes a commit with both as parents and the union as its tree, with the value it saw as the expected one and the same bar for private sessions. The message for `replaced` names it.
- **Cost:** `--restore` then takes in what the remote has now, which REQ-LEDGER-005 leaves to `--accept`. It also makes a commit, which has to be signed where signing is required; "`--restore` pushes commits that exist and signs nothing" is no longer true for this case. Decide it before M4-3 goes out.
- **I recommend it.**

### 3. A `--restore` that was cut short is not finished by running it again

1. The remote lost its register. B runs `sync --restore`. The ledger is back; the connection is cut before the session refs.
2. B runs it again. The remote has a ledger, so there is "nothing to restore", and a plain sync sends only B's own transcripts.
3. The transcripts of A, which B's store has, stay away until A syncs. If A never does, they are gone from the remote.

It is the same when somebody else restored or accepted first.

`--restore` can also send too early: a transcript whose entry is not in the ledger that it put back, against REQ-SYNC-002. That needs session refs in the store that are newer than the ledger that goes back, as after the kill of finding 6 and a `transcript --fetch`. The plain sync that follows sends the entry, unless the run is cut there.

- **Rules that allow it:** §5.5, "Where there is nothing to accept or to restore, the command says so and goes on as a plain `sync`", against the reason given beside it, "so that either can be run again after an interruption". And "A session ref goes back only when the plain run's selection holds all of it": the selection counts entries that the remote does not have yet.
- **Change:** `--restore` puts back the session refs that the store knows and R lacks also when the ledger is there, at the end of the run. In both cases a ref goes only when R's ledger has the entry of every snapshot in it.
- **Cost:** none that I see; the run reads the session refs anyway. At the end of the run a tombstone in the ledger that is there has been merged, so a purge that the remote knows holds.
- **I recommend it.**

### 4. `transcript --fetch` refuses an honest transcript (M4-5a)

1. A syncs, and B fetches: B knows the session's first entry.
2. A works on and syncs. The remote has the newer entry and the newer transcript.
3. B runs `transcript s --fetch`. It looks for the session's ref only, finds a snapshot without an entry in its own ledger, refuses it, and removes the objects. The user reads that a sound transcript failed its check.

- **Rule that allows it:** §5.5, "each snapshot's SessionEntry in the local ledger being the manifest's projection". Acceptance 4 of the packet asks for it, and FORMATS §4 says that a snapshot which the ledger does not name is ignored.
- **Change:** one `ls-remote` for the ledger and the session's ref. When the ledger moved, steps 2 to 4 come first. When a snapshot then has no entry, look at the ledger again, as step 7 does: start over if it has moved, and refuse only if it has not.
- **Cost:** `--fetch` can also fetch and merge the ledger. The pieces are there: `Transport::look` takes several names, and `receive` (`crates/cli/src/sync/receive.rs`) does steps 1 to 4. It is a gain too. Rule 6 of D70 finds a purge that this clone knows; only the ledger brings one of another clone before its content is shown.
- **I recommend it, before M4-5a goes out.**

### 5. A push can go without its automatic sync, and nothing shows it (M4-5b)

With a drain: a commit starts a drain; `git push` follows at once; the push's background sync finds the lock held and ends. No sync follows that push.

With two pushes: the first background sync has looked at the remote; the second push lands; its background sync finds the lock held and ends; the first one finishes without the new commits and clears the `pushed` marker. `status` then shows nothing.

- **Rules that allow it:** §5.5 "Auto", "when another sync holds the lock it ends, because that one does the work", and "a `pushed` marker that nothing handled is [...] cleared by the next `sync` that finishes for that remote". Acceptance 7 of the packet asks for both that ending and "the remote ends with everything", which cannot both hold.
- **Change:** (a) the automatic sync waits for the lock as `sync` does. (b) A run clears only the marker that it read before its look, and only when the push that wrote it had ended by then (the hook knows the process ID of that Git; the marker would name it).
- **Cost:** a background process that lives up to 10 seconds longer, and one field in the marker (FORMATS §6). With (a) alone, a sync that is killed can still leave a push that nothing shows; without the second half of (b), a sync that ran during the push clears its marker.
- **I recommend both, before M4-5b goes out.**

### 6. `--restore` can put back an older ledger than the clone has

1. A syncs and is killed after step 4 has moved the copy of the remote's ledger and before it has written `trusted`. The store has the remote's newest ledger, and `trusted` names the one before.
2. The remote loses its register before A syncs again.
3. A's `sync --restore` puts back the older one. Every clone that has the newer is told `replaced`.

It takes no kill when another program of the clone is just between the two writes: `--restore` decides without the lock in the code, and the specification does not say otherwise. The code has a third way there: `take_pushed` writes nothing when the copy has moved, also when the program that moved it was killed before it wrote `trusted`. The specification does not say what a run does when another program of its clone accepted something meanwhile.

- **Rule that allows it:** §5.5 step 4 ("Move `trusted`", a file, after the refs) with FORMATS §6, which lets the kept ref count only when there is no file.
- **Change:** what was accepted last is the copy where it continues the commit in `trusted`, and that commit otherwise. `--restore` asks for it once more just before its push. And in step 6, one sentence: the pushed commit is taken when it continues what is accepted now; otherwise nothing is written.
- **Cost:** one question about ancestry, only when the two differ.
- **I recommend it.** It is rare; the change is small.

### 7. A merge that was cut short can lose what it had brought

1. B fetches. The copy of the remote's ledger has moved, the local ledger has not, and the fetch is killed.
2. The remote loses its register before B fetches again.
3. B runs `sync --accept`, one of the two ways that the message about the missing ledger offers. The copy moves to what the remote has now, which is nothing. What the fetch had brought is in no ledger of B any more, and no ref leads to it. If A is gone, so are the records.

`--restore` can do the same when `trusted` is older than the copy (finding 6): B puts the older ledger back, and its copy follows.

This comes with the order of D70. With the local ledger first TLC finds no such trace (417,473 states), but a purge needs the copy first.

- **Rule that allows it:** §5.5 step 4, "A run that finds the copy ahead of the local ledger merges it, also when the remote has nothing new". It does not say that this comes before the copy moves again. A program that merges only what the remote has now keeps every other promise of this model. §4.3 says of such a copy that "the next `sync` or `fetch` with that remote ends it"; here it does not.
- **Change:** a copy that is ahead of the local ledger is a merge that was cut short. `fetch`, `sync` and `repair` end it before anything else, from the store alone: the copy goes through step 4 as if it had just been fetched, so a tombstone in it gets its file first.
- **Cost:** one comparison of two trees when a run begins. §4.3 already asks `repair` and `doctor` for it.
- **I recommend it now,** because round 4 of M4-4a builds "the copy first". The same routine settles item 68 of M7-5.

### Where the specification does not say what happens, or says two things

8. **The window of a push.** §5.5 names as the limit what changes "before Git has read the configuration itself". For `private` and `share none` it lasts until the push has ended. `private` answers "neither its transcript nor its links are shared from this clone" while a push may be sending them, and does not say that what a remote already has stays there. `pause` waits for `lock`; `private` does not, and a push holds no lock that it could wait for (except in a partial clone, D51). Recommendation: correct the sentence in §5.5, and let `private` say both things when a sync is running or a remote knows the session.
9. **`--restore` and unpublished commits.** It puts back records of commits that are no longer on the remote, and on a new repository under the old name of commits that never were (D50 point 3). REQ-SYNC-004 says "Only records about published commits are sent". The model excepts `--restore`; the requirement should too.
10. **Step 7, "present on either side".** The specification says that nothing is added for a session that is `never`. It does not say so for the level `ledger`, where a rewrite would then add the local transcript. The code adds only what step 5 selected, and so does the model. The sentence should say that.
11. **A plain `fetch` forgets a refusal.** The code removes `remotes/<remote>/error` after every merge. Once M4-5b exists, one `fetch` makes the next push try again, against REQ-SYNC-005. `fetch` should remove only the kinds that a fetch can have.
12. **A mark, a level and pending work are known to one clone only.** Who fetched records of a colleague's session passes them on to another remote where that colleague shares nothing (records only, never transcripts), whatever the colleague marked since. And a person who goes on with a session in a second clone can send from there a transcript that tells of commits which the first clone has not pushed. The specification should say that `private`, `share` and pending work speak for this clone only.
13. **`--restore` and sessions of mixed scope.** A session of mixed scope that its owner allowed bars `--restore` in every other clone until its user allows it too. Two tests pin this, so it is intended. It means that often only the owner can restore.
14. **`register.<remote>.auto` of a remote for records only** never does anything: nobody pushes code to it. Either say so, or let a push to R start a sync of each remote whose `commits` is R.
15. **Session refs at every sync.** At the level `all` the code fetches the ref of every session it knows, although REQ-SYNC-007 says "on demand". It makes `--restore` complete, so it is a choice: say it, or fetch only what this run writes. (D70 wants a look for a tombstone wherever such a ref is written.)
16. **A commit that is only on another remote.** Pending work is what "a local branch or [...] `HEAD` of any worktree" reaches. A commit that was pushed to a private fork, and whose local branch is gone, counts as dropped, and the transcript that describes it goes to the public remote. Counting what a remote-tracking branch reaches as pending would close it. (From reading, not from TLC.)

## For the next packets

**M4-5a (on demand).** Decide finding 4 first.
- Its new Model section names only `Purge`. Name `Sharing` too: the steps `Ask`, `TakeTranscript` and `SaysRefused`, the promises `NoHonestTranscriptIsRefused` and `OnlyOwnTranscriptsAreSent`.
- The ref is written after the check and with the lock. A fetch by name can bring a newer commit than the look saw: start again, do not judge it by the old look.
- A fetched transcript goes under the remote's name and never into a session ref of this clone, which is all that `sync` reads. `--restore` will send it back to that same remote: intended.

**M4-3 (signing).** Nothing in the packet breaks a promise, if the order stays as it is:
- Sign before the last look, never between that look and the push. A key agent can wait a minute for a touch, and what the user decides meanwhile has to count.
- A run that starts again signs again, because the parent changed: up to five times. The second push of a refused ref uses the same commit.
- Nothing selected: no commit, no signature. A signature that fails ends the remote before step 7, or a transcript could go without its entry (`ATranscriptHasItsEntry`).
- With change 2, `--restore` signs too.

**M4-5b (automatic sync).** Decide finding 5 first, and items 11 and 14 with it.
- It makes two programs of one clone the usual case. The promises for that are in `Sharing.beside.cfg`: `ADoneSyncIsNoted`, `TrustedNeverGoesBack`, `NoFalseAlarm`; none has a test yet.
- It does not remove the remembered error before it tries, which `sync` by a person does.
- The marker is written before the push lands, so a marker says nothing about whether the commits are there.

**Property tests.** No test today generates sequences over several clones. I propose one new file, `crates/core/tests/sync/protocol.rs`: two clones and a remote in memory, the model's steps and events as the generator, the pure functions of `core` taking the decisions, the invariants as assertions. The README rows name a test for each. The cases with two programs of one clone belong to `crates/cli/tests/cli/sync/meanwhile.rs`, where the machinery for "in between" is.

## What the promises rest on

- **What is promised after `private`:** nothing new of the session goes from this clone, as of the last look before a push. What was sent stays where it is; only `purge` and `scrub` remove it.
- **What a lowered level does:** nothing at once. At `ledger`, a transcript that the remote has goes when its snapshot is replaced, and the newer one is not sent. At `none` nothing is sent and nothing removed.
- **Fairness:** every safety promise needs none. `ASyncEnds` needs a started program to go on; a run starts again only when somebody else got something done. `ClonesSettle` needs each clone to sync once more after the last change. A person's `sync` gives that, or the automatic sync after a push; nothing else does. Of two programs of one clone, the one that waits for the lock has to get it at last (`LockSpec`). In the product a command waits for it 10 seconds at most.

## Not done / known gaps

- The model is bounded: two clones, one or two remotes, two events beside the programs' steps, three in the largest run. It checks the design, not the code. I read the code to learn its steps and compared them by hand.
- Not modelled: a transcript file that was rewritten, two entries for one snapshot, records and trees of a newer format, shallow clones, a missing head, sub-sessions. Refusals, signatures and the five tries are only "the run ends here".
- `git push --mirror` deletes every ref in one step here. In a scratch copy I also let the remote lose only the ledger's ref. No clone then deletes a transcript of a session that only another clone captured. Of a session that both captured, `--accept` by a clone that does not know the other's newest state drops that state from the remote (step 7, first case); the other clone has it still and sends it again after its own `--accept`.
- After a loss, one race can take a current transcript away: a push was under way, `--restore` put the older ledger and ref back, and then the push landed. What it replaces is an older state of the same conversation. `NoTranscriptIsLost` therefore speaks only of a remote that lost nothing. One push for both refs would close this.
- Tombstones are left to the model `purge`. If that model changes who may send one, `NothingPrivateIsSent` here needs the same exception. `--accept` and `--restore` beside a purge are in neither model: a clone that has not learned of a purge can put the session back with `--restore`. From reading, a `sync` with a consent in a clone that knows of the purge sends the tombstone and deletes the ref again.

## Out-of-scope observations

- Every drain during a run starts it again, because the look before a push compares the whole local ledger. After five the message says "others changed it at each of 5 tries", also when it was the user's own drain.

GATE-BLOCKED: `scripts/qa/tla.sh fast` refuses the six new configurations until `verification/models.txt` has their lines (in "What changed"). I may not edit that file.
