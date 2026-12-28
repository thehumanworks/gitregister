# Round 7c, part 2: the packing (2026-12-28)

MODEL: store

STATUS: done, after two passes. The rule is settled, and it is the text of `Store.tla` and `Due.tla`. All nine configurations hold. What is left is the architect's: D102 with its words, one line in FORMATS §6 for a new state file, and the lines of `verification/models.txt`, without which `scripts/qa/tla.sh fast` is red.

REQS: REQ-STORE-007, REQ-CAPTURE-008, REQ-NFR-004, REQ-INST-006

This section is the text of the second pass. Where the first pass (commit `048c92d7`) said something else, the next part says so.

## What the second pass found

1. **The rule that says when a drain packs had two faults, and is another one now.** It compared the time of each file with the time of the store's `config`, and a time more than a day later than now counted as none.
   - *The clock.* The day was in the texts and not in the model. On a network file system whose clock is always more than a day ahead of the machine's, the mark that a drain has just made counts as none. So the store is packed at every drain, for good, with Git 2.34, and with any Git beside damage (8 states each, in the first pass's own model with such a clock).
   - *Who else writes `config`.* `git init`; `init`, `repair` and a drain that find a key missing; and a person who types `git config`, `git remote add`, `git maintenance register` or `git fetch --filter` in the store (tried with both Gits). Each time everything that had come before stopped counting. Somebody who writes it again and again keeps the store from ever being packed (the first pass knew that: 8 states). And the first key that `M2-9` writes into an old store would have made the mark later than all that lies there. gitregister's own fetches do not write it, and no `git gc` does.
   - *Now* the store has a note of its own, `state/packed`: how many loose objects, packs and KiB it had when a drain last packed it. No time is compared, and nobody else writes the note. The first pass had named a file of its own as "the other way"; it holds more than an empty one.
2. **Packs had no size.** Only loose objects counted for the 100 MiB. A round of 100 objects or more, and each `sync` that fetches, makes a pack at once, so gigabytes could come before the 50 packs were reached. "Due by size too" is now about all that the store has.
3. **`ACommandFailsForAReason` promised nothing once anybody had been killed.** So it did not carry the test that it was to carry, `no_kill_makes_a_later_command_fail`. It is a promise about each step now, and names three things for which a command may fail. It holds in every world with that.
4. **`ADrainCanPack` stopped looking when the drain had removed the files that are no object.** It covers that moment now.
5. **One step of the packet was not in the model.** "Before every `git fetch` the same `tidy` runs": in the model only the empty files went there. Now a `sync` removes every leftover before its fetch, as the words say. So a row of the table was wrong too: when empty files stay at every clean, `EmptySync` does fail (6 states).
6. **How long a packing takes was measured only with about 100 MiB of new objects,** and on a busy machine. The quarter lets more come in a large store, and that counts too: on a quiet machine it is 5 to 6 seconds for each GiB of packs, and 2 more for each 100 MiB that have come. So a packing passes the ten seconds after which a command gives up at about 850 MiB of packs with Git 2.56.
7. **The question of the lock had no answer.** "How long the lock is held, and who waits for it" says whom it hits. Four rules were tried, and no promise about states or steps fails with any of them. I recommend that a command waits longer; one promise over time needs one more condition then. If large stores turn out to be common, there is a better one that needs a round of its own: a drain that packs only what is loose.
8. **The quarter was computed.** It is measured now, and it is worth having as long as commands wait for a packing. The other limits can be defended too.

What held: the one form of the `git gc`, the six keys, the empty files, and the split. I compared the old text (`85ef4a61`) with today's, world by world, field by field, and with the first states: nothing is gone, and no promise is weaker.

**The answer**

- **Every `git gc` of gitregister packs everything, that of a drain too.** None has `--auto`, and each has `repack.packKeptObjects=true`. In every other form some pack stays as it is. Git leaves out by name what that pack has, and at its end it deletes the loose copy of every object that a pack has. Where the copy in the pack is the damaged one, that was the last whole copy (11 states beside a pack with a `.keep`, 24 states for a drain with `--auto`).
- **A drain packs by how much more the store has than when a drain last packed it.** `git count-objects -v` says how much it has, and the note `state/packed` says what it had. The store is due at more than 6,700 loose objects more, or 50 packs more, or 100 MiB more that are also more than a quarter of what the note says.
- **The drain writes the note before it packs and once more after.** Before, so that a `git gc` that fails or is killed is not tried again after the next answer. After, so that what stays loose does not count. A `git gc` that fails each time, or Git 2.34, which keeps for two weeks what no ref reaches as loose objects, otherwise means a packing at every drain: 94 in 100 captures (first pass).
- **In a session that grows from 30 to 45 MiB in 100 captures a drain packs 23 times,** for 3 to 7 seconds each, with Git 2.56. The store has 175 MiB at the most. Without a measure by size it would have more than 2 GB.
- **Commands that write can meet a packing that takes longer than they wait.** That begins at about 850 MiB of packs with Git 2.56. I recommend that a command waits up to a minute while a `git gc` is at work there. Nothing is lost with that rule or without it.
- **That a drain removes the files that are no object (D96, point 9 c) saves no object.** Without it a store with such a file is not packed again with Git 2.56 until a person runs `repair`. I have kept it for that.
- **Empty files have to go before each write and before every `git fetch`** (D96, point 10). Otherwise a capture is written over one and cannot be read (8 states), or a `sync` fails each time (4 states).
- **All four new keys are needed.** Without any one of them an ordinary command of a person deletes the last whole copy, 3 of 3 times. Six more commands go by names whatever `config` says, one of them only with the newer Git; the text has to name them.
- **`Store.ends.full.cfg` is split into three,** with the same ten promises in each, and no world is lost.

## The rule

1. **One form.** Each `git gc` that gitregister starts is that of `Store::pack`, with `repack.packKeptObjects=true` on its command line. The other values stay as §5.1 has them.
2. **When.** The drain of a hook asks whether the store is due when it has written and when no command waits for the lock. It asks `git count-objects -v` and compares with the note: `count` with 6,700 more, `packs` with 50 more, and `size` and `size-pack` together with 100 MiB more, if that is also more than a quarter of the note's number. One of the three is enough.
3. **What a drain does when the store is due, in this order.**
   1. It writes the note with the numbers of now. When that fails, it packs nothing.
   2. It writes the keys into the store's `config` where one is missing.
   3. It gives packs without an index their index, and packs nothing beside one that can get none.
   4. It removes the loose files that are no object.
   5. It runs the one `git gc`.
   6. Whatever became of 2 to 5, it writes the note again, with the numbers of then.
4. **When the store is not due,** the drain lowers each number of the note that is lower now. So what comes after a `repair` counts from there. Otherwise it writes nothing.
5. **A note that is missing or damaged** counts as three zeros: such a store is packed once if it is over a limit. One of a newer version is left as it is, and this version packs nothing.
6. **Before each write** whoever holds the lock removes the empty files under `objects/xx/` with the other leftovers. Before a `git fetch` into the store the leftovers go as well.
7. **Six keys** stand in the store's own `config`: `gc.pruneExpire=never`, `gc.packRefs=false`, `repack.packKeptObjects=true`, `gc.bigPackThreshold=0`, `gc.auto=0`, `maintenance.strategy=gc`.

## What each part is needed for

Each part was taken back alone, and everything else stayed. The number is the length of the trace that TLC found, in states. With two workers that can be one to three more than the shortest. All rows were run again on the final text.

| Taken back | What fails, after how many states | World | With real Git |
|---|---|---|---|
| `repack.packKeptObjects=true` for our own `gc` | `RefsNameWhatIsThere` 11, `WhatIsNeededIsNeverDeleted` 11, in each of the four | `RottenDrain`, `RottenSync`, `RottenPurge`, `RottenPerson` | the last whole copy was gone in 14 of 14 cases (round 7b) |
| A drain packs with `--auto` | the same two, 24 | `RottenDrain` | 14 of 14 (round 7b) |
| A drain leaves files that are no object | no object is lost. `ADrainCanPack` 20; in `Due.tla` `AStoreThatGrowsIsPacked` 11 | `DrainDamaged` | 2.56.1 ends each such `gc` with 128; 2.34.8 does while the file is younger than two weeks and no ref needs its object |
| Empty files stay when a writer cleans | `RefsNameWhatIsThere` 8, `WhatIsNeededIsNeverDeleted` 8, `ACommandFailsForAReason` 9 | `EmptyImport` | the capture is called written and cannot be read (round 7b, `pp21.py`) |
| | `RefsNameWhatIsThere` 9, `WhatIsNeededIsNeverDeleted` 9 to 10 | `EmptyDrain`, `EmptyWord`, `EmptyPurge` | |
| | `RefsNameWhatIsThere` 11, `WhatIsNeededIsNeverDeleted` 11, `OneRepairIsEnough` 29 | `EmptyAside` | |
| | `ACommandFailsForAReason` 6 | `EmptySync` | |
| A `sync` does not clean before its `git fetch` | `ACommandFailsForAReason` 4 | `EmptySync` | Git ends with 128 in 18 of 18 cases; with the empty file removed first 6 of 6 get through |
| The key `repack.packKeptObjects=true` | `RefsNameWhatIsThere` 7, `WhatIsNeededIsNeverDeleted` 8 | `RottenPerson` | `git gc` beside a pack with a `.keep`: lost, 3 of 3, both Gits |
| The key `gc.bigPackThreshold=0` | the same two, 7 | `RottenPerson` | `git gc` of a person who has such a threshold: lost, 3 of 3, both Gits |
| The key `gc.auto=0` | the same two, 7 | `RottenPerson` | `git gc --auto`, `git maintenance run --auto` and a typed `git fetch`: lost, 3 of 3, both Gits |
| The key `maintenance.strategy=gc` | `OnlyLeftoversAreRemoved` 7, `RefsNameWhatIsThere` 9, `WhatIsNeededIsNeverDeleted` 10 | `RottenPerson` | `git maintenance run`, with and without `--auto`: lost, 3 of 3, 2.56.1 only. The one without `--auto` packs the refs too |

**`ACommandFailsForAReason`** is a new promise of this round: with the lock, a command does not fail for anything that a killed writer or a power cut has left, whoever was killed before. It names three things for which a command may fail:

| A command may fail | Without these words, states | World |
|---|---|---|
| when its own Git is killed | 7 | `EmptyImport` |
| when it takes objects away and the `gc.pid` or `gc.pid.lock` of another `git gc` is there | 11; with a kill in place of a person 26 | `PersonRefused`; `PurgeRefused` with two kills |
| when a ref of somebody else is in the way of its own (D101) | 9 | `OthersImport(TRUE)` |

The first pass had three more: that somebody has been killed, that a person's Git is there, and that a damaged file is there. None of them is needed. The promise holds in all small worlds, all small removals, and all larger worlds with a person in them (1,374,401 states, depth 101). No world has a damaged file with something in it under the name of a commit that is written next. There Git does fail ("Not done", below).

## When a drain is due: what was tried

A small model of its own, `Due.tla`, has this question. Three promises say what you asked for.

- `NothingIsPackedForNothing`: a drain begins to pack only when as much as the limit has come since a drain last began to.
- `AStoreThatGrowsIsPacked`: whatever came is packed at last, unless there is something that only a person can put right.
- `AsMuchAgainMakesItDue` (new): when as much as the limit has come since a drain's last packing ended, the store is due.

Hooks go on, some drain meets no waiting command and can write the note, and some `gc` is not killed; nothing else is assumed. The rule holds with both Gits, with a file that is no object, with an object that has no whole copy, with a `gc` that ends or is killed at any time, with a `gc` that makes the store larger, with a `repair`, a removal or a person who packs in between, with a note that is lost at any time, and with writers beside a drain that packs (without locks). That is 4,635 states, depth 12. It holds with a limit of 1 and of 3 as well (1,017 and 15,819 states). And it holds with two numbers in the note, each compared and lowered alone: the two promises about states and steps with a limit of 2 (223,191 states), the one over time as well with a limit of 1 (11,769). That was a trial and is not in the tree. So one number can stand for the three.

In place of the rule, each alone:

| What counts, or when the note is written | The promise that fails | States | Remarks |
|---|---|---|---|
| Everything that the store has, without a note | `NothingIsPackedForNothing` | 7 | With both Gits, also when nothing goes wrong. |
| No first note, only the one at the end | the same | 7 | It fails when a drain is killed. |
| The note is written when a `gc` got through, and at no other time | the same | 7 | It holds as long as nothing goes wrong. |
| A drain packs also when it cannot write the note | the same | 7 | |
| A drain packs whenever it has written | the same | 3 | |
| No second note | `AsMuchAgainMakesItDue` | 8 | See "A smaller rule". |
| A drain that finds less than the note says leaves the note as it is | the same | 6 | A `repair` made the store smaller, and what comes after it does not count. |
| A lost note is written anew with what the store has then | the same | 4 | |
| A drain never packs | the same | 3 | |
| A drain leaves the files that are no object | `AStoreThatGrowsIsPacked` | 11 | Only with the newer Git. |

The assumptions are needed too. `AStoreThatGrowsIsPacked` fails when a command waits at the end of every drain (7 states), when every `gc` is killed (10), and when no hook comes any more (7). For this promise, which is one over time, TLC shows some trace and not the shortest, so these numbers change by a few from run to run.

Two exceptions are in the words of the first promise, and it fails without them (4 states each). One packing can come too early after a `gc` that made the store larger: one of Git 2.34 that took single objects out of the packs, or one that was killed when its new pack was there and the old ones still were. And one can come too early after the note was lost.

**Can a store still go unpacked for good, or be packed every time?** No clock does either any more, and no order of the steps. What is left are these states. A drain never packs while a command waits at the end of every drain, while nobody can write in `state/`, beside a note of a newer version, or where only commands write (`import`, `link`, one that drains before it reads): none of these packs, as today, and a drain that has written nothing does not ask. Beside a pack that can get no index, or a needed object that has no whole copy, it tries again each time that as much has come and gets nowhere, until a person helps; `repair` says which it is. `repair` itself does not ask the note. And a store is packed at every drain only when it is over a limit and somebody takes the note away each time.

**Times in place of the note** were the first pass's rule, and four more forms of it were tried there: what came since the last `gc` that got through, a mark that is made at the end, one that is made after success only, and none at all (a drain packs when what it wrote takes the total over another multiple of the limit). Each failed `NothingIsPackedForNothing` after 7 states. The one that held in the model needed a rule for times that are later than now. Whatever that rule is, some clock breaks it: with none a store that was written while the clock was ahead is not packed until that time comes (10 states), and with the day it is packed at every drain where the clock of the file system is ahead for good (8 states).

**A smaller rule.** The second note can go, and the rule is then two sentences: a drain that packs writes the note first; one that finds less lowers it. What came between the end of a `gc` and the next drain does not count then. In the trials that made 12 packings in place of 13 with 2.56.1 and no difference with 2.34.8, and none with twelve sessions that grow in turn (below). `AsMuchAgainMakesItDue` would get a clause. I have kept the second note, because it is one line of code, and because a `gc` of Git 2.34 can bring gigabytes out of the packs (after a newer Git has packed the store, for example), which would count as if they had come.

Nor can one of the three numbers go:

| Without | What happens | Measured (2.56.1) |
|---|---|---|
| the KiB | a session that grows leaves 2 GB and more in 100 captures | first pass, and M7-1, finding 9 |
| the packs | each `sync` that fetches leaves a small pack. Git looks in all of them for an object that is not there | 5,120 such objects: 51 ms with 1 pack, 263 ms with 50, 1,019 ms with 200, 4,045 ms with 800 |
| the loose objects | the KiB stand in for them at 25,600 objects (a file takes 4 KiB at least), and in a large store later, because of the quarter | 5,120 entries read: 57 ms packed, about 160 ms beside 25,600 loose objects. It matters least, but it is Git's own number, and it costs nothing more to ask |

## How long the lock is held, and who waits for it

One packing of everything, on a quiet machine (4 cores), twice each. In the rows with "the quarter" a session had grown until the store was due by the rule, in the others it had been captured five times.

| Git | Packs before | New loose objects | Time |
|---|---|---|---|
| 2.56.1 | 425 MiB | 110 MiB | 4.4 and 4.5 s |
| | 494 MiB | 132 MiB, the quarter | 5.7 and 6.7 s |
| | 707 MiB | 177 MiB, the quarter | 7.0 and 7.1 s |
| | 990 MiB | 268 MiB, the quarter | 12.0 and 12.5 s |
| | 1,415 MiB | 110 MiB | 9.0 and 9.7 s |
| | 1,415 MiB | 361 MiB, the quarter | 14.8 and 16.2 s |
| | 3,538 MiB | 110 MiB | 20.3 and 23.1 s |
| 2.34.8 | 290 MiB | 81 MiB | 2.6 and 2.6 s |
| | 966 MiB | 81 MiB | 5.8 and 6.0 s |
| | 966 MiB | 249 MiB, the quarter | 6.3 and 6.8 s |
| | 2,416 MiB | 81 MiB | 14.8 and 16.5 s |

So it is 5 to 6 seconds for each GiB of packs, and with 2.56.1 about 2 more for each 100 MiB of new transcripts. (2.34 packs only the little of them that a ref still reaches.) By the quarter that makes about 11 seconds for each GiB. Beside other work it took up to one and a half times as long. A packing passes the 10 seconds after which a command gives up at about 850 MiB of packs with 2.56.1 and, computed, at about 1.5 GiB with 2.34.8.

**Whom it hits.** The commands that write wait 10 seconds for `lock` and end with status 2 and "another gitregister command is running; try again". So it hits those that a person types in the first seconds of a packing that takes longer than that: `link`, `unlink`, `import`, `init`, `uninstall`, `pause`, `resume`, `repair`, `fetch`, `sync`, and later `purge`, `scrub` and `transcript --fetch`. Nothing is lost, and running them again is safe. The automatic `sync` after a push gives up in the same way. Nobody sees that but the log, and what it was to send waits for the next push. Commands that only read wait only when events are in the queue, and then answer without them and say so. Hooks never wait. Their drains give up after 10 seconds, and the drain that packs looks at the queue again when it has packed.

**How often.** With 850 MiB of packs a drain packs when 210 MiB have come. That is about every tenth capture of a session of 30 MiB, and seldom for a person whose sessions are small.

**What avoids it.** Four ways. Those that change a step were run as changes of `Store.tla`, and no promise fails with any of them. (The first two in those of the worlds named that have a drain.)

| The rule | In the model | What it costs |
|---|---|---|
| 1. A drain ends its own `git gc` as soon as a command waits | holds: small worlds 359,206 states, damage 18,038, over time 8,782 | The work is lost each time, and a store in which some command comes into each packing is never packed. An unfinished pack nearly as large as the store stays for the next writer to remove (up to 1,113 MiB in the trials). And `std` cannot do it: it can kill `git gc` alone, whose children go on with the lock. To a signal for the whole group Git answers well (ended after 1 to 2 seconds, `git fsck` clean, no `gc.pid` left). |
| 2. A drain gives the lock back first, and its `git gc` runs like one that a person types, with the keys of the store | holds: small worlds 467,331 states, damage 24,145, a removal beside it 426,097, over time 11,305 | It must drop nothing, so the two weeks of D30 would be for `repair` and removals alone. With Git 2.34 loose objects would stay for good. Every writer removes what such a `gc` has under temporary names, as it does with a person's, so the `gc` fails when a hook's drain writes meanwhile. And `repair` and a removal are refused beside it. |
| 3. A command waits longer while a `git gc` is at work in the store | nothing changes but for one request of a drain (below) | A person waits for up to about 15 seconds with 1.4 GiB of packs, with a line that says why, where there is an error today. |
| 4. A drain packs only what is loose, with `git pack-objects` and the names, and then deletes just the files that it has packed. Everything is packed only when 50 such packs, or packs of the quarter's size, have come. | holds, also beside a person's `git gc` and without a `gc.pid`: small worlds 242,022 states, damage 64,477, with a person 8,170, over time 20,803 (the last with a `gc.pid`) | It is the only one that goes at the cause: 2.8 to 3.7 s for five captures of 30 MiB, whatever the store has (tried beside 1.4 GiB of packs with 2.56.1 and 1 GiB with 2.34.8), and each such pack has 16 MiB. So the long packings come about seven times less often (computed). The last whole copy is kept beside a damaged one in a pack (18 of 18 rounds with real Git). But it is a second form to keep right, gitregister would delete whole objects itself, which it does nowhere today, and the packing of everything stays. |

**I recommend the third.** A command that finds `lock` busy looks whether `gc.pid` is in the store. It gives up when it has asked for 10 seconds in which there was none, and after 60 seconds in all. After the tenth second in all it says once, on standard error: "the register is being packed; waiting". The automatic `sync` does the same and says nothing. The ten seconds have to begin again when the file goes: the drain keeps the lock for its second note, and for one round if something came meanwhile. A command that counted from its own beginning would give up at just that moment. 60 seconds are enough for about 5 GiB of packs on a quiet machine. A `gc.pid` that a killed `gc` has left does no harm: somebody has the lock all the same, and the command only waits longer for that. It is one place in the code (`ask` in `crates/cli/src/place.rs`), with a second count. It is a change of what a person sees, so it is your decision; point 7 of D102 and point 7 of the packet are written for it and can be left out.

*What it changes in the protocol.* The last request of a drain, after 10 seconds, does not look whether a command waits, so that a command that is stopped keeps nobody away. With a longer wait that request can come beside a command that is well. (It can today, when the drain began to wait first; the model's comment said otherwise, and I corrected it.) If the drain gets the lock then, the command waits for one more round, after which the drain gives way. I ran it with drains that never look: no promise about states or steps fails (187,787 states in the small worlds that have a drain, 12,506 beside damage). `AWaitingCommandGetsItsTurn` then needs that some request of the command finds the lock free, and holds with that.

**Without the third,** the quarter should be a tenth. Then a packing stays under 10 seconds up to about 1.3 GiB of packs (computed), and a store of that size is packed two and a half times as often.

**The fourth is the one to build if stores of more than a GiB turn out to be common.** It is also the only one that helps with Git 2.34, where the replaced copies of a session stay loose for two weeks: it packs those too, 81 MiB into 16. It would need a round of its own: a second limit in `Due.tla`, the new form in `Store.tla`, and an answer to what the next packing of everything does with Git 2.34, which takes these copies out of the packs again.

## The limits, measured

A session that grows from 30 to about 45 MiB (100 captures) or to 39 MiB (60), written as the product writes it, and after each capture a drain that follows the rule. The machine had other work, a load of 3 to 4 on 4 cores.

| Git | Packs before | Limit | Captures | Packings | Each | Together | What had come before each | The store at its peak, and at the end |
|---|---|---|---|---|---|---|---|---|
| 2.56.1 | none | 50 MiB, the quarter | 100 | 45 | 2.2 to 4.7 s | 160 s | 50 to 74 MiB | 111 and 47 MiB |
| 2.56.1 | none | **100 MiB, the quarter** | 100 | 23 | 2.8 to 7.1 s | 112 s | 101 to 129 MiB | 175 and 113 MiB |
| 2.56.1 | none | 200 MiB, the quarter | 100 | 12 | 5.6 to 8.6 s | 88 s | 200 to 223 MiB | 267 and 208 MiB |
| 2.56.1 | 1,024 MiB | **100 MiB, the quarter** | 60 | 5 | 14.1 to 15.0 s | 73 s | 268 to 287 MiB | 1,347 and 1,176 MiB |
| 2.56.1 | 1,024 MiB | 100 MiB alone | 60 | 13 | 8.0 to 10.2 s | 119 s | 101 to 124 MiB | 1,181 and 1,121 MiB |
| 2.34.8 | none | **100 MiB, the quarter** | 100 | 10 | 1.3 to 2.9 s | 24 s | 101 to 358 MiB | 1,998 and 1,998 MiB |
| 2.34.8 | none | 100 MiB alone | 100 | 18 | 1.3 to 4.0 s | 51 s | 101 to 119 MiB | 1,998 and 1,998 MiB |

- **100 MiB.** 50 MiB packs twice as often and spends 160 seconds under the lock in place of 112, to keep the store 64 MiB smaller at its peak. 200 MiB would save 24 seconds more and make the peak 92 MiB higher. Any number between 50 and 200 can be defended, and no promise depends on it. I kept 100, because in a small store a packing then ends within the 10 seconds for which a command waits (7.1 at the most), and with 200 it comes close to them (8.6).
- **The quarter** saves work where packing is dear. With 1 GiB of packs a session that grows makes 5 packings in place of 13, and 73 seconds under the lock in place of 119. It costs that each of them is longer, because more has come by then, and that the store has 166 MiB more at its peak. With Git 2.34 it counts from what stays loose as well, so there are 10 packings in place of 18, and the store is as large with either: there a packing can take away only what the refs reach, which is little of the 2 GB.
- **6,700 and 50** are the numbers of Git itself. What each of them saves is in the table before this section. I would not make them smaller or larger without a reason, and found none.

## Trials with real Git

Synthetic text only, in temporary stores that are gone, with Git 2.56.1 and 2.34.8. "First pass" marks what I did not run again.

**The whole rule as a script** (`real/rule2.py`), with the note and all three numbers, but 10 MiB in place of 100 and captures of about 1 MiB. 120 captures brought 142 MiB of new files with 2.56.1 and 104 MiB with 2.34.8, and in the last row 280 and 243.

| Case | Packings with 2.56.1 | Packings with 2.34.8 |
|---|---|---|
| nothing goes wrong | 13 | 7 |
| from capture 21 on a needed object has no whole copy, so each `gc` ends with 128 | 9, of which 8 failed | 7, of which 6 failed |
| from capture 17 on two of three `gc` are killed | 13, of which 8 were killed | 7, of which 4 were killed |
| two `gc` like that of `repair` in between | 12 | 7 |
| the files have times up to three days back or ahead | 13 | 7 |
| a purge in between takes away most of the store | 13 | 9 |
| the note is lost twice | 13 | 8 |
| with every tenth capture comes a round of 110 objects, which makes a pack at once | 11 | 8 |

Before each packing at least 10.0 MiB had come, but for one after each loss of the note, and some after a `gc` that was killed when its new pack was there beside the old ones (9.7 MiB and that pack; both exceptions are in the words of the promise). And no drain let a store go that was over the limit (not looked at in the rows with `repair` and with the purge). With twelve sessions that grow in turn there were 10 and 7. Without the second note there were 12 in place of 13 in the first row, and the same number everywhere else that I tried it (the first row with 2.34.8, twelve sessions with both).

**A drain that packs only what is loose** (`real/new.py`, `real/newrot.py`; the fourth way above). All names of loose objects go to `git pack-objects`, and when it has ended well these files are deleted. 110 MiB beside 1,415 MiB of packs took 2.8 to 3.3 s with 2.56.1, and 81 MiB beside 966 took 3.3 to 3.7 s with 2.34.8. The new pack had 15 to 16 MiB, nothing was loose afterwards, and `git fsck` was clean. An object that lay whole as a loose file, with a damaged copy in an older pack, could be read afterwards, and after a `git gc` of everything too: a blob, a tree and a commit, three rounds each, both Gits.

**The first packing after the update** (first pass). A store in which a session has grown for long and that was never packed: 1,490 MiB of loose objects took 47.2 s with 2.56.1 and 3.4 s with 2.34.8, and the largest process had 2,376 MiB with 2.56.1. With `pack.windowMemory=100m` it took 27.1 s and 428 MiB, and the pack was no larger (76 MiB in place of 75).

**Memory** (first pass). Git holds several versions of a large transcript at once. With `pack.windowMemory=100m` the packing after some captures needed 256 MiB in place of 563, took half a second longer, and left packs of 51 MiB in place of 33. A limit on the threads did not help. With 2.34.8 there was no difference. Git maps the packs that are there into its memory as well, so its largest process always has about as many MiB as the packs (up to 3.5 GiB in my trials). The system can take these back at any time.

**`--auto`, once it is due** (first pass). Ten captures of 30 MiB: 2.56.1 left 200 of 223 MiB loose, and 2.34.8 left 147 of 164. It packs only what a ref reaches. Packing everything left nothing loose with 2.56.1, and packs of 31 MiB.

**To see whether the store is due.** `git count-objects -v` takes 3 ms in a store of this kind, 35 ms beside 25,600 loose objects and 67 ms beside 51,200. A drain asks once after a write. Before it packs it also asks which loose files are no object. Asked as M4-4a has it (`real/ask.py`, both Gits), that takes 0.1 to 0.2 s with 6,700 loose files, 0.4 to 0.7 s with 25,600, and 0.8 to 1.4 s with 51,200.

**Who writes `config`** (`real/config.py`, both Gits). In a store `git init`, `git config`, `git remote add`, `git maintenance register` and `git fetch --filter` write it. `git fetch` without a filter, `git gc`, `git maintenance run`, `git pack-refs`, `git repack` and `git update-ref` do not.

**Damage** (first pass). Beside a needed object that is missing, cut or no object, a `gc` ends with 128 after at most 0.1 s with 2.56.1 and after at most 1.3 s with 2.34.8 (stores of about 170 and 420 MiB). Beside a file of zeros of which nobody needs the object 2.56.1 needs 0.9 to 1.2 s. So a drain that tried again after every answer would hold the lock only for a moment in a store of this size. It would still write a line in the log each time, and in a large store it would leave an unfinished pack each time (D96, point 7.5).

**A file that is no object, with the older Git** (first pass). §5.1 names only Git 2.56. Git 2.34.8 stops there as well, with the two weeks of a drain, as long as the file is younger than that and no ref needs the object (24 cases with each Git). When a ref needs the object and a pack has it, it gets through and deletes the file.

**The keys** (first pass). An object lay whole as a loose file, and its copy in a pack was damaged; a blob, a tree and a commit, with each Git. In a store with all six keys nothing was lost by `git gc`, also beside a `.keep` and with a threshold in the person's own configuration, by `git gc --auto`, by `git maintenance run` with and without `--auto`, nor by a `git fetch` that a person types. What each key is needed for is in the table above.

**What no key reaches** (first pass). With all six keys these delete the last whole copy too, 3 of 3 with each Git: `git gc --keep-largest-pack`, `git repack -d`, `git repack --geometric=2 -d`, `git prune-packed`, and `git maintenance run --task=loose-objects`. With 2.56.1 `--task=geometric-repack` does as well (3 of 3, and beside a `.keep` 1 of 3); 2.34.8 does not know it. These kept it: `git gc --prune=now`, `git repack -a -d`, `git repack -A -d`, `git maintenance run --task=incremental-repack`, `--schedule=weekly`, and `git multi-pack-index repack`. A person's own `git repack -a -d` is still not to be typed beside a writer (D72).

## For the architect

I changed none of these files; they are protected. The words fit the text of commit `013438b8`, which has those of part 1.

### ARCHITECTURE §5.1, "Leftovers"

Five changes inside the paragraph.

1. In its first sentence, after "the `.tmp-*` files that a killed `git gc` left beside the packs,": "the empty files under `objects/xx/` (below),".
2. In the place of "a drain that is about to pack, which is before every `git gc --auto` of the detached drain, gives it its index first in the same way": "a drain that is about to pack gives it its index first in the same way".
3. In the place of the two sentences from "Beside one Git 2.56 ends a `git gc` with an error" to "And no Git writes a blob or a tree again whose name it has.":

   > Beside one Git 2.56 ends a `git gc` with an error: one that drops what is two weeks old always, and one with `--prune=now` when no ref reaches the object whose name the file has. Git 2.34 does so with the first of the two, as long as the file is younger than two weeks and no ref reaches that object. And no Git writes a blob or a tree again whose name it has. *An empty one* shows it by its size. So whoever holds `lock` removes it with the other leftovers before it writes, and whoever is about to run a `git fetch` into the store (`sync`, `fetch`, `transcript --fetch`) removes all leftovers before that as well. Otherwise a capture over it is called written and cannot be read, and Git ends the fetch with an error, each time again (DECISIONS D96, point 10).

4. In the place of "and each removal that takes objects away, right before its `git gc`, remove such a file": "each removal that takes objects away and each drain that packs, right before their `git gc`, remove such a file". And after "When Git cannot be asked at all, the command ends there with status 2": "(a drain packs nothing then, and the log gets a line)".
5. In the place of "the `gc` of a plain `repair` prunes nothing there and gets through beside it": "the `gc` of a plain `repair` and that of a drain prune nothing there and get through beside it". It holds for an empty file too: without locks no other writer removes one.

### ARCHITECTURE §5.1, "Packing"

It replaces both paragraphs, from "**Packing** (DECISIONS D30)." to "the documentation of the store says so (M7-3).".

> **Packing** (DECISIONS D30, D96, D102; models `store/Store.tla` and `store/Due.tla`). Git's automatic maintenance is off in the store (§7.1), so that no Git starts a background process inside somebody's commit, and each write adds a few loose objects (six for one link). The detached drain packs (the one a hook starts; a drain that a command runs before it reads does not): after it has written, once in its run, while it holds `lock`, and only when no command waits for that. It packs when the store is *due*. `git count-objects -v` says how many loose objects (`count`) and packs (`packs`) the store has, and how many KiB they take together (`size` and `size-pack`). The note `state/packed` (§4.5) has the same three numbers as they were when a drain last packed the store. The store is due when it has more than 6,700 loose objects more than the note says, or more than 50 packs more, or more than 100 MiB more that are also more than a quarter of the KiB in the note. The size counts because a transcript is one object, and each capture of a session that grows stores all of it again. What was there at the last packing does not count, because much of it can stay as it is whatever is done: with Git 2.34 all that no ref reaches, as loose objects for two weeks, and with any Git everything as long as a `git gc` stops at some damage. A drain that went by all that lies there would pack after every answer of an agent.
>
> A drain that packs does this, all under `lock`. (1) It writes the note with the numbers of now. The note comes first, so that a `git gc` that fails or is killed is tried again when the store is due again, and not after the next answer. When it cannot be written, nothing is packed. (2) It writes the keys below into the store's `config` where one is missing. (3) It gives a pack without its index its index, and packs nothing beside one that can get none ("Leftovers"). (4) It removes the loose files that are no object ("Leftovers"). (5) It runs the same `git gc` as `repair`, in its own foreground. (6) Whatever became of these, it writes the note again, with the numbers of then. When one of the steps fails, the log gets a line. A drain that finds the store not due writes the note only when one of the numbers is lower now than in it, because `repair`, a removal or a person has made the store smaller since: it lowers those numbers, and what comes after that counts. A note that is not there or is damaged counts as three zeros. Beside one of a newer version nothing is packed, and it is left as it is. Nobody else writes the note, and no clock is asked. `repair` packs whenever there is something to pack, whether the store is due or not. No command that a person waits for packs, and with locks every removal here prunes on its own (§5.6), and so does `transcript --fetch` for what it brought and does not keep (§5.5).
>
> Every `git gc` of gitregister puts everything into one pack, and what no ref reaches into a second one, where it stays for two weeks (Git 2.34 leaves that as loose objects). None has `--auto`, and each has `repack.packKeptObjects=true` on its command line. In every other form Git goes by names: it leaves out what a pack with a `.keep` file has, or with `--auto` what any pack has, and at its end it deletes the loose copies of all that a pack has. Where the copy in the pack is a damaged one, that was the last whole one (DECISIONS D96, point 9). So the time under `lock` grows with the store: about eleven seconds for each GiB of packs on a quiet machine, once a quarter of that has come. Hooks never wait for it, and the quarter keeps it rare in a large store.
>
> The store's own `config` has six keys for a Git that gitregister does not start (DECISIONS D72, D96 point 10, D102; D27 stays for the commands it does start). `gc.pruneExpire=never`: a person's `git gc` beside a writer drops no object that the writer found and did not write again (an import that runs a second time, more than two weeks after it was killed, would otherwise move the ledger to a commit that is gone). `gc.packRefs=false`: it does not pack the refs (its `pack-refs` holds the lock file of a ref that a writer removes as a leftover, and then puts the ledger back to its old value after the writer said "written"). The other four keep a person's Git from packing by names: `repack.packKeptObjects=true` for a `git gc` beside a pack with a `.keep` file; `gc.bigPackThreshold=0` for one of a person whose own configuration has such a threshold; `gc.auto=0` for `git gc --auto`, `git maintenance run --auto` and the `gc` that Git starts by itself after a `git fetch` typed in the store; `maintenance.strategy=gc` for the `git maintenance run` of a newer Git, which would pack the refs as well. gitregister's own `gc` gives its values on the command line: `repack.packKeptObjects=true`, the two weeks and `gc.packRefs=true`, and `false` for the two that `repair --nothing-running` runs without locks (under `refs/register/ledger.lock` the `pack-refs` of a gc fails, and Git 2.34.8 then removes nothing); on a file system without locks it prunes nothing, but for the one that `repair --nothing-running` runs under `refs/register/ledger.lock`, which prunes at once. The keys are written when the store is made, and `init`, `repair` and a drain that is about to pack write them into a store that lacks one of them (a store that an older version made would otherwise have none until a person ran one of the two). They are written by gitregister itself: the `config` file is read, changed and replaced whole by a rename, under `lock`. A `git config` that is killed leaves `config.lock` and then refuses every later one; `doctor` names such a file and `repair --nothing-running` removes it.
>
> What a person must not type in the store, and the documentation of the store says so (M7-3): `git repack` in any form, `git prune-packed`, `git gc --keep-largest-pack` and `git maintenance run --task=…`, because they go by names whatever `config` says, or look at no `gc.pid` (`git repack -a -d`). And, while gitregister can be at work, `git pack-refs`, which looks at no `gc.pid` either, and `git gc --prune=now`, which drops young objects too.

### ARCHITECTURE §5.1, the wait for the lock (only with point 7 of D102)

After the first sentence of the paragraph that begins "A command that a person runs waits up to 10 seconds for `lock`":

> Only the seconds count in which the store has no `gc.pid`: each time that the command finds one there, its 10 seconds begin again, up to 60 seconds in all, because a drain, `repair` or a removal packs then and the time for that grows with the store. (They begin again and do not go on, because a drain has `lock` for a moment longer than its `git gc`: for its note, and for one round when something came meanwhile.) After the tenth second in all it says once, on standard error, "the register is being packed; waiting" (DECISIONS D102, point 7). The automatic sync waits as long and says nothing. A command that reads, and drains the queue before that, keeps the 10 seconds, and so does a drain.

### ARCHITECTURE §4.5

In the list of `state/`, after the line `tried`:

> ```
> packed                      how many loose objects, packs and KiB the store had when a drain last packed it (§5.1, "Packing")
> ```

### FORMATS §6

In the table of the state files, after the row `tried`:

> | `packed` | `state/packed` | What the store had when a drain last packed it (ARCHITECTURE §5.1, "Packing"), as `git count-objects -v` counts. `loose` (its `count`: the loose objects), `packs` (its `packs`) and `kib` (its `size` and `size-pack` together, in KiB), each an integer from 0. Only the drain of a hook writes it: before it packs the store, after that, and when one of the numbers is lower now. A file that is missing or damaged counts as three zeros; beside one of a newer version no drain packs |

And for `states` in `vectors/local.json`. I made the bytes with a script whose encoding gives the bytes of all eight values that `states.accepted` has today.

> ```
> accepted  "what the store had when a drain last packed it"
>           {"t":"packed","v":1,"loose":412,"packs":2,"kib":118342}
>           7b226b6962223a3131383334322c226c6f6f7365223a3431322c227061636b73223a322c2274223a227061636b6564222c2276223a317d
> accepted  "an empty store"
>           {"t":"packed","v":1,"loose":0,"packs":0,"kib":0}
>           7b226b6962223a302c226c6f6f7365223a302c227061636b73223a302c2274223a227061636b6564222c2276223a317d
> refused   "a number below zero"
>           7b226b6962223a3131383334322c226c6f6f7365223a2d312c227061636b73223a322c2274223a227061636b6564222c2276223a317d
> refused   "a number that is not there"
>           7b226c6f6f7365223a3431322c227061636b73223a322c2274223a227061636b6564222c2276223a317d
> refused   "a key that nobody knows"
>           7b226174223a313736363433303030302c226b6962223a3131383334322c226c6f6f7365223a3431322c227061636b73223a322c2274223a227061636b6564222c2276223a317d
> ```

### Packet M7-3

The packet that writes the documentation of the store gets the longer list of commands that a person must not type there (the last paragraph of "Packing" above). "The lock covers Git" and "The order of `repair`" in §5.1 stay as they are.

### DECISIONS D30

After "runs `git gc --auto` in the store with fixed thresholds and no detaching.": "(Replaced by D102: one form of `git gc` for all, and the drain sees for itself when the store is due.)"

### DECISIONS D96, point 7.2

In the place of "A drain leaves such a file; `doctor` names it.": "So does a drain that packs, right before its `git gc`, where it has the lock (point 9 c; D102). Any other writer leaves such a file, unless it is empty (point 10), and `doctor` names it."

### DECISIONS D102

> ## D102. One form of `git gc` for all, and a drain packs by how much more there is than at the last packing (2026-12-28) — takes the place of the measures of D30, and builds D96, points 9 and 10
>
> **Context.** A drain packs with `git gc --auto`. D96, point 9, found that this form goes by names and can delete the last whole copy of an object, and left open by what a drain then sees that packing is due. "Git's own measures" are a number of objects and a number of packs. They say nothing about size, and each capture of a session that grows stores a whole new copy: 13 captures of 30 MiB left 190 MB (M7-1, finding 9), and an agent's Stop hook captures after every answer. Against packing by size stands the time: packing everything holds the lock for about eleven seconds for each GiB of packs when a quarter of that has come, and a command gives up after 10.
>
> **Decision** (round 7c, part 2, of the model `store`, in two passes; the rule is the text of `Store.tla` and of the new `Due.tla`).
> 1. *One form.* Every `git gc` of gitregister packs everything and has `repack.packKeptObjects=true` on its command line. A drain never uses `--auto`.
> 2. *When a drain is due.* When it has written, no command waits for the lock, and the store has more than a note says by more than 6,700 loose objects, or more than 50 packs, or more than 100 MiB in loose objects and packs together that are also more than a quarter of what the note says. `git count-objects -v` says what the store has. It takes the place of the `git gc --auto` that a drain runs today, so no more Git is started than now.
> 3. *The note* is `state/packed`: the three numbers as they were when a drain last packed the store. A drain that is due writes it before anything else that belongs to packing, and again when that has ended, well or not. When it cannot be written, nothing is packed. So a `gc` that fails, that is killed, or that leaves much as it was is not tried again after the next answer. It is tried again when as much has come once more.
> 4. *A drain that is not due lowers what is lower.* `repair`, a removal or a person can make the store smaller, and none of them writes the note. Without this, what comes after them would not count until the store is as large as before. A lost note counts as three zeros, which costs one packing.
> 5. *What goes first.* Whoever holds the lock removes empty files under `objects/xx/` before it writes, and all leftovers before every `git fetch` into the store (D96, point 10). A drain that packs removes the files that are no object right before its `gc` (D96, point 9 c).
> 6. *Six keys in the store's own `config`:* the two of D72, the two of D96, point 10, and `gc.auto=0` and `maintenance.strategy=gc`.
> 7. *A command waits for a packing.* A command that writes, and the automatic sync, give up when they have asked for the lock for 10 seconds in which the store had no `gc.pid`, and after 60 seconds in all.
>
> **Numbers** (synthetic sessions, real Git, a machine with other work on it). In 100 captures of a session that grows from 30 to 45 MiB a drain packs 23 times with Git 2.56, for 2.8 to 7.1 s each, and the store has 175 MiB at the most. In a store that has 1 GiB of packs already it packs 5 times in 60 captures, for 14 to 15 s each; without the quarter that would be 13 times, for 8 to 10 s. With Git 2.34 it packs 10 times in 100 captures, for 1.3 to 2.9 s.
>
> **What it costs.** The time under the lock, in the background. By point 7 a person who types a command then can wait for up to a minute, and is told why. One file more in `state/`, with a line in FORMATS. A store may have up to a quarter of its size, or 100 MiB, that is not packed yet. Git 2.34 keeps what no ref reaches as loose objects for two weeks, so there a growing session still leaves about 2 GB, whatever a drain does. The first drain after the update has no note, so it packs once every store that is over a limit, and that can take long (47 s for 1.5 GB of loose objects on a busy machine).
>
> **Alternatives.** (All but the last two were run as changes of the model.) *Everything that the store has, or all its loose objects, above a limit:* due again right after each packing with Git 2.34 (94 packings in 100 captures), and with any Git when each `gc` stops at some damage. *The time of a file in place of the note* (the first pass: that of the store's `config`; what is later has come): needs a rule for times that are later than now, and with each such rule some clock keeps the store from being packed or has it packed at every drain. Also others write that file. *The time of the oldest pack,* or *a note after success only:* holds as long as nothing goes wrong, and packs at every drain beside damage. *No second note:* nearly as good, one capture later each time; a `gc` of Git 2.34 that brings much out of the packs would count as if it had come. *`git gc --auto` as long as `git count-objects -v` says `prune-packable: 0`:* loses nothing. It packs only what a ref reaches, so ten captures of 30 MiB left 200 of 223 MiB loose, and it would be a second form to keep right. *For point 7, a drain that ends its own `gc` when a command waits:* loses nothing either. But the work is lost each time, `std` cannot end the children of `git gc`, which have the lock, and a busy store would never be packed. *For point 7, a `gc` of the drain without the lock, like that of a person:* loses nothing, but may drop nothing that is old, and every writer beside it makes it fail. *A drain that packs only what is loose, by name, and then deletes just those files:* loses nothing, takes about 3 s for 110 MiB whatever the store has, and makes the long packings about seven times rarer. It is the way to go if stores of more than a GiB are common. But it is a second form, gitregister would delete whole objects itself, and everything has to be packed at times all the same. *`git repack --geometric`:* goes by names (D96, point 9). *No limit in objects:* the size would stand in for it, later.
>
> **Not closed.** Commands that a person types and that go by names whatever `config` says (§5.1). One packing too early after a `gc` that made the store larger (one of Git 2.34 that no drain ran, or one that was killed when its new pack was there). A `state/` in which nobody can write, or a note of a newer version: no drain packs then, and `repair` does. A file system that says of no file how many blocks it has: there the size of loose objects does not count, and their number does.

### `verification/models.txt`

Three configurations have no line yet, and until they have one `scripts/qa/tla.sh fast` stops ("configurations without a line"). The nine lines below are for all configurations in `verification/models/store`. They replace the six that are there, which are those of part 1. The promise `ACommandFailsForAReason` is new in the four without `.ends`, and `AsMuchAgainMakesItDue` in that of `Due.cfg`. The least number of `Store.ends.full.cfg` goes *down*, because its worlds are now in three files. The least numbers are a little below what the runs found. I tried these lines with `scripts/qa/tla.sh fast` in a copy that has the models of the store and nothing else: every configuration has its line, and the four fast ones pass.

```
fast verification/models/store/Store.tla Store.cfg 190500 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing ACommandFailsForAReason AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards ARefOfOthersIsLeftToThem APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
fast verification/models/store/Store.tla Store.purge.cfg 391900 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted WhatOthersNamedIsNeverDeleted FinishedHereIsGone WhatIsRefusedIsGone TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing ACommandFailsForAReason AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs OneRepairIsEnough RepairLeavesNothingUnfinished TheLastTraceStays AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards ARefOfOthersIsLeftToThem APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
fast verification/models/store/Store.tla Store.ends.cfg 30800 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp APurgeIsFinished AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
fast verification/models/store/Due.tla Due.cfg 4600 TypeOK AsMuchAgainMakesItDue NothingIsPackedForNothing AStoreThatGrowsIsPacked
full verification/models/store/Store.tla Store.full.cfg 2760000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing ACommandFailsForAReason AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards ARefOfOthersIsLeftToThem APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
full verification/models/store/Store.tla Store.purge.full.cfg 11220000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted WhatOthersNamedIsNeverDeleted FinishedHereIsGone WhatIsRefusedIsGone TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing ACommandFailsForAReason AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs OneRepairIsEnough RepairLeavesNothingUnfinished TheLastTraceStays AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards ARefOfOthersIsLeftToThem APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
full verification/models/store/Store.tla Store.ends.full.cfg 261900 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp APurgeIsFinished AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
full verification/models/store/Store.tla Store.ends.purge.full.cfg 289300 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp APurgeIsFinished AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
full verification/models/store/Store.tla Store.ends.damage.full.cfg 98000 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp APurgeIsFinished AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
```

### What needs your word

1. **D102, and with it the note `state/packed`:** a line in §4.5, a row in FORMATS §6 and its vectors. The words are above.
2. **Whether a command waits up to 60 seconds for a packing** (point 7 of D102). I recommend it. Without it nothing is lost: a command says "try again" beside a packing in a store of more than about 850 MiB. If you do not take it, make the quarter a tenth. The other three ways are in "How long the lock is held"; the fourth is worth a round of its own if you expect stores of more than a GiB.
3. **The numbers.** 100 MiB and the quarter are mine, and measured now ("The limits, measured"). They are constants in one file.
4. **Whether a drain clears files that are no object** (D96, point 9 c). It saves no object. Without it no drain packs a store with such a file with Git 2.56 until a person runs `repair`, and the log gets a line each time that it is due. `doctor` names the file. I recommend to keep it, because the purge already builds the question to Git; if you drop it, `AStoreThatGrowsIsPacked` and the second part of `ADrainCanPack` get an exception for such a file.
5. **`pack.windowMemory=100m` on the command line of `Store::pack`.** The first pass recommends it, and I agree. The packing of a store that was never packed took 2.4 GB of memory without it, on a machine or in a container on which an agent is at work, and 0.4 GB with it, in less time. In a store that has been packed before it saves no time (the same, or up to 2 seconds more), and it can cost larger packs (51 MiB in place of 33 in one trial). It is the `gc` of `repair` too, so it is not only a matter of M3-23. For the model it is nothing new.
6. **Two weeks with a Git that has no `gc.cruftPacks`** (before 2.37). There finding 9 of M7-1 stays as it is: 100 captures leave 2 GB for two weeks, because Git keeps each replaced copy as a loose object. A shorter time for the drain's `gc` with such a Git, a day for example, would end that. With the lock nobody else needs these objects, and `purge` drops them at once today. (The fourth way of "How long the lock is held" would make 16 MiB of 81 there.) But D30 promises a person two weeks, so it is your decision, and it is not in the words.
7. **What `doctor` says of loose objects.** It warns from 27 files in `objects/17` and advises `repair`. With Git 2.34 that advice can be of no use for two weeks. I recommend that it asks the drain's rule in place of that. It is a change of what a command prints, so the packet has it as an option.

## For packet M3-23

The packet does not exist yet. This is its whole text, for `docs/plan/tasks/M3-23-packing.md`. It needs D102 and the words for §4.5, §5.1 and FORMATS §6 above in the tree first.

> # M3-23-packing: a drain packs everything, and only when it is worth it
> Milestone: M3 (hardening of the drain)    Agent: implementer    Depends on: `M4-4a` with its point 10 (the question which loose files are no object, and `repack.packKeptObjects=true` in `Store::pack`), `M2-9` (the keys of the store's `config`, and the index that a drain gives a pack)
>
> ## Goal
> A drain can no longer delete the last whole copy of an object, and a store into which large sessions are captured stays small, without packing after every answer of an agent.
>
> ## Requirements
> REQ-STORE-007 (what was reported is never lost), REQ-CAPTURE-008 and REQ-NFR-004 (no hook waits, the drain fails open), REQ-INST-006 (what a killed writer left is put in order).
>
> ## Model
> `verification/models/store/Due.tla` (when a drain packs) and `verification/models/store/Store.tla` (what it does then). Decisions: D102, D96 points 7, 9 and 10. Each step that this packet builds is a step there:
>
> | In the code | In the model |
> |---|---|
> | the drain asks whether the store is due | `Due`: `IsDue`, `Decides` |
> | a command waits, or the note cannot be written: nothing is packed | `Due`: `GivesWay`; `Store`: `SkipGc` |
> | the note before, and the note after | `Due`: `Decides`, `NotesAgain` |
> | a number that is lower now is lowered in the note | `Due`: `Decides`, when the store is not due |
> | the second note cannot be written: the first one stands | `Due`: `IsKilledThen` |
> | a note that is not there, or damaged | `Due`: `LosesNote` |
> | the keys, where one is missing | `Store`: `WriteKeys` |
> | an index for a pack that has none | `Store`: `GiveIndexes` |
> | which loose files are no object, and their removal | `Store`: `AsksFiles`, `ClearsFiles`; `Due`: `Clears` |
> | the one `git gc` | `Store`: `StartGc` to `GcEnds`, `GcFails` |
> | empty files go with the other leftovers | `Store`: `Look`, `Remove` |
> | `sync` and `fetch` remove leftovers before their `git fetch` | `Store`: `Look`, `Remove`, as "tidy" and "tidying" |
> | a command gives up its wait at some time | `Store`: `GiveUp` |
>
> The property tests carry `NothingIsPackedForNothing`, `AsMuchAgainMakesItDue`, `AStoreThatGrowsIsPacked` (`Due`), and `ADrainCanPack`, `WhatIsNeededIsNeverDeleted`, `RefsNameWhatIsThere` and `ACommandFailsForAReason` (`Store`), each with `// model: <module>.<name>`. If the code needs a step that the model does not have, stop and say so.
>
> ## Design
> ARCHITECTURE §5.1 "Leftovers" and "Packing", §4.5; FORMATS §6, `packed`.
> 1. **The note, pure, in `core`** (`crates/core/src/drain/packed.rs`): a state file like `Tried`, with the type `packed` and three numbers, `loose`, `packs` and `kib`. `packed` joins the types that `state.rs` knows. Two questions, each about the note and the numbers of now. *Is the store due?* When `loose` is more than 6,700 higher, or `packs` more than 50 higher, or `kib` more than 102,400 higher and that difference is also more than a quarter of the note's `kib`. "More than" means more than: at exactly 6,700, 50 or 102,400 it is not due. *What does the note say after a look that found the store not due?* Of each number the smaller of the two, or nothing when none is smaller.
> 2. **The look, in `host`** (`store_io/pack.rs`): `git count-objects -v` in the store, once, as `Store::pack` asks it today; from it `count`, `packs`, and `size` and `size-pack` together. A line that is missing or no number is an error. `Store::pack` uses the same function.
> 3. **`pack` in `crates/cli/src/drain.rs`**, called where it is called today (after a write, once in a turn, not when a command waits, never in a drain that a command runs). It reads the note: not there or damaged is three zeros. When it is of a newer version, or cannot be read for another reason, nothing is packed; only the second gets a line in the log. It looks (2). When the store is not due, it writes the note if a number is lower, and is done. When it is due, in this order: write the note; the keys, where one is missing (`M2-9`); an index for each pack that has none, and stop beside one that can get none (`M2-9`); remove the loose files that are no object, with the function of `M4-4a`, point 10, where there are locks; `Store::pack`. Whatever fails ends it there with one `drain-pack` line in the log, as today. Once the first note is written, look again and write the note at the end, also after a failure; when that does not work, the first note stands and the log gets a line. The note is written as `state/tried` is (`write_unsynced`). The arguments with `--auto` go.
> 4. **Empty files** (`store_io/leftovers.rs`): a file under `objects/<2 hex>/` with the name of a loose object and a size of 0 is a new kind of leftover, and `tidy` removes it before anything is written. It has a fixed name, so without locks it stays, and only `tidy_undisturbed` removes it. It is not one of the lock files for which a write without locks stops (`stays` in `tidy_and_find`).
> 5. **Before every `git fetch` into the store** the same `tidy` runs, under the lock (`crates/host/src/transport/fetch.rs`; `sync`, `fetch` and `transcript --fetch` call it). Today nothing tidies there.
> 6. *Option, if the architect takes it:* `doctor` asks the rule of 1 and 2 in place of the number of files in `objects/17`. When the store is due it says "about 210 MiB have come since the store was last packed; the next capture packs them" and advises nothing. "packed well enough" stays.
> 7. *Option, if the architect takes point 7 of D102:* a command that writes, and the automatic sync, give up after 10 seconds without a `gc.pid` in the store, and after 60 seconds in all. They look for the file with each request that finds `lock` busy, and each time it is there the 10 seconds begin again. So whoever waits still has 10 seconds when the `git gc` has ended, in which the drain writes its note and may do one more round. After the tenth second in all a command says once, on standard error, "the register is being packed; waiting". A drain, and a command that drains before it reads, keep their 10 seconds (`Purpose::Answer` in `drain.rs` asks through the same function today). The place is `ask` in `crates/cli/src/place.rs`.
>
> The implementer's choice: names in the code, and how a test makes a store due (three ways that need no large store: 51 small packs, one blob of 101 MiB, or an answer to `git count-objects` in the test machine `Disturbed`).
>
> **The words.** `repair` and `doctor` count an empty file under "unfinished file", so nothing new is printed. The log keeps its one word, `drain-pack`.
>
> ## Files
> May create or change: `crates/core/src/drain/{packed,state,mod}.rs`, `crates/core/tests/drain/{due,main,vectors}.rs`, `crates/host/src/store_io/{pack,leftovers,apply}.rs`, `crates/host/src/transport/fetch.rs`, `crates/host/tests/store/**`, `crates/cli/src/drain.rs`, `crates/cli/tests/cli/**`, with point 6 `crates/cli/src/doctor/{facts,checks}.rs`, with point 7 `crates/cli/src/place.rs` and its callers; `docs/plan/reports/M3-23-packing.md`.
> Must not change: `Store::pack`'s arguments for Git, but for `pack.windowMemory` if the architect takes it; the order of the drain's other steps.
>
> ## Tests that change
> All in `crates/cli/tests/cli/drain/leftovers.rs`.
>
> | Test | Why |
> |---|---|
> | `a_store_with_many_loose_objects_is_packed` | It plants 30 objects in `objects/17`, because Git takes that directory for the 256th part. Now all are counted. |
> | `a_store_is_not_packed_while_a_command_waits` | The same helper, `plant_many`. |
> | `a_failure_to_pack_is_logged_and_changes_nothing_else` | The drain starts no `gc` when the store is not due, so the store has to be due. |
>
> ## New tests, by name
> All that start Git run with both Gits. Those with real Git and no other place are in the new file `crates/cli/tests/cli/drain/due.rs`.
>
> | Test | Where | What it holds |
> |---|---|---|
> | `a_store_is_due_by_each_limit_alone` | `crates/core/tests/drain/due.rs` | each limit at its edge, and the quarter; three zeros |
> | `a_drain_packs_again_only_when_as_much_has_come` | the same file, generated: captures, packings that fail, are killed or get through, that make the store smaller or larger, a `repair` in between, a note that is lost or cannot be written, in any order | `NothingIsPackedForNothing` |
> | `as_much_again_makes_the_store_due` | the same runs | `AsMuchAgainMakesItDue` |
> | `a_store_that_grows_is_packed_at_last` | the same runs; at the end hooks go on | `AStoreThatGrowsIsPacked` |
> | the vectors of `packed` | `crates/core/tests/drain/vectors.rs` | FORMATS §6 |
> | `a_session_that_grows_is_packed_by_its_size` | `due.rs` with real Git | few objects, more than 100 MiB; and that a round of 100 objects, which makes a pack at once, counts with its size |
> | `a_gc_that_fails_is_not_tried_after_the_next_answer` | the same | beside a needed object that is gone: one try, one line in the log, none after the next capture, and a second try when as much has come again |
> | `what_stays_loose_does_not_make_the_store_due` | the same | with the older Git: after a packing that leaves more than a limit loose, the next drain packs nothing |
> | `what_comes_after_a_repair_counts` | the same | `repair` makes the store smaller; from the next drain on as much as the limit makes it due |
> | `nothing_is_packed_when_the_note_cannot_be_written` | the same | no `gc`, no key written, one line in the log |
> | `a_damaged_note_is_none_and_a_newer_one_is_left_alone` | the same | damaged: a store over a limit is packed once, and the note is right afterwards; newer: no `gc`, and the file byte for byte as before |
> | `a_drain_that_is_not_due_only_counts` | the same | one `git count-objects`, no `gc`, nothing written |
> | `a_drain_that_packs_keeps_the_last_whole_copy` | the same | `WhatIsNeededIsNeverDeleted`, `RefsNameWhatIsThere`: a damaged copy in a pack, a whole loose one |
> | `a_drain_that_packs_removes_what_is_no_object` | the same | the second part of `ADrainCanPack` |
> | `a_kept_pack_costs_no_whole_copy`, its half for a drain | `crates/cli/tests/cli/repair.rs` | `WhatIsNeededIsNeverDeleted` |
> | `a_write_over_an_empty_file_can_be_read` | `crates/host/tests/store/leftovers.rs`, and once for each program in `crates/cli/tests/cli/`: `import`, `link`, a hook's drain, the drain of `repair`, `purge` | `RefsNameWhatIsThere`: the empty file has the name of the blob, the tree or the commit that is written next |
> | `a_fetch_beside_an_empty_file_gets_through` | `crates/cli/tests/cli/fetch/`, `sync/`, and for `transcript --fetch` | `ACommandFailsForAReason` |
> | `an_empty_file_waits_for_the_word_without_locks` | `crates/host/tests/store/leftovers.rs` | it stays for every other writer, and that writer goes on |
> | `no_kill_makes_a_later_command_fail` | `crates/cli/tests/cli/interrupted.rs` | `ACommandFailsForAReason`: a command killed at each step, then each command once |
> | with point 7: `a_command_waits_for_a_packing` | `crates/cli/tests/cli/drain/turns.rs`, with the clock of the test | beside a `gc.pid` it asks for more than 10 seconds and says so once; when the file goes it asks for 10 seconds more; beside one that stays it gives up after 60, and without one after 10; a reader does after 10 in both cases |
>
> ## Acceptance
> 1. The tests above, those with Git with both Gits; each is red with its part taken out.
> 2. By hand, with the built binary and each Git: ten captures of a growing 30 MiB session. The report says how large the store was after each, how often a drain packed, for how long, and what `state/packed` said.
> 3. The same with the last copy of a needed object cut in half after the second capture: one line `drain-pack` in the log for each 100 MiB, and no `gc` in between.
> 4. A drain that finds nothing to write starts no Git for all this, and one that writes starts as many as before (`git count-objects` takes the place of `git gc --auto`).
> 5. `scripts/gate fast` passes.
>
> ## Out of scope
> How long one packing takes: it is as long as the store is large, and an event that comes meanwhile waits for the drain to look again, as today. Two weeks for a Git without `gc.cruftPacks`. A damaged file that is not empty under the name of what is written next (M7-5, item 124).

## For packet M2-9

Its section "After round 7b" speaks of two more keys and waits for this round. In its place:

> ## After round 7c of the model (2026-12-28): six keys (DECISIONS D96 point 10, D102)
> The store's own `config` gets four keys beside the two of D72: `repack.packKeptObjects=true`, `gc.bigPackThreshold=0`, `gc.auto=0` and `maintenance.strategy=gc`. They are written where the two are written, all in one replacement of the file. A store that lacks any of the six gets all of them, from `init`, from `repair` and from a drain that is about to pack. Where none is missing nothing is written. Other lines of the file stay as they are.

And three places above it:

- *Design 2*: "gets `gc.pruneExpire=never` and `gc.packRefs=false`" becomes "gets the six keys of §5.1, "Packing"".
- *"After round 2", point 2*: "first writes the two keys into a store that lacks them" becomes "first writes the six keys into a store that lacks one of them".
- *Acceptance 3*: "gets the two keys" becomes "gets the six keys". When `M3-23` has landed, a drain is about to pack only when the store is due, so the test has to make it due.

New tests, both Gits, in `crates/cli/tests/cli/repair.rs`:

| Test | What it holds |
|---|---|
| `a_persons_git_keeps_the_last_whole_copy` | `WhatIsNeededIsNeverDeleted` beside a damaged copy in a pack and a whole loose one: `git gc`, that beside a `.keep`, that with `gc.bigPackThreshold` in the person's own configuration, `git gc --auto`, `git maintenance run` with and without `--auto`, a typed `git fetch`. Without the key that it is for each case has to fail. |
| `a_store_that_lacks_one_key_gets_it` | each key taken out in turn; the other lines of the file stay |
| `a_persons_maintenance_packs_no_refs` | rule 4 of D72 with `git maintenance run` of the newer Git |

`git maintenance register`, typed in the store, leaves our six keys as they are and adds `maintenance.auto=false` (tried with both Gits), so a machine with scheduled maintenance keeps the whole copy too.

## The long configuration is split, and no world is lost

`Store.ends.full.cfg` took 3,669 s with the text of part 1, and a line of the full gate has 3,600. There are three now, each with `TypeOK` and the same ten promises over time:

| Configuration | Its worlds | How many | Distinct states | Time |
|---|---|---|---|---|
| `Store.ends.full.cfg` | `LongWorlds`: all small worlds, two without locks, three with two kills | 18 | 261,929 | 1,081 s |
| `Store.ends.purge.full.cfg` | `LongRemovals`: the removals | 23 | 289,308 | 1,289 s |
| `Store.ends.damage.full.cfg` | `LongDamage`: damaged copies, refs of others, and the removals that `Store.ends.cfg` has as well | 46 | 98,271 | 779 s, with pauses |

*Why the three promise what the one promised.* No step leads from one world into another: `Next` begins with `w' = w`, and each fairness condition is about steps with `w' = w`. So whatever a run over many worlds finds, a run over the one world of that trace finds too.

*How it was checked.* The second pass did it again with scripts of its own (`worlds/`), and for all six sets, not for the long one alone. TLC printed the worlds and the first states of each set, from the text before this round (`85ef4a61`) and from today's, and a script compared them field by field.

| Set | Configuration | Worlds at `85ef4a61` | Worlds today |
|---|---|---|---|
| `SmallWorlds` | `Store.cfg` | 13 | the same 13 |
| `LargeWorlds` | `Store.full.cfg` | 23 | the same 23 |
| `SmallRemovals` | `Store.purge.cfg` | 69 | these and 12 more |
| `LargeRemovals` | `Store.purge.full.cfg` | 216 | these and 12 more |
| `SmallestOfAll` | `Store.ends.cfg` | 19 | the same 19 |
| `LongOfAll`, now the three above | `Store.ends.full.cfg` | 75 | these and 12 more, each in exactly one of the three |

Every old world is there with the same value in each field, and with the same first states. The one new field, `kept`, is `FALSE` in all of them. The 12 are the new ones of the packing.

*The promises.* Of those at `85ef4a61` two have another text today, and neither is weaker. `ADrainCanPack` looks at one moment more (right before the `git gc`, when the files that are no object are gone), names the question about these files among the steps with which the drain goes on, and has a second part. `TypeOK` knows the new steps. `ACommandFailsForAReason` is new. No configuration has lost a promise.

## What changed

In `verification/models/store/`, both passes together:

- `Store.tla`. How a `git gc` packs is there now: "all" reads whichever copy is whole; the other forms leave out by name what a pack has. gitregister's own `gc` packs all, and that of a person does so when the store has the keys. A drain that packs removes the files that are no object right before its `gc`. Whoever has the lock removes empty files before it writes, and a `sync` removes every leftover before its `git fetch`. New are the promise `ACommandFailsForAReason`, a second part of `ADrainCanPack`, 12 worlds (`RottenWorlds`, `EmptyWorlds`), and the sets for the split. *Of these, the second pass changed* the step before the `git fetch` ("tidy", "tidying"), `ACommandFailsForAReason`, and the moment that `ADrainCanPack` looks at. And in the header it ran each row again whose world has a `sync`, because that has two steps more now: nine numbers are new.
- `Due.tla` and `Due.cfg`: new in this round. The second pass wrote them anew for the note.
- `Store.cfg`, `Store.full.cfg`, `Store.purge.cfg`, `Store.purge.full.cfg`: the new promise, now among the properties. `Store.ends.full.cfg`: only the small worlds. `Store.ends.purge.full.cfg` and `Store.ends.damage.full.cfg`: new.

Elsewhere:

- `verification/models/README.md`: a row for `ACommandFailsForAReason`, three for `Due.tla`, and new clauses or tests in the rows that points 7, 9 and 10 of D96 touch. All names of tests are those of the packet above.
- This report. This section is new, and everything below it is as it was. Two parts of that are out of date: "State at the pause" and the appendix with the unfinished patch. The first pass had taken them out, and the merge with `main` brought them back. You can delete both, and `docs/plan/kit/model-store-r7c/` with them; `docs/plan/HANDOFF.md`, `docs/plan/CLOUD.md` and `docs/plan/kit/README.md` still point there. What the report of round 7b says about D96, points 9 and 10, is settled by this round.

Nothing else in the tree: no product code, no test, nothing under `docs/spec`, and not `verification/models.txt`.

## Evidence

TLC 2.19 from the dev shell, through `scripts/qa/tla.sh one`, two workers, on the cloud machine (4 cores), one run of mine at a time. The trials with Git ran beside it for the most part.

**The configurations.** `Store.tla` without its comments has the sha256 `e2f121fa6fb5`, `Due.tla` has `19046e5925c3`.

| Configuration | Gate | Distinct states | Depth | Time | Result |
|---|---|---|---|---|---|
| `Store.cfg` | fast | 190,599 | 85 | 28 s | no error |
| `Store.purge.cfg` | fast | 392,002 | 101 | 53 s | no error |
| `Store.ends.cfg` | fast | 30,831 | 77 | 102 s | no error |
| `Due.cfg` | fast | 4,635 | 12 | 3 s | no error |
| `Store.full.cfg` | full | 2,766,986 | 101 | 413 s | no error |
| `Store.purge.full.cfg` | full | 11,226,138 | 151 | 3,555 s | no error |
| `Store.ends.full.cfg` | full | 261,929 | 85 | 1,081 s | no error |
| `Store.ends.purge.full.cfg` | full | 289,308 | 112 | 1,289 s | no error |
| `Store.ends.damage.full.cfg` | full | 98,271 | 99 | 779 s | no error |

The four fast ones ran on the text that is in the tree. The five long ones ran on a text that differs from it in comments only (the same sha256 without them). They stood still whenever a short one of mine worked, `Store.purge.full.cfg` for more than 20 minutes in all. So the times of the three that ran first (`Store.full.cfg`, `Store.ends.damage.full.cfg` and `Store.purge.full.cfg`) are too high. The first pass needed 272 s for the second of them and 1,478 s for the third (on a text without two older worlds, which it ran apart; this run has them). `Store.ends.full.cfg` and `Store.ends.purge.full.cfg` never stood still.

**The baseline.** On the first pass's text (`013438b8`) I ran the four fast configurations first, and they gave what its report says: 190,137, 391,316, 30,614 and 56,811 states.

**What was taken back** is in the tables above, each on the final text. Apart from them:

- The first pass's rule with a file system whose clock is always more than a day ahead (`skew_v.py`): `NothingIsPackedForNothing` fails after 8 states with the older Git when nothing goes wrong, and after 8 with the newer one when each `gc` fails. Without such a clock nothing fails (1,266 states).
- `ACommandFailsForAReason` alone in all small worlds, all small removals and the larger worlds with a person: 1,374,401 states, depth 101, no error.
- The other rules for the lock, and drains that never look whether a command waits: the numbers are in "How long the lock is held". `ADrainCanPack` was left out for the second rule, because its words are about a drain that has the lock.
- Every row of the header's tables whose world has a `sync`: each fails as before, two states later. Only the trace of `NoLeftoverStays`, a promise over time, is longer by nine; for such a promise TLC shows some trace and not the shortest.

The other rows of the header's tables are from the rounds before, or from the first pass, and were not run again. The second pass changed nothing in the steps that they are about.

**The scripts** are in `.work/_scratch/store-r7c2b/` of this worktree (mine) and `.work/_scratch/store-r7c2/` in the main checkout (the first pass's). Git does not track either, so they are lost with the worktree. Each `<name>_v.py` has changes of a model, and `<name>_v.out` what TLC said: `rows_v`, `store_v` and `sync_v` for the tables of `Store.tla`, `probe_v` for the reasons for which a command fails, `due_v` for the table of `Due.tla`, `store_v` (`ends-its-gc-…`), `free_v`, `wait_v` and `new_v` for the four rules of the lock, and `skew_v` for the clock. `worlds/` has the comparison with `85ef4a61`, `two/` the note with two numbers, and `real/` the trials with Git. The stores of these trials are gone.

## For M4-8 and M3-22

- *M4-8 (removal without locks).* Nothing of the packing changes such a removal, and its `git gc` has the one form already. It writes no note: the next drain lowers it. One thing to carry over: without locks nobody but `repair --nothing-running` removes an empty file. So a capture over one is still called written there and cannot be read (8 states, `NoLocksHalf` with an empty file).
- *M3-22 (drains without locks).* It gets harder in one point: a drain that packs everything holds its place in `state/drains/` for seconds and not for tenths, and others give way that long. The note does no harm there. It is one small file more that is replaced by a rename, so two drains that write it at once leave one whole file, and `Due.tla` has writers beside a drain that packs. A note that says too little costs one packing.

## Not done, and known gaps

- **No program was run, no cargo, no test.** What the code does is from reading it. Not run either: `scripts/gate`, and `scripts/qa/tla.sh fast` in this tree, which is red until the lines are in.
- **A file that is damaged and not empty, under the name of what is written next.** `import` (8 states), the drain that `repair` starts (11) and `repair` without locks (8) can still call a capture written that cannot be read, and beside a damaged commit `git fast-import` fails each time. Round 7b has this as an open point for M7-5, item 124. The first pass tried a rule against it: every writer that has the lock asks Git first which files are no object. Then nothing fails beside a file of zeros (779 and 482 states). It costs a question to Git in each write (34 ms with 100 loose files) and does not help beside a cut file (8 states). It is not in the model's text, because you did not ask for it.
- **`Due.tla` has one number and not three,** and nothing of sizes. With two numbers it holds as well, tried and not in the tree. How much can come while drains give way to commands is in no model.
- **The wait of 60 seconds is not in a model either.** In `Store.tla` whoever waits may give up at any moment or never, so both waits are among its runs. That 60 seconds are enough for about 5 GiB of packs is computed.
- **Two weeks do not pass in `Store.tla` while a program runs.** So a young file without an object, at which only a `gc` of Git 2.34 stops, is in `Due.tla` and in the trials.
- **Two versions of Git were tried and none between them.** `gc.cruftPacks` and the strategy that `git maintenance` has when nobody sets one came in between.
- **All stores were on one fast disk.** On a slow one a packing takes longer, and so does the look.
- **Rows marked "first pass"** I took over from its report and its files, without running them again.

## Out-of-scope observations

- `Store.ends.cfg` is the slowest line of the store in the fast gate: 102 s here, and 178 s in an earlier run of the first pass while the machine was busy. The gate allows 180. If it fails there some day, a second line with half of `SmallestOfAll` does what the split above does.
- `Store.purge.full.cfg` is the longest line of the store in the full gate now: 11.2 million states, about 25 minutes with nothing beside it, and the gate allows 60. It is the next one to split if the removals grow again.
- A trial that was stopped before the pause left 3.8 GB on the Mac, in `/private/tmp/claude-501/s/316734722964/scratchpad/r7c-wdqyd0jp` (first pass). Nothing in it is needed.

GATE-BLOCKED: `verification/models.txt` has no line for `Due.cfg`, `Store.ends.purge.full.cfg` and `Store.ends.damage.full.cfg`, so `scripts/qa/tla.sh fast` stops with "configurations without a line". The lines are under "For the architect". The file is the architect's. The rest of `scripts/gate fast` was not run, because no cargo build was needed here, and nothing outside the models changed.

---

# Round 7c, part 1: the ref in the way (2026-12-28)

MODEL: store

STATUS: partial. The rule is decided, and the model in the tree has it. On its text all six configurations hold. One thing is left, and it is the architect's: the lines of `verification/models.txt`, without which `scripts/gate fast` stays red.
REQS: REQ-STORE-007, REQ-PRIV-002, REQ-INST-003, REQ-INST-006

**The answer**

- **gitregister deletes no ref that it did not make, with the word of a person either.** This is the fourth candidate, and it holds with five additions. `repair` names the ref and prints the command with the ID that the ref holds, and the person deletes it. The decision for it is D101, below.
- **Today's rule loses content in two ways, and both are in the model now.** The first is the auditor's: the ref leads into a pack that Git refused (10 states). The second is the one that the last modeler expected: the pack has its index, the ref goes, and the `git gc` of the same run drops what it led to (13 states). It needs neither a refused pack nor a purge. As I read the code, `repair --nothing-running` on `dev` does it today to content that is older than two weeks. I have not run the program.
- **(A), (B) and (C) close the first way and not the second,** because each of them still deletes a ref without looking at what it leads to.
- **I tried two more.** (E): with the word the ref gets another name, so that the objects stay. It holds too, but it needs a new place for refs, which is a format. (F): the ref goes only when a ref of gitregister leads to the same objects. It fails when that session is purged later.
- **The five additions,** without which the fourth candidate does not hold or is worse than today:
  1. `repair` names one more kind of ref, wherever it is: one that Git cannot walk, because it holds no ID or leads to something that cannot be read. Beside such a ref every `git gc` ends with 128, so nothing is packed and no purge ever ends. Today `repair --nothing-running` cures that for some of them by deleting them. If it stopped deleting and said nothing, the purge would stay open for ever.
  2. When `repair` can read everything that the ref leads to, it gives the command, whatever else is wrong in the store. When it cannot, something in the store can still have it whole: a pack that has no index, a pack whose index Git cannot read, or a damaged file that hides a whole copy. `repair` names that first and gives no command, because nobody can say then what goes with the ref.
  3. A copy that is damaged in a pack with its index is no such thing. Only a whole copy of that pack from a backup can put it right. `repair` says that first, and then gives the command. If it gave none, a person without a backup would have no way on, and no purge in that store would end.
  4. Of everything that `repair` cannot read it says that this goes too, also when it comes back. `repair` itself advises to move a bad pack out of the store and to keep it (D96, point 8). What cannot be read can be in that pack. A person who is not told that deletes the ref, puts the pack back, and the next `repair` drops what only the ref led to.
  5. Step 5 of `repair --nothing-running` without locks asks which objects *no ref of the store* leads to, where no purge is open. With today's question it ends with "something remains" beside each ref of somebody else, for ever.
- **A purge reaches nothing that a person has moved out of the store.** When such a pack comes back after a purge, the purged session can be in the store again. The person runs that purge again, and `repair` says so when it names the pack. With that the promise about purges holds.
- **For the objects a ref in the way and a strange temporary ref are the same thing, and for the writes they are not.** Git keeps what either leads to, and a purge names either. A strange ref does no other harm. But beside a ref in the way Git refuses every transaction that names the ref it blocks. So captures wait, and `import` and `link` fail, until the person has deleted it. The model has that too, and the promises about ends hold when the person does what `repair` said.
- The product gets smaller: two functions that delete refs go. What the refs need `repair` reads on every run anyway (the architect's decision), and now it has to say it for one ref at a time.

## Today's rule

The new promise is `WhatOthersNamedIsNeverDeleted`: whatever a ref that is not gitregister's led to at the beginning, and had a whole copy of, is there at the end, unless a person who was told that it goes deleted that ref. Without it the model was silent: `WhatIsNeededIsNeverDeleted` speaks of the refs that are there, and this one is gone. Today's rule breaks it in 36 of the 44 worlds that I compared. The two shortest traces, both with locks:

*Through a refused pack (10 states, the auditor's case).*

1. A person runs `repair --nothing-running`. It gets the lock and looks. The pack has no index, and Git refuses to make one, because memory is short.
2. In its step for the leftovers the pack stays, because a ref needs it. In the same step the ref goes, because it is in the way and the person gave the word.
3. The run ends. (In the shortest trace it is killed there. In the auditor's reproduction it ends by itself.)
4. The person types it again. Now no ref needs the pack, so by D90 it is removed. What the ref led to is gone.

*Through a pack that has its index (13 states).*

1. A person runs `repair --nothing-running`. It gets the lock and deletes the ref, as above.
2. The same run goes on to its packing. `git gc` puts what the refs lead to into a new pack, leaves out what is older than two weeks and has no ref any more, and deletes the old pack. It is gone after one run.

Without locks, step 5 of D94 drops it at once, whatever its age (16 states; 18 when it lies there as single objects). A purge of another session drops it too, also when it is young: with locks the `git gc --prune=now` of the purge takes everything that no ref leads to (39 states).

Today's rule breaks two more promises. The ref is not left to its owner (`ARefOfOthersIsLeftToThem`, 5 to 9 states in all 44 worlds). And beside a strange ref a store counts as in order, and still `repair --nothing-running` writes in it (`RepairOfAnOrderedStoreWritesNothing`, 7 to 23 states).

## The candidates

Each is a change of the same text and ran alone against the same 44 worlds: a ref in the way of a session or a strange temporary ref; what it leads to in one of seven states; with locks and without; `repair` alone, typed at any time, with the word and without it, up to twice in a row and more; beside a purge of another session; and leading to the session that is purged. The numbers are the states of the shortest trace of `WhatOthersNamedIsNeverDeleted` for a ref in the way, with locks / without. For a strange ref they are the same or differ by one. "holds": every promise about states and steps holds.

| What the ref leads to | Today | (A), (B), (C) | (E) | (F) | The rule in the tree |
|---|---|---|---|---|---|
| A pack that Git refuses | 10 / 13 | holds | holds | holds | holds |
| The same, and a cut single file beside it | 10 / 12 | holds | holds | holds | holds |
| An old pack that has its index | 13 / 16 | **13 / 16** | holds | holds | holds |
| Single objects | holds / 18 | holds / **18** | holds | holds | holds |
| A pack that lost its index, and a cut single file | holds / 17 | holds / **17** | holds | holds | holds |
| The same, and a single file that is no object | holds / 18 | holds / **19** | holds | holds | holds |
| A damaged copy in a pack, and a whole single file | holds / 18 | holds / **18** | holds | holds | holds |
| Beside a purge of another session, a refused pack | 15 / 23 | holds | holds | holds | holds |
| The same, an old pack that has its index | 22 / 18 | **22 / 18** | holds | holds | holds |
| The same, a pack that lost its index, and a cut file | 35 / 18 | **35 / 18** | holds | holds | holds |
| The session that is purged | 32 / 25 | **32 / 25** | holds | **32 / 25** | holds |

- **(A) While a refused pack stays, no ref in the way and no strange ref goes.** It fails in 24 of the 44 worlds.
- **(B) None goes that leads into a pack without an index.** It fails in the same 24.
- **(C) They go, and the refused pack is remembered.** It fails in the same 24, and it needs a file and a format for what it remembers.
- **(E) With the word, a ref in the way gets another name in one transaction.** Every promise holds but `ARefOfOthersIsLeftToThem`, which it breaks by what it is. With both Gits such a transaction works where the commit can be read. I did not choose it for four reasons. It needs a place for such refs, which is a format and wants a requirement. It takes the ref of a newer gitregister from where that version looks for it. A purge of what the ref leads to waits for the person all the same. And where the commit cannot be read, Git gives it no new name, so the rule in the tree is needed there anyway.
- **(F) With the word, one goes when a ref of gitregister leads to all that it leads to.** It fails in 4 of the 44: a purge takes that session away later, and somebody's ref no longer keeps what it kept. It would save a person one command in a few cases, and all the others need the rule in the tree.
- **The rule in the tree (D101)** holds in all 44, and in the other worlds of the configurations: a ref in the way of the ledger, a ref anywhere else in the store, one without an ID, one that leads to something missing, to something that is damaged in a pack, or into a pack whose index Git cannot read, two refs at once, and one beside a hook, a `sync`, an `import`, a `transcript --fetch` or a person's own `git gc`.

## What the person then does

The model has a step for the person (`DeletesTheirRef`). The command is typed at any later moment, also long after `repair` said it, and beside whoever is at work then. It can only be typed for a ref that a command has named, and what the command said that goes with the ref is noted. The new promise lets exactly that go, and nothing else. So advice that leads to an uninformed deletion breaks it. That gave the rules for the advice:

- **When everything that the ref leads to can be read, nothing comes before the command.** No promise needs more, also beside a pack without an index: that pack has nothing of the ref that is not somewhere else too. To wait for the pack there holds as well (tried), but captures would wait with it, until the person has settled something that this ref has no part in.
- **When not, a pack without an index comes first, whatever the reason that it has none.** This is D96, point 8, for these refs too. With the command the promise fails (14 states with locks, 15 without): the person deletes the ref, and the next run removes the pack. For a ref that holds no ID it is the same (14).
- **So does a pack whose index Git cannot read.** Git finds nothing of what such a pack has, although it can be whole. With the command the promise fails (29 states, beside a purge): a `git gc --prune=now` deletes that pack when no ref needs it (tried with both Gits). The person moves the index out, and the next `repair` makes it anew. `repair` has to name such an index also when no ref needs its pack: beside it no `git gc` gets through that keeps anything, however old the pack is, so the store would never be packed again (`NoLeftoverStays`, 22 states).
- **And a damaged file of an object that the ref leads to** (D96, point 7.8). Git can read the object from another copy when that file is gone, and until then `repair` cannot say that the ref leads to it. With the command the promise fails (23 states without locks; 25 with locks beside a person's `git gc`, 29 beside a purge that cannot pack).
- **A copy that is damaged in a pack with its index holds nothing back.** There is nothing in the store that could still have it. Without the command two promises fail: `NoLeftoverStays` (20 states) and `APurgeIsFinished` (38 states), because every `git gc` stops at that object as long as the ref is there. With it every promise holds, and with both Gits the next `gc` of a purge gets through.
- **So `repair` has to know which of the two is damaged, the pack or its index.** Git says it when it is asked about the pack alone: `git --git-dir=/dev/null index-pack -o <another place> <pack>` refuses a damaged pack (three kinds). It accepted the pack in each of seven kinds of a damaged index, and each time the store lacked an object that the new index names. `git show-index`, which the unfinished purge asks, takes three of the seven for good. Then a whole pack would be called damaged, and the ref would be given up for nothing.
- **None of this is a dead end, and the model has the ways out as two more steps of the person** (`MovesOut`, `PutsBack`). The message about the refused pack says today that whoever knows the pack to be bad moves it out of the store, keeps it, and runs `repair` again. That run finds that the ref leads to something missing, and gives the command. Everything ends then (`NoLeftoverStays`; when nobody moves the pack, it does not, 22 states, and the same for the index, 20).
- **But the person can be wrong about the pack,** because Git can have refused it for a reason that has passed, and can put it back. So the message has to say of everything that it cannot read that this goes too, also when a pack that has it comes back. Without that sentence the new promise fails (24 states with locks, 25 without): moved out, ref deleted, moved back, index made, and the `git gc` of the same run drops the content. It fails in the same way when the sentence speaks only of what is missing and not of what is damaged in a pack (24 / 25), because the pack that is outside can have a whole copy of that.
- **The message names the pack by its path, and the person goes by the newest message.** A person who moves out whatever pack has no index can take that of a `git gc` at work, and then the store loses all that its refs lead to (`RefsNameWhatIsThere`, 29 states, without locks). The same can happen with the path that an older message gave (`RefsNameWhatIsThere`, 59 states, without locks, two kills), because a pack is named after its content: `repair --nothing-running` has removed that pack since, its own `git gc` is writing one of the same name, and the command was killed, so nobody sees the `gc`. So the message says to move the pack *before anything else runs in the store*. Whoever did something else first runs `repair` again. That one names no pack while a `gc` can be at work.
- **The pack goes back when no Git is at work in the store.** An older Git deletes a pack without its index when it packs (`APackWithoutItsIndexStays`, 33 states, with locks, beside the `gc` of a killed `repair`), so one that is put back beside it can be gone, though never while a ref leads into it, because Git packs nothing then. Without locks a person cannot see the `gc` of a killed `repair`. *To copy the pack back* and keep the first copy until `repair` has made the index closes this too, and costs one word.
- **`repair` names the ref in every run that gets the lock, with the word and without it, and whatever ended the run.** Beside a ref that Git cannot walk its `gc` always fails. If it named the ref only at its last look, it would never come to that, and nobody would ever learn why (`NoLeftoverStays` fails). The same when it names them only with the word: with locks nothing asks the person for `--nothing-running` here.
- **The answer may be older than the store.** `repair` may give the lock back before it reads what the refs lead to, and every promise holds when it does, also when its look for packs and damaged files is still the one from under the lock (tried as a step of its own, beside a purge, a person's `git gc` and a pack that comes back, with two kills). One thing is needed: that look has to have taken place in this very run. A run that ended before it, or whose look failed, does not know, and may not count that as "there is no such pack" (29 states, without locks).
- **Of a ref without an ID it does not say that nothing is lost with it,** as `repair` does today ("it names no commit, so nothing is lost with it"). Nobody knows what the file held before, and what it led to can still be there. It says that everything can go that no other ref leads to (22 states).
- **The command names the ID,** the one that the ref had when `repair` read it. Between the advice and the command a newer gitregister can have moved its ref. Git then refuses the command and the ref stays (tried with both Gits, not in the model).
- **While a purge or a `git gc` is at work** the command does no harm. In the model the promises hold with the person's step at any moment. With real Git, 100 deletions beside a working `gc` all got through, and nothing that another ref led to was gone.
- **What the ref led to goes with the next packing.** The advice must not promise two weeks: without locks, and with the next purge, it goes at once. To keep it, the person first writes it into a bundle; the message has that command too. A purge that names a ref has to say what goes with it as well (without that the promise fails, 40 states). Today it only says "Delete each of them with …".

The rule costs a person one command for each such ref. Today's costs one as well, but `--nothing-running` asks the person to stop everything else first, and the new command does not.

## Beside a removal, and what `repair` may say

- **A purge still reaches its end, or says what keeps it.** Where the ref leads to the session that is purged, the purge ends with status 2 and names the ref and the command, as §5.6 has it, and the next one ends after the person's command (`APurgeIsFinished`). When the removal does not say how to delete the ref, that promise fails (50 states, and it goes round for ever).
- **Beside a ref that Git cannot walk, a purge cannot end, and it cannot say why.** Its own `git gc` fails, so it does not ask the store, and all it has are Git's words, which name an object or nothing. `repair` names the ref; after the command the next purge ends. So the purge has to send the person to `repair`.
- **What a person has moved out of the store no purge reaches.** The `git gc` of a purge can be killed between the two names of the old pack. Git refuses that pack for a reason that passes, the person moves it out as advised, the purge ends, and the pack comes back with the purged session in it. Nothing in the store says so (`FinishedHereIsGone`, 25 states). Two ideas were tried. That `repair` takes away what nothing reaches whenever it has given a pack its index after a purge fails when that `gc` is killed, because the next `repair` knows nothing of it (50 states). That the person runs the purge again holds, with locks and without: a second purge does all of the removal once more, as the code of piece E already does. So this costs words only.
- **`RepairSaysInOrderOnlyWhenItIs` has a clause for these refs:** a store in which a ref is in the way, or in which there is one that Git cannot walk, is not in order. So `repair` ends with status 2 as long as such a ref is there, with `--nothing-running` too. Beside a strange ref that is none of this it still says "in order".
- **`OneRepairIsEnough` says two things now.** All that is gitregister's is in order after one run, also beside a ref that a person has to delete. And `repair` says "in order", unless there is such a ref. In the same way `RepairOfAnOrderedStoreWritesNothing` holds beside such a ref too.
- **`NothingTemporaryStays` speaks only of gitregister's own temporary refs now.** Nothing in the product removes the others any more.
- **A capture behind a ref in the way waits, and is written once the ref is gone** (`QueuedIsNeverLost`; as a property of its own over time, "at last no event waits" holds too, for a ref in the way of the session and for one in the way of the ledger). By §5.1 an event that has failed in three drains is set aside, and `repair` takes it back, so it is `repair` that writes it.

## For the architect

I changed none of these files; they are protected.

### ARCHITECTURE §5.1, the paragraph after "Leftovers"

It replaces the whole paragraph that begins "Every ref under `refs/register/tmp/` is the register's". That paragraph contradicts §5.6, which says that "an unknown name is somebody else's, not one of ours".

> **Refs that are not the register's** (DECISIONS D101; model `store`). gitregister deletes no ref that it did not make, with the word of a person either: what such a ref leads to is in the store because of that ref alone. Of the refs under `refs/register/tmp/` a writer removes only those whose name is one that this version gives a temporary ref, each with the value that it was found with (and the file of one that holds no object ID). `repair` and `doctor` count the others there, which do no harm as long as they are neither of these two:
>
> - *In the way*: Git cannot have it beside a ref of the register, because one of the two names is a directory of the other. That is `refs/register`, `refs/register/tmp`, `refs/register/sessions`, `refs/register/sessions/<2 hex>`, everything below `refs/register/ledger/` or below the ref of a session, and the same for the copies below `refs/register/remotes/`. Git refuses every write that names the blocked ref, so captures wait, `import` and `link` fail, and beside one in the way of the ledger nothing is written at all.
> - *Git cannot walk it*: it holds no object ID, or leads to an object that cannot be read. Beside it every `git gc` stops, so nothing is packed and no removal ends. This counts wherever the ref is, for `HEAD` and for the copies of a remote's refs too.
>
> Each run of `repair` that gets `lock` names both kinds, whatever ended it and with or without `--nothing-running`, and ends with status 2 as long as there is one. (Of the ledger and the sessions it speaks anyway.) It says what goes with the ref, how to keep that (`git bundle create`), and the command: `git --git-dir='<store>' update-ref --no-deref -d '<ref>' <id>`. The quotes are there because Git allows `$`, `;` and `` ` `` in the name of a ref. The ID is the one that `repair` read, so that Git refuses the command when the ref has moved since. What cannot be read now goes too, also when it comes back: a pack or a file that a person has moved out of the store is copied back first, when no other gitregister or Git command is at work. For `HEAD` the command is `git --git-dir='<store>' symbolic-ref HEAD refs/heads/main`. A ref that holds no ID no command of Git removes: its file is moved out and kept, and everything can go that no other ref leads to. `doctor` finds the same refs, with the fix `repair`.
>
> Nothing comes before the command when everything that the ref leads to can be read. Otherwise, and for a ref that holds no ID, `repair` gives none while something in the store can still have it whole, and says what to do about that first: a pack that has no index (DECISIONS D96, point 8); an index that Git cannot read, which is moved out so that the next `repair` makes it anew; a damaged file of an object that the ref leads to (D96, point 7.8). A look for these that failed counts as if there were one. An object that is damaged in a pack is no such thing, because only a whole copy of that pack from a backup puts it right: `repair` says so and gives the command, or no purge would end. The pack is damaged when `git index-pack` refuses it beside no store. Otherwise its index is, when the store lacks an object that the new one names; `repair` names such an index also when nothing needs its pack, because beside it no `git gc` gets through that keeps anything. The refs are read after the `git gc` of the run, and `lock` can be given back before.

### ARCHITECTURE §5.1, "The order of `repair`"

- Step (3), for "it removes what killed writers left, Git's lock files, the temporary refs and every `.keep` file too": "it removes what killed writers left, Git's lock files, its own temporary refs and every `.keep` file too (a ref that is not the register's stays, above)".
- Step (5), for "or the store has an object that no ref of gitregister reaches (asked as in §5.6: a tree that `transcript --fetch` brought and refused can lie in a pack that an earlier `git gc` made, and nothing else shows it)": "or the store has an object that no ref of the store, not its `HEAD` and no reflog leads to (a tree that `transcript --fetch` brought and refused can lie in a pack that an earlier `git gc` made, and nothing else shows it; what somebody else's ref leads to no `gc` takes away, so it does not count, D101)".
- Step (5), for "when that has ended it asks the store (§5.6), takes `here` out when nothing is left and its own directory is still there": "when that has ended it asks the store: as in §5.6 when there was a file with `here`, and it takes `here` out when nothing is left and its own directory is still there; otherwise only for what no ref of the store leads to".

### ARCHITECTURE §5.6, "What the store is asked"

- For "it names each ref that reaches one and how to delete it (`git --git-dir=<store> update-ref --no-deref -d <ref>`), or the file that keeps it": "it names each ref that reaches one, what goes with it and how to delete it (§5.1, "Refs that are not the register's"), or the file that keeps it".
- New, right after that sentence: "When its `git gc` failed, the store is not asked. The command says that too, and names `repair`, which finds a ref that Git cannot walk (§5.1)." Without this a person has only Git's own words, which name an object or nothing.
- New, at the end of the paragraph: "A purge reaches nothing that a person has moved out of the store. Whoever puts such a pack back after a purge runs that purge again, which does all of the removal once more (DECISIONS D101, point 6)."

### DECISIONS D35, "Added with M2-2c"

After "and removed on the person's word.": "(Taken back by D101: gitregister removes no ref that it did not make.)"

### DECISIONS D101

> ## D101. gitregister deletes no ref that it did not make, and says how a person does (2026-12-28) — takes back a part of D35, refines D94, step 5, and D96, points 3 and 8
>
> **Context.** `repair --nothing-running` deletes two kinds of refs that this version did not make: those under `refs/register/tmp/` with a name that it gives to none (D35), and those that keep Git from writing a ref of the register (packet M2-6; no document said so). It prints how many, and no name and no ID. The audit of M4-4a, round 6b, showed a loss (finding 2): only such a ref leads into a pack that Git refused because memory was short. The first run keeps the pack and deletes the ref, the second finds that nothing needs the pack and removes it. The model `store` (round 7c, part 1) has it in 10 states, and a second way that needs no refused pack: the pack has its index, the ref goes, and the `git gc` of the same run drops what it led to when that is older than two weeks (13 states). Without locks that `gc` drops it at once, and with locks the next purge does, whatever its age. D96, point 3, says that a ref of the store is somebody's work whoever made it. To delete it together with all that it leads to is against that.
>
> **Decision.**
> 1. *gitregister deletes no ref that it did not make*, with the word of a person either. A person deletes it, with a command of Git that `repair` prints.
> 2. *`repair` names each ref that is a disorder,* in every run that gets the lock, with and without `--nothing-running`, and whatever ended the run: one that is in the way of a ref of the register or of a copy of a remote's ref, and one that Git cannot walk, because it holds no object ID or leads to an object that cannot be read, `HEAD` and those copies included. Beside the second kind every `git gc` stops: nothing is packed and no purge ends. The answer is "something remains", status 2. Strange temporary refs that are neither are counted.
> 3. *The command has the ID and the quotes:* `git --git-dir='<store>' update-ref --no-deref -d '<ref>' <id>`. With the ID that `repair` read Git refuses it when the ref has moved since. `repair` says that what only this ref leads to goes with the next packing, and how to keep it (`git bundle create`). It says the same of what it cannot read, missing or damaged, because that can come back: a pack or a file that was moved out of the store is copied back first. For a ref that holds no ID it names the file, to be moved out and kept, and says that nobody knows what it led to.
> 4. *What can still have it whole comes before the command.* When everything that the ref leads to can be read, nothing does. Otherwise there is no command while a pack has no index, whatever the reason, while Git cannot read an index, or while an object that the ref leads to has a damaged file. `repair` says what to do about these, as in D96, points 7.8 and 8. The person moves out what this run names by its path, and nothing else, before anything else runs in the store, and keeps it. (A pack is named after its content. The path of an older run can be that of a pack that an unseen `git gc` is making.) A copy that is damaged in a pack is nothing to wait for, because only a backup of that pack puts it right: `repair` says so and gives the command. Whether the pack is damaged or its index, `git index-pack` says beside nothing; `git show-index` takes some damaged indexes for good ones.
> 5. *Step 5 of `repair --nothing-running` without locks* counts what no ref of the store leads to, and not what no ref of gitregister reaches, unless a purge or a scrub is open here. Otherwise it would end with status 2 beside each ref of somebody else, for ever, and run a `gc` each time.
> 6. *A purge reaches nothing that a person has moved out of the store.* Whoever puts a pack back after a purge runs that purge again, which does all of the removal once more. `repair` says so when it names the pack.
>
> **Alternatives** (each run as a change of the model). *(A) No such ref goes while a refused pack stays*, and *(B) none goes that leads into a pack without an index*: both close the first way and not the second (24 of 44 worlds fail). *(C) They go, and the pack is remembered*: the same 24, and it needs a new file and a format. *(E) With the person's word a ref in the way gets another name in one transaction, so that the objects stay*: it holds, and works with both Gits where the commit can be read. But it needs a place for such refs, which is a format and wants a requirement; it takes a newer version's ref from where that version looks for it; and a purge of what it leads to stays open until a person deletes the ref all the same. *(F) One goes when a ref of gitregister leads to all that it leads to*: that session can be purged later, and then somebody's ref no longer keeps what it kept (4 of the 44). *To print the name and the ID and then delete it*: the person reads it when the ref is gone, and what it led to can go in the same run. *No command either while the only copy is damaged in a pack*: a person without a backup has no way on, and no purge ends. *For point 6, that `repair` takes away what nothing reaches when it has given a pack its index after a purge*: that `gc` can be killed, and the next `repair` knows nothing of it.
>
> **What it costs.** One command that a person types, for each such ref. Until then a ref in the way keeps the captures of the sessions that it blocks waiting, and one in the way of the ledger all of them. Strange refs of a newer version stay until that version removes them.
>
> **Not closed.** A person who deletes the ref without reading loses what it led to. `repair` says so before. And without locks nobody can see the `git gc` of a killed `repair`: an older Git deletes a pack that is put back beside it. No ref leads into the pack then, else that `gc` would have stopped, and whoever copied the pack back still has it.

### `verification/models.txt`

Four lines have to change with the model, because they name the promise that is gone. Until then `scripts/qa/tla.sh fast` fails for `Store.cfg` and `Store.purge.cfg` ("the configuration does not check: AStrangeRefStaysWithoutTheWord"), and `full` for these and the two others. The two lines with `.ends` get a higher least number only. The least number of `Store.full.cfg` goes *down*, from 2,790,000 to 2,760,000; the reason stands under the table of the configurations.

```
fast verification/models/store/Store.tla Store.cfg 190000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards ARefOfOthersIsLeftToThem APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
fast verification/models/store/Store.tla Store.ends.cfg 30600 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp APurgeIsFinished AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
full verification/models/store/Store.tla Store.full.cfg 2760000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards ARefOfOthersIsLeftToThem APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
full verification/models/store/Store.tla Store.ends.full.cfg 619000 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp APurgeIsFinished AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
fast verification/models/store/Store.tla Store.purge.cfg 362000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted WhatOthersNamedIsNeverDeleted FinishedHereIsGone WhatIsRefusedIsGone TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs OneRepairIsEnough RepairLeavesNothingUnfinished TheLastTraceStays AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards ARefOfOthersIsLeftToThem APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
full verification/models/store/Store.tla Store.purge.full.cfg 11030000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted WhatOthersNamedIsNeverDeleted FinishedHereIsGone WhatIsRefusedIsGone TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs OneRepairIsEnough RepairLeavesNothingUnfinished TheLastTraceStays AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards ARefOfOthersIsLeftToThem APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
```

### What needs your word

1. **D101 itself.** It takes back a part of D35 and changes one paragraph of §5.1. It also changes what an acceptance test pins: the last part of `repair_removes_temporary_refs_of_another_shape_only_on_the_persons_word` in `tests/e2e/tests/verify_repair.rs` expects that `refs/register/tmp/deep/er` and `refs/register/tmp/ledger` are deleted. The implementer may not change it.
2. **A temporary ref of gitregister's own that holds no ID** (an empty file after a power cut, for example) stops every `git gc` too, and nobody names or removes it. With both Gits `git for-each-ref` does not list it, `git update-ref -d` refuses it, and `gc` gets through when the file is gone. The comment at `refs.rs:25` says "A broken one is harmless, because nothing reads it", and that is not true. *I recommend* that a writer removes the file as it removes the temporary ref itself: nothing is lost with it, because nothing but the writer that made it ever reads one. It belongs to 14c, which makes the list of refs without an ID. The half sentence "and the file of one that holds no object ID" in §5.1 is this point; it goes if you decide otherwise. The model does not have it, where a temporary ref of gitregister always holds an ID.
3. **What a refused write says.** `import` and `link` beside a ref in the way end with Git's status 128. The unfinished purge already sends the person to `repair` then ("which says what is damaged there, if anything is", `advice.rs`), and with 14c `repair` names the ref. *I recommend* nothing more than one word there: "what is wrong there", because a ref in the way is no damage.
4. **One ref in the way of one session holds back a whole round of the drain** (from reading, not run). A round is one plan and one transaction. When Git refuses it, every event of the round that needs a record counts as failed, those of other sessions too, and after three drains they are set aside until the next `repair`. Nothing is lost, and `status` shows it. *I recommend* to leave it as it is, and to note for M7-5 that a drain could ask for the refs in the way before it plans.
5. **`is_in_the_way` does not know the copies under `refs/register/remotes/`.** A ref `refs/register/remotes/origin` would keep a `fetch` from writing its copy, and nothing would name it. *I recommend* that 14c adds these names, because it is the same function and the same test; the paragraph above has them.
6. **A false alarm of `transcript --fetch`.** With locks, beside a ref of others that leads to something of its own, it says that something remains of what it refused, although nothing does, because it asks the store as a purge does (`WhatIsRefusedIsGone`, 20 states). When it asks only for what it brought, the promise holds (tried in the model, in three worlds). *I recommend* that question for the packet that builds the command (M4-5a), not for 14c. The worlds are not in the gate until then, and the header says so.
7. **The advice for a session of gitregister's own has the same gap** (from reading `captures.rs`, not in the model). When a pack or a damaged file was moved out as advised, the next `repair` says of a session that cannot be read: "if you have its transcript file, run '… update-ref --no-deref -d …' and import the file again". *I recommend* that 14c puts the same half sentence before it that a ref of others gets: "if a pack or a file was moved out of this store, copy it back …".

## For packet M4-4a, point 14c

Files and lines are those of the unfinished purge as it is on its branch (commit `3d45fe20`).

### What is built

1. **The refs stay.** `Store::clear_the_way` goes, and so does the loop over `found.strange` in `Store::tidy_undisturbed` with the function `delete_strange`. `Tidied.strange_refs` counts all of them, in every form of the call. "strange ref" leaves the list `KINDS` of what `repair` removed, and "N refs in the way" goes from its line. `Place::all_refs`, the command that lists the refs, goes with its two uses (`leftovers.rs:176`, `damaged.rs:217`), because each ref that matters is named now.
2. **`repair` finds the refs that are a disorder:** of all refs of the store but the ledger, the sessions and its own temporary ones, and of `HEAD`, those that are in the way, hold no ID, or lead to something that cannot be read. (The copies of a remote's refs count here: Git stops at a damaged one too.) The host crate gives for each the name in bytes, the ID, and what of it cannot be read; `find_in_the_way`, `warned`, `strangers.rs` and `Store::unreadable_below` have the parts. `is_in_the_way` learns the names below `refs/register/remotes/`.
3. **For each it gives the command, or says what comes first.** When everything that the ref leads to can be read: the command, and nothing else is asked. When not, or when it holds no ID, in this order: `PACK_FIRST` while a pack has no index; a new `INDEX_FIRST` while Git cannot read the index of a pack; `FILE_FIRST` while an object that *this* ref leads to has a damaged file; else the command.
4. **A look that did not take place is no "none".** `Place.has_unindexed` is `false` until the first step has looked, and stays `false` when `tidy` fails (`Tidied::default()`). For this question that has to be "not known", which counts as yes: `see first why not all of the store could be tidied`. In the model the command beside a pack that the run has not looked for loses what the ref led to (29 states).
5. **Whether a pack is damaged or its index.** `name_packs` asks `git show-index` alone, which takes an index for good that has lost its last 40 bytes, or has a wrong ID or a wrong place in it. In its stead Git is asked about each pack alone, as `index.rs` does it for a pack without an index (the second call in `index_pack`): `git --git-dir=/dev/null index-pack --object-format=… --no-rev-index -o objects/pack/tmp_idx_… <pack>`. When Git refuses the pack, it is damaged, and `show-index` says what it has, as now. When Git accepts it, the store has to show every object that the new index names (`git cat-file --batch-check`). If one is missing, the index in the store is the damaged one and belongs to `indexes`. With both Gits this told all seven kinds, and a whole index passed.
   This is asked when an object cannot be read, as `name_packs` is now, *and when the `git gc` failed although everything can be read*. A `gc` that keeps two weeks stops at an index that Git cannot read also when nothing needs its pack, however old that is. Today's words promise then that Git drops it after two weeks (`without_file`), and the store would never be packed again.
6. **`repair` names them at its end,** also when the `gc` failed or was left out, and also when it stopped at a damaged file.
7. **The removal's own words** (`sync/left.rs`, `kept_by`) get the name, the ID and the quotes in place of the placeholder `<ref>`. `Unreached.refs` has to give the ID with the name. When the removal's `gc` failed, the message ends with "run 'gitregister repair', which says why".
8. **A temporary ref of gitregister's own that holds no ID** goes as a file, by the same rules as one that holds one (point 2 of "What needs your word").

Step 5 without locks is not in this packet's code (packet M4-8 builds it); it takes the question of D101, point 5.

### Files

`crates/host/src/store_io/{leftovers,refs,strangers,unreached,unreadable,index}.rs`, `crates/cli/src/repair.rs`, `crates/cli/src/repair/{leftovers,damaged,captures}.rs`, `crates/cli/src/advice.rs`, `crates/cli/src/doctor/checks.rs`, `crates/cli/src/sync/left.rs`, and the help of `repair` in `crates/cli/src/table.rs` (about line 796), whose last clause "and anywhere refs that this version did not make and that lie among its temporary ones or in the way of its own" goes.

### The words

Each line that `repair` prints is `remains: <what>; <advice>`. `<delete>` stands for `git --git-dir='…' update-ref --no-deref -d '<ref>' <id>`. The path of the store has the quoting of `Place::git()`, and the name gets the same one (`'` as `'\''`). A name with a byte outside ASCII is given to the shell as `"$(printf 'refs/register/sessions/a\377')"`, with every byte that is not a letter, a digit, `/`, `-`, `_` or `.` in octal (tried with both Gits). That covers names that are no text, and those with a character that a terminal obeys: Git refuses the ASCII control characters in a name, and no others.

| Case | What | Advice |
|---|---|---|
| In the way, and everything that it leads to can be read | `<ref> is in the way of a ref of the register, which Git cannot write; this version of gitregister did not make it and does not remove it` | `if a newer gitregister made it, use that version; if nothing needs it, delete it with: <delete>; what only it leads to then goes with the next packing (to keep that, run first: git --git-dir='…' bundle create <file> '<ref>')` |
| It leads to something that cannot be read | ``<ref> leads to an object that is missing or damaged, so no `git gc` gets through and no purge can end; gitregister does not remove it`` | `if a pack or a file was moved out of this store, copy it back while no other gitregister or Git command is at work in it, and run 'gitregister repair' again, because it can have what cannot be read; or delete the ref with: <delete>; what it leads to goes then, also what cannot be read now` (no bundle, which fails there) |
| The same, and an object of it is damaged in a pack | the same | `see first what is said about the damaged pack; ` and then the same |
| It holds no ID | ``<ref> holds no object ID, so nobody can say what it led to, and no `git gc` gets through; gitregister does not remove it`` | `when no Git is at work in the store, move the file '…/<ref>' out of it and keep it; what no other ref leads to can then go with a later packing` |
| `HEAD` leads to something that cannot be read | ``the HEAD of the store leads to an object that is missing or damaged, so no `git gc` gets through`` | as for a ref, with `or give it another name with: git --git-dir='…' symbolic-ref HEAD refs/heads/main` in place of the deletion |
| A symbolic ref that leads nowhere, in the way | as "in the way" | the command without an ID, and no bundle |
| Something cannot be read, or there is no ID, and a pack has no index | as the case is | `see first what is said about the pack that has no index` (`PACK_FIRST`, as today) |
| … and Git cannot read the index of a pack | as the case is | `see first what is said about the damaged index of a pack` (new) |
| … and an object of it has a damaged file | as the case is | `see first what is said about the damaged file` (`FILE_FIRST`, as today) |
| The pack that Git refuses to this run (`leftovers.rs:195`) | as today | as today without the list of the refs, and with this end: `if you know that the pack is bad, move <path> out of the store before anything else runs in it, keep it, and run 'gitregister repair' again, which then says what is lost, if anything is; no purge reaches it there: if you put it back after one, run that purge again`. The clause "which then says …" is there too when only other refs need the pack (`Needed::ByOthers` leaves it out today): now the next run says it |
| The damaged pack (`advice.rs`, `of_damaged_pack`) | as today | `keep that pack, and delete no ref of a session because of it: whatever Git can still read in it is read as before, …`, and the rest as today. "No ref" alone would contradict the line about a ref of others, and of a pack that has lost its end Git reads nothing |
| The damaged index (`of_damaged_index`) | as today | as today |
| A session of the register that cannot be read, when nothing comes first (`captures.rs`) | as today | before today's words: `if a pack or a file was moved out of this store, copy it back while no other gitregister or Git command is at work in it, and run 'gitregister repair' again; else ` |
| The store could not be packed (`damaged.rs`, `without_file`) | as today | `run 'gitregister verify', which names what is wrong with the register; what is wrong with another ref is said above` in place of the list of the refs. When everything can be read and an index is damaged: `see first what is said about the damaged index of a pack`, and nothing of two weeks |
| Strange, and none of the above | no line of its own; in the line of the leftovers: `2 refs under refs/register/tmp/ not made by this version left, which do no harm` | none |

A ref that is in the way *and* cannot be read gets both halves of "what", and the advice of the second. For a copy of a remote's ref that cannot be read "gitregister does not remove it" goes, and the advice ends with `; as long as the remote has it, the next command that needs it fetches it again`.

`doctor` names the first of the refs that `repair` names and counts the others, as it does now for those in the way: "the ref … is in the way of one of the register, which Git cannot write until it is gone". New is "the ref … leads to an object that is missing or damaged, so no `git gc` gets through", and the same for one that "holds no object ID". `doctor` reads all that the refs need already (`facts.rs:137`), so this costs no second reading. The fix is `gitregister repair` each time. Its own fix for a ref without an ID goes ("it names no commit, so when no Git is at work here, remove the file …"), and so do the words of `repair`, "it names no commit, so nothing is lost with it" (`leftovers.rs:111`). They are not true: what the file held before is not known, and a pack can still have what it led to. For strange refs: "; 2 refs under refs/register/tmp/ that this version did not make, which do no harm", and nothing after that.

A removal that asked the store (`left.rs`): "Refs that gitregister neither reads nor deletes lead to some: <ref>. If nothing needs it, delete it with: <delete>; everything that only it leads to goes with the next run then, also what is not of this session (to keep that, run first: git --git-dir='…' bundle create <file> '<ref>')", one command for each ref that it names. Today it says "Delete each of them with …" and not what goes, and with that the promise fails (40 states). After a `git gc --prune=now` that ended well everything that a ref leads to was read, so nothing comes before the command there.

A refused write (`advice.rs`, `of_store`): "which says what is wrong there, if anything is", for "what is damaged there".

### Tests that change

In `crates/cli/tests/cli/repair.rs`:

| Test | Has to hold then |
|---|---|
| `a_ref_in_the_way_goes_only_on_the_word_of_a_person` (502) | New name `a_ref_in_the_way_stays_and_the_command_is_named`. `repair` and `repair --nothing-running`: status 2, "none to remove", the ref is there with its ID, and the line has the command with the quotes and the ID. The test runs that very line with `sh -c`; then `repair` ends with 0 |
| `strange_refs_go_only_on_the_word_of_a_person` (524) | New name `strange_refs_stay_and_are_mentioned`. Both forms: status 0, "none to remove; 2 refs under refs/register/tmp/ not made by this version left, which do no harm", no `--nothing-running` in that line, both refs there |
| `a_ref_whose_name_is_not_text_goes_or_the_way_out_is_named` (558) | New name `a_strange_ref_whose_name_is_not_text_stays`. Status 0, mentioned, `packed-refs` is byte for byte the same |
| `a_repair_on_the_word_of_a_person_that_ends_anywhere_is_finished_by_the_next_one` (814) | The ref in the way and the strange one are there with their IDs after each cut and at the end, and everything else is as today. Status 2 because of the one in the way |
| `beside_a_pack_without_an_index_no_ref_is_to_be_removed` (1261) | The session's ref as today. The one in the way leads to a blob that can be read, so it has its command in both forms, beside the pack too. A second one in the way leads into the pack: `PACK_FIRST` in both forms, and the command once the pack is moved out |
| `a_refused_pack_that_only_others_need_is_not_put_on_the_register` (1320) | The ref has a line of its own, by its name, with `PACK_FIRST` and without a command. The line of the pack lists no refs, and ends with the words of the table |
| `the_refs_are_listed_beside_a_pack_that_has_the_commit_of_one` (1397) | New name `a_ref_is_named_beside_a_pack_that_has_its_commit`: `repair` names each of the three itself |
| `a_broken_ref_of_a_person_is_named_as_the_reason` (2814) | One more line, with the name of the ref: the command with the ID for the first, the file for the second. After it `repair` ends with 0 |

In `crates/cli/tests/cli/repair/in_pack.rs`: `a_damaged_pack_is_named_and_nothing_is_given_up` (70) has "delete no ref of a session"; `a_damaged_index_costs_no_session` (236) gets the three kinds that `git show-index` takes for good.

In `crates/cli/tests/cli/doctor.rs`:

| Test | Has to hold then |
|---|---|
| `a_ref_in_the_way_of_the_register_is_named_and_the_fix_removes_it` (705) | New name `… and_the_fix_says_how_it_goes`: the fix is `gitregister repair`, its command is run as printed, and `doctor` is content |
| `a_file_without_an_object_id_in_the_way_is_named` (749) | the fix is `gitregister repair`; the words "names no commit" and "nothing is lost with it" are gone |
| `a_ref_with_a_strange_name_is_mentioned` (664) | mentioned, without advice |

In `crates/cli/tests/cli/purge/`: `what_only_a_ref_of_somebody_else_leads_to_is_said` (`others.rs:68`) and the assertion at `left.rs:104` have `<ref>` in the command; then the name, the quotes, the ID, and what goes with the ref.

In `crates/host/tests/store/`:

| Test | Has to hold then |
|---|---|
| `names.rs`: `a_temporary_ref_of_another_shape_goes_only_on_the_word_of_a_person` (98) | New name `a_temporary_ref_of_another_shape_stays`: `tidy_undisturbed` leaves it too, `strange_refs` is 1 and not 0. This is the test of `ARefOfOthersIsLeftToThem` in the host crate |
| `names.rs`: `a_person_removes_strange_refs_as_far_as_the_filesystem_allows` (228) | goes; there is nothing left that it is about |
| `names.rs`: `a_ref_with_a_name_that_is_not_text_stops_nothing` (41, the count at 66), and lines 155 and 182 | the counts after `tidy_undisturbed` |
| `check.rs`: `the_refs_in_the_way_are_those_below_or_above_a_ref_of_the_register` (849) | the lines with `clear_the_way` go. In their place: with the ref there a write of ours fails, after the command it gets through. The names below `refs/register/remotes/` come in |
| `check.rs`: `a_ref_in_the_way_without_an_object_id_is_named` (900) | the line with `clear_the_way` goes |
| `check.rs`: `a_symbolic_ref_in_the_way_goes_without_the_ref_that_it_stands_for` (924) | the same of the command that is printed: the symbolic ref goes, the other stays |
| `commands.rs`: `the_store_runs_these_commands_and_no_other` (35; lines 60, 80, 81, 124) | the `update-ref` with `option no-deref` leaves the list; what reads a ref of others and the second `index-pack` come in |

`index.rs:37` and `:194`, `leftovers.rs:124`, `crash.rs:286` and `measure.rs:90` call `tidy_undisturbed` and count no strange ref; they should pass as they are.

End to end: the last part of `repair_removes_temporary_refs_of_another_shape_only_on_the_persons_word` (`tests/e2e/tests/verify_repair.rs:475`), which is the architect's to change.

They stay as they are: `things_of_others_are_no_leftovers`, `a_ref_of_the_register_that_is_not_known_counts_too`, `a_write_keeps_temporary_refs_of_another_shape_and_doctor_counts_them`, and the tests of `crates/host/tests/store/strangers.rs`.

### New tests, by name

In `crates/cli/tests/cli/repair.rs`, unless the row says something else, and with both Gits.

| Test | Promise | What it does |
|---|---|---|
| `what_a_ref_of_others_leads_to_is_never_deleted` | `WhatOthersNamedIsNeverDeleted` | Generated: the ref in the way, strange, or `refs/heads/mine`; what it leads to in a refused pack, in a pack with its index and older than two weeks, or loose and old; with locks and without; `repair`, then twice `repair --nothing-running`, then a purge of another session and one `repair --nothing-running` more. Every object that the ref led to can be read afterwards, or is in the pack that Git refuses |
| `a_ref_of_others_is_left_to_them` | `ARefOfOthersIsLeftToThem` | In the same runs the refs that are not the register's are the same before and after each command, name and ID |
| `the_command_for_a_ref_works_as_it_is_printed` | the advice of D101 | Names with `$(…)`, `;`, a backtick, `'` and bytes that are no text. The printed line is run with `sh -c`: the ref is gone, no other is, nothing else was run, and a write of ours gets through. When the ref has moved since, the command fails and the ref stays |
| `a_ref_that_git_cannot_walk_is_named_wherever_it_is` | `NoLeftoverStays`, `RepairSaysInOrderOnlyWhenItIs` | `refs/heads/mine`, a strange ref, one in the way and a copy of a remote's ledger, each with its commit, tree or blob gone and with an empty file; and `HEAD`. Both forms of `repair`: status 2 and the way out each time, and `doctor` names the ref with the fix `repair`; after the way out `repair` ends with 0 and packs |
| `a_ref_whose_only_copy_is_damaged_in_a_pack_has_its_command` | `NoLeftoverStays` | `refs/heads/mine` and one in the way. The pack is named, with the backup, and then the ref, with its command. Once with the command: the next `purge` of a session ends with 0. Once with a whole copy of the pack in its place: `repair` ends with 0, or names the one in the way, and everything can be read |
| `beside_a_damaged_file_no_ref_of_others_is_to_be_deleted` | `WhatOthersNamedIsNeverDeleted` | A cut loose file of what the ref leads to, the whole copy in a pack without its index: no command. When the pack has its index and the file is moved away the content is there |
| `beside_an_index_that_git_cannot_read_no_ref_of_others_is_to_be_deleted` | `WhatOthersNamedIsNeverDeleted` | The index is named and no command. When it is moved out as printed, the next `repair` makes a new one and everything can be read |
| `a_damaged_index_is_told_from_a_damaged_pack` (`crates/host/tests/store/index.rs`) | the same | Seven kinds of a damaged index (empty, cut in the middle, cut by its last 40 bytes, other bytes at the beginning and in the table after it, a wrong ID, a wrong place): it is in `indexes`, and no object names the pack. Three kinds of a damaged pack (bytes, cut, its end): the other way round. A whole pack with its index is in neither |
| `a_damaged_index_of_a_pack_that_nothing_needs_is_named` (`repair/in_pack.rs`) | `NoLeftoverStays` | No ref needs the pack, and it is three weeks old. `repair` ends with 2 and names the index, with nothing of two weeks. When it is moved out as printed, the next `repair` ends with 0 and has packed |
| `a_look_that_failed_gives_no_command` | `WhatOthersNamedIsNeverDeleted` | Generated: a ref of others leads into a refused pack, and each call of `repair` fails once, one in each run. No answer has a command for that ref |
| `what_was_moved_out_can_come_back_before_a_ref_is_deleted` | `WhatOthersNamedIsNeverDeleted`, `NoLeftoverStays` | Only `refs/heads/mine`, or one in the way, leads into a pack that Git refuses. The pack is moved out by the path that `repair` prints. The next `repair` ends with 2 and has the command and the sentence about what was moved out. Copied back: `repair` makes the index, everything can be read, and it ends with 0 or, for the one in the way, names the command. Once more with the printed command run in between: the copy outside is still whole |
| `a_purge_beside_a_ref_that_git_cannot_walk_ends_with_what_repair_says` (`purge/left.rs`) | `APurgeIsFinished`, `FinishedHereIsGone` | Once with the commit of the ref gone, once with the only copy of its blob damaged in a pack. The purge ends with 2 and names `repair`; `repair` names the ref; after the command the purge ends with 0 and nothing of the session is in the store |
| `a_purge_after_a_pack_came_back_takes_what_it_brought` (`purge/left.rs`) | `FinishedHereIsGone` | A pack without its index that Git refuses has the session. It is moved out as printed, the purge ends with 0, the pack is put back, and `repair` makes its index. The same `purge` again ends with 0, and nothing of the session is in the store |
| `captures_wait_behind_a_ref_in_the_way` (`drain/leftovers.rs`) | `QueuedIsNeverLost`, `TheLedgerCatchesUp` | A hook's event of a session whose name is blocked: the event stays, `status` counts it, after three drains too, and after the command `repair` writes it |
| `a_temporary_ref_of_ours_without_an_id_goes` (`crates/host/tests/store/names.rs`) | `NothingTemporaryStays` | An empty file and one with other bytes at `refs/register/tmp/<run>/ledger`: the next writer takes them away, without locks only when they are an hour old, and `git gc` gets through |
| Without locks (packet M4-8): `a_ref_of_others_does_not_keep_repair_from_its_end` (`purge/lockless.rs`) | `OneRepairIsEnough`, `RepairOfAnOrderedStoreWritesNothing` | Beside `refs/heads/mine` with content of its own `repair --nothing-running` ends with 0, and a second one starts no Git that writes |

### What `d35.sh` then shows

For `refs/register/sessions/cd` (in the way) and `refs/register/tmp/newer-version` (strange):

- **Beside the refused pack.** All three runs before `rm oom` end with 2, `repair` alone too. They say that the pack has no index and stays because a ref needs it. They name the ref, without a command: "see first what is said about the pack that has no index". The strange one is named too, because what it leads to cannot be read there. `pack: there, index none` after each.
- **After `rm oom`** the last run makes the index. For the ref in the way it ends with 2 and prints the command with the ID. For the strange one it ends with 0 and mentions one ref that does no harm. The last line is `commit, blob: there there`, where it was `GONE GONE`.
- **With an index from the beginning:** `there there` after both runs, as before. For the ref in the way both end with 2 and print the command; for the strange one both end with 0.
- **"others: moved out"** (`refs/heads/mine`): `repair` beside the store without the pack ends with 2, where it ended with 0 and said nothing of the ref. It says that the ref leads to something missing, what to do first when a pack was moved out, and the command. After the pack is back, `repair` ends with 0, and the last line is `there there`.
- `refs/register/ledger/x` is skipped, because Git lets nobody make it beside a ledger.

This is what I expect from reading the script and the code. I could not run it: it needs a built program, and this round builds nothing.

## What changed

- `verification/models/store/Store.tla`: the refs that are not gitregister's (`Theirs`, `refs.theirs`) in the place of `w.mine` and of the temporary ref "of a newer version"; what a command has said of such a ref (`told`, `Said`, `MayBeNamed`); a pack whose index Git cannot read (a new kind of file); three steps of the person (`DeletesTheirRef`, `MovesOut`, `PutsBack`), and the purge that is run again; the rule of D101 in `Remove`, `Release`, `AsksStore`, `LookLast`, `Forgets` and `GcWrites`; the promise `WhatOthersNamedIsNeverDeleted`; `ARefOfOthersIsLeftToThem` in the place of `AStrangeRefStaysWithoutTheWord`; the worlds; the header with its tables.
- `Store.purge.cfg` and `Store.purge.full.cfg` have both promises, `Store.cfg` and `Store.full.cfg` the second one. The two `.ends` files are as they were.
- `verification/models/README.md`: a row for the new promise, one in the place of the old one, and ten rows that got a clause or a test.
- This report. Nothing else in the tree: no product code, no test, nothing under `docs/spec`, and not `verification/models.txt`.

## Evidence

TLC 2.19 from the dev shell, through `scripts/qa/tla.sh one`, two workers, on the cloud machine (4 cores). It is about 1.5 times slower than the Mac of round 7b. With two workers a trace can be one to three states longer than the shortest one.

**The configurations** on the text that is in the tree (sha256 `07c681699730`; the runs were on a text that differs from it in comments only, `3e6b3fafcdc8`):

| Configuration | Round 7b's text | Now | Result |
|---|---|---|---|
| `Store.cfg` | 190,139 states, depth 83, 21 s | 190,137, 83, 26 s | no error |
| `Store.purge.cfg` | 244,347, 101, 23 s | 362,927, 101, 40 s | no error |
| `Store.ends.cfg` | 27,583, 77, 57 s | 30,614, 77, 79 s | no error |
| `Store.full.cfg` | 2,794,335, 101, 178 s (on the Mac) | 2,766,101, 101, 327 s | no error |
| `Store.purge.full.cfg` | 5,073,542, 151, 314 s (on the Mac) | 11,032,349, 151, 1,555 s, about 200 s of which it stood still for shorter runs | no error |
| `Store.ends.full.cfg` | 579,174, 112, 1,156 s (on the Mac) | 619,845, 112, 3,669 s, beside a gate and the runs of a second modeler (the text of the first pass: 603,013, 112, 2,348 s, beside fewer) | no error |

`Store.full.cfg` has 28,234 states fewer than before, and no world was taken out or made smaller. A strange ref lies in two of its worlds, and `repair` no longer deletes it. So the states are gone in which that ref is gone: `NoLocksRepair` with two kills has 145,845 in the place of 174,077, and `Strangers` 229 in the place of 231. That is the whole difference.

**The limits of the gate.** `Store.ends.full.cfg` is the nearest to the 3,600 s of a line. Its last run took 3,669 s on the shared machine, with a longer limit; that would have failed in the full gate. The same model took 2,348 s with less beside it. So until it is split, run the full gate with nothing else on the machine. Part 2 of this round changes these configurations and splits it. `Store.purge.full.cfg` took 1,555 s. The split loses nothing: `LongWorlds` and `LongRemovals` are two sets already, and no behaviour goes from one world to another, so two configurations check the same as the one.

**`APackWithoutItsIndexStays` asks who took the pack.** Only `repair --nothing-running` removes a pack that gets no index, itself or with the `git gc` that it has started, and that `gc` can outlive the command. In the long configuration a person types `repair` without the word while such a `gc` is still at work, and an older Git deletes the packs in that moment (25 states, without locks, two kills). Nothing that a ref needs can go that way, because such a `gc` stops before that when it cannot read all that the refs lead to. So the promise asks with which word that `gc` was started, and not which `repair` is there now. It also lets a `gc` that nobody sees delete the very pack that a person has put back. Each of its clauses is needed: without the one for the pack that was put back it fails after 30 states (`OthersMoved` (session, refused), without locks), without the one for the unseen `gc` after 6 (`UnseenHalf`).

**The worlds one by one.** Besides the configurations, 222 worlds were run one by one with every promise about states and steps, on the text of the first pass: the 44 of the comparison, 87 more of the same kind, nine in which the person moves the pack out, five with two such refs at once, and 77 with two kills. 220 hold. In the other two `transcript --fetch` gives the false alarm of "What needs your word", point 6 (`WhatIsRefusedIsGone`, 20 states), and every other promise holds there. The largest has 1,909,203 states. The worlds that this text adds (what the ref leads to is damaged in a pack, or lies beside an index that Git cannot read; two refs at once beside a pack that is moved out; a pack that comes back after a purge) are all in the configurations.

**The promises over time** hold in each of these, where `repair` gets the word when it is needed (states): a ref in the way beside a pack with its index, with locks and without (757 / 1,041); beside a cut file and a pack without its index (601 / 824); a strange ref without an ID (586 / 559); a ref that leads to the session that is purged (1,077; 6,450 in the way and without locks; 7,005 strange and with locks); one that leads to something missing (4,031); one whose object is damaged in a pack (618; beside a purge and without locks 4,089); a hook behind a ref in the way (25,782 with locks, 8,094 without); a refused pack that the person moves out (1,485 / 3,490), also beside a cut file (1,855 / 4,470) and beside a damaged copy in another pack (3,359); an index that the person moves out (936 / 1,428); and a pack that comes back after a purge (20,776).

**Each part taken back alone.** In brackets: where the ref is, and where what it leads to lies. There are locks unless the row says something else. The rows with a star were measured on the text that is in the tree, the others on that of the first pass; the parts that these take back are the same in both.

| What is done in place of the rule | The promise that fails | States | World |
|---|---|---|---|
| A ref in the way goes with the word (today) | `WhatOthersNamedIsNeverDeleted` | 10, 13 | (session, refused), (session, packed) |
| | `ARefOfOthersIsLeftToThem` | 5 | (session, packed) |
| A strange one goes with the word (today) | `WhatOthersNamedIsNeverDeleted` | 13, 16 | (tmp, packed), the same without locks |
| | `RepairOfAnOrderedStoreWritesNothing` | 19 | (tmp, packed) |
| It goes like any temporary ref | `ARefOfOthersIsLeftToThem` | 4 | `Strangers` |
| `repair` does not name one in the way | `NoLeftoverStays` | 34 | (session, packed) |
| It names them only with the word | `NoLeftoverStays` | 26, 12 | (session, packed), without an ID (tmp, packed) |
| It names only those in the way | `NoLeftoverStays` | 20 | without an ID (tmp, packed) |
| It names them only at its last look | `NoLeftoverStays` | 22 | the same |
| One in the way is no disorder | `RepairSaysInOrderOnlyWhenItIs` | 16, 29 | (session, packed), the same without locks |
| One that Git cannot walk is none | `RepairSaysInOrderOnlyWhenItIs` | 9 | `OthersLost`, and without an ID |
| It does not say what goes with the ref | `WhatOthersNamedIsNeverDeleted` | 22 | (session, packed) |
| A removal names the ref and does not say it (today) | `WhatOthersNamedIsNeverDeleted` | 42, 40, 47 | `SomebodyKeeps`, `OthersKeep` (session), the same without locks |
| It says that nothing is lost with one without an ID (today) | `WhatOthersNamedIsNeverDeleted` | 22 | without an ID (session, packed) |
| It does not say that what is missing goes too * | `WhatOthersNamedIsNeverDeleted` | 24, 25 | `OthersMoved` (session, refused), the same without locks |
| Nor that what is damaged in a pack does * | `WhatOthersNamedIsNeverDeleted` | 24, 25 | `OthersMoved` (session, ruined refused), the same without locks |
| A command beside a pack without an index * | `WhatOthersNamedIsNeverDeleted` | 14, 15, 14 | (session, refused), the same without locks, without an ID (tmp, refused) |
| A command beside an index that Git cannot read * | `WhatOthersNamedIsNeverDeleted` | 29 | `OthersPurge` (session, index) |
| A command beside a damaged file * | `WhatOthersNamedIsNeverDeleted` | 23, 25, 29 | (session, cut) without locks, `OthersPerson`, `OthersTwo` |
| A run that did not look for packs takes that for "none" * | `WhatOthersNamedIsNeverDeleted` | 29 | `OthersMoved` (session, refused) without locks |
| No command beside a copy that is damaged in a pack * | `NoLeftoverStays`, `APurgeIsFinished` | 20, 38 | (tmp, ruined); `OthersPurge` (session, ruined) without locks |
| Step 5 counts what the refs of others lead to (today) | `OneRepairIsEnough`, `RepairOfAnOrderedStoreWritesNothing` | 22, 23 | (tmp, packed) without locks |
| Nobody runs the purge again when a pack is back * | `FinishedHereIsGone` | 25 | `MovedPurge` |
| `repair` packs at once then, and nobody purges again | `FinishedHereIsGone` | 50 | the same |
| A removal does not say how to delete the ref | `APurgeIsFinished` | 50 | `SomebodyKeeps` |
| Nobody deletes the ref that was named | `NoLeftoverStays`, `APurgeIsFinished` | 34, 50 | (session, packed), `SomebodyKeeps` |
| Nobody moves the pack out | `NoLeftoverStays` | 22 | `OthersMoved` (session, refused) |
| Nobody moves the index out, or `repair` does not name one that nothing needs * | `NoLeftoverStays` | 20, 22 | `OthersMoved` (session, index); the same without the ref |
| What a `gc` that failed has left stays * | `OneRepairIsEnough` | 10 | without an ID (tmp, packed) |
| `repair` packs each time * | `RepairOfAnOrderedStoreWritesNothing` | 21 | (session, packed) |

**The older rows of the header's tables.** 13 of the changes there are about worlds or steps of `repair` that look different since this round. Each was made again, on the text before and on that of the first pass, and 31 promises were measured. Each fails or holds as before, and the lengths are the same, within the one to three states by which two runs of one text differ too. One trace is longer: with "a pack goes when it is an hour old" `RepairSaysInOrderOnlyWhenItIs` fails after 71 states, and no longer after 61 (`NoLocksRepair`). The header has the new number. The other rows of the tables are from the rounds before and were not run again.

**Real Git, 2.56.1 and 2.34.8, stores of `mktemp -d` only.** The scripts and their output are in `.work/_scratch/store-r7c1/git/` and `.work/_scratch/store-r7c1b/git/`, which Git does not track.

- *The write.* Beside a ref in the way every transaction that names our ref ends with 128, also one that only checks it. One that does not name it gets through.
- *The ref and its content survive.* With the ref there everything that it led to was whole after two `git gc` in the forms of gitregister, in 48 of 48 cases with each Git: single or packed, young or old, `--prune=2.weeks.ago` and `--prune=now`, three names. With the ref deleted, what is old goes with the next `gc`, and everything goes with `now`.
- *The command works in every state in which it is advised,* at four places in the store: the commit is there, is missing, is only in a pack without its index, is cut, is an empty file or no object; the ref names a blob, a tree or a tag; the ref is symbolic; it is in `packed-refs` alone, or in both places. With another ID Git ends with 1 and the ref stays. Ours could be written afterwards each time. Only a symbolic ref that leads nowhere wants the command without an ID.
- *A bundle keeps it.* `git bundle create <file> '<ref>'` works for a ref that names a commit, a tag, a tree or a blob, and everything is there after a `git fetch` from it.
- *A ref without an ID* (an empty file, other bytes, 39 digits, zero bytes): no command of Git removes it, and each `git gc` ends with 128 beside it. With the file moved out by hand `gc` gets through. When `packed-refs` has an older value of that ref, the ref is there again with it. So `repair` is run again afterwards.
- *A ref whose commit, tree or blob is gone:* each `git gc` ends with 128, in 18 of 18 cases. The command ends with 0, and the next `gc` too.
- *The only copy is damaged in a pack that has its index:* each `git gc` ends with 128 as long as a ref leads there. The command ends with 0. After it `gc --prune=now` gets through at once. The form that keeps two weeks gets through when the pack is older than that, and ends with 128 until then (16 of 16); `repair` has words for that already.
- *An index that Git cannot read,* in seven kinds: Git finds nothing of the pack (or not the one object). A `gc` that keeps two weeks ends with 128, also when nothing needs the pack, and when that is 22 days old it does so in five of the seven kinds with 2.34 and in six with 2.56. `gc --prune=now` ends with 0 and deletes the pack when no ref needs it, and ends with 128 when one does. `git show-index` ends with 0 for three of the seven. `git index-pack` beside nothing accepts the pack in all seven, and the store then lacks an object that the new index names; it refuses each of three damaged packs. With the index moved out of the store Git makes it anew, the object can be read, and `gc` gets through (14 of 14).
- *`HEAD`* with an ID whose commit or blob is gone: `git gc` ends with 128. After `git symbolic-ref HEAD refs/heads/<name>` it gets through.
- *Beside a `git gc` at work* 100 of 100 deletions got through, the `gc` ended with 0, and nothing was gone that another ref led to. Beside a `packed-refs.lock` that somebody left, Git ends with 1 after about a second, and the ref stays.
- *Quoting.* A name can have `$(…)`, `;`, a backtick, `'` and bytes that are no text. Pasted without quotes, as `repair` prints names today, one such name ran a command. In single quotes, and with `"$(printf '…\377')"` for bytes that are no text, the printed command deleted that ref and nothing else.
- *Another name in place of the deletion* (candidate E) works in one transaction where the commit can be read, and `git bundle create` works there too.

## Second pass

A second modeler with a fresh context took the text of the first pass as a draft, compared it with the specification and with the code of the unfinished purge, and changed this:

- *A copy that is damaged in a pack with its index* was in no world of these refs. The unfinished purge gives no command there. That is a dead end, and two promises fail (20 and 38 states). The command is given now, after the word about the backup.
- *An index that Git cannot read* was not in the model at all. It counts like a pack without an index now. The code cannot tell every such index from a damaged pack, and with the command in the first case it has to; Git can (above). And the code asks for such an index only when an object cannot be read. When nothing needs the pack, it says that Git drops it after two weeks, and beside most of these indexes that is not so.
- *What `repair` says that goes with the ref* named only what is missing. It has to name what is damaged in a pack as well (24 states).
- *The command waited for every pack without an index,* also when everything that the ref leads to could be read. No promise needs that, so it no longer does.
- *A pack that comes back after a purge* was an open point, and is decided: the purge is run again.
- *Three promises say more than in the first pass.* `OneRepairIsEnough` and `RepairOfAnOrderedStoreWritesNothing` had left out every store with a ref that a person has to delete. They speak of what is gitregister's own there now. `APackWithoutItsIndexStays` let any program take a pack while a `repair --nothing-running` ran, and any `gc` one while some pack had been put back. It names the program and the pack now. `RepairSaysInOrderOnlyWhenItIs`, `NothingTemporaryStays`, `APurgeIsFinished` and `NoLeftoverStays` are as the first pass left them, and as wide as they have to be.
- *The words* for §5.1, D101 and point 14c were put in order and agree with each other, and "What needs your word" has a recommendation for each point.

*For whoever has built point 14c from the text of the first pass,* these are the differences:

- *Built.* A ref that can be read has its command also beside a pack without an index, a damaged index holds a command back, and a copy that is damaged in a pack does not (point 3). A look that failed is no "none" (4). `git index-pack` decides what is damaged, in the place of `git show-index`, and is asked also after a `gc` that failed (5). A temporary ref of gitregister's own without an ID goes as a file (8). `is_in_the_way` knows the copies of a remote's refs, and `Place::all_refs` goes (1, 2). `doctor` names what Git cannot walk too.
- *Words.* "What cannot be read" stands where "what is missing" stood. New or changed are the rows about an object that is damaged in a pack, the index that Git cannot read, the end of the refused pack ("run that purge again"), the damaged pack, a session that cannot be read, and the store that could not be packed, and the line about a refused write.
- *Tests that change.* `beside_a_pack_without_an_index_no_ref_is_to_be_removed` changes in another way. Five more change: the last three of the first table, and two in `in_pack.rs`.
- *New tests.* Seven: `a_ref_whose_only_copy_is_damaged_in_a_pack_has_its_command`, `beside_an_index_that_git_cannot_read_no_ref_of_others_is_to_be_deleted`, `a_damaged_index_is_told_from_a_damaged_pack`, `a_damaged_index_of_a_pack_that_nothing_needs_is_named`, `a_look_that_failed_gives_no_command`, `a_purge_after_a_pack_came_back_takes_what_it_brought` and `a_temporary_ref_of_ours_without_an_id_goes`. `a_ref_that_git_cannot_walk_is_named_wherever_it_is` and `a_purge_beside_a_ref_that_git_cannot_walk_ends_with_what_repair_says` have one case more each.

## Not done, and known gaps

- **`Store.ends.full.cfg` can go over the limit of the full gate on a busy machine** (3,669 s against 3,600 s, see "The limits of the gate").
- **Trials not finished in the first pass:** `OthersSync` without locks (stopped at 2.5 million states, no error until then), and the person who moves the pack out beside a hook.
- **Not run:** the program, `d35.sh`, cargo, and any test. What the code does is from reading it.
- **In the model a ref of others leads to one object.** So a ref whose commit is missing *and* whose blob has a damaged file beside it is not there. By the rule there is no command as long as that file is there.
- **The check of the ID is tried with Git and is no step of the model.** Nobody moves a ref of others there.
- **Words, names and quoting are in no model.** The test `the_command_for_a_ref_works_as_it_is_printed` has to hold them.
- **Not in the model,** and by the same rule: a copy of a remote's ref that is damaged or in the way, a temporary ref of gitregister's own that holds no ID, and an index in which only one ID or place is wrong.
- **A new ref of others that comes while `repair` works** is not in the model. gitregister deletes none, so there is nothing that it could do to it, but the run can say "in order" a moment too early.
- **The patch of the unfinished packing** (the appendix) no longer goes onto `Store.tla` as it is. 17 of its 24 parts do, five of them only loosely, so read those. Seven have to be merged by hand: a field each in `NoJob`, the packs and single objects at the start (`Init`), `Remove`, `GcWrites`, the condition in `RepairOfAnOrderedStoreWritesNothing`, and two about the fields of a world. `w.mine` has become `w.theirs`, a set of refs.
- The comments "proposed for D96, point 7" and "the two keys" in the text are as they were. They belong to the packing round.

## Out-of-scope observations

- §5.1 contradicts §5.6: one says that every ref under `refs/register/tmp/` is the register's, the other that an unknown name is somebody else's. D101 decides it, and the sentences above have it.
- No document says that `repair --nothing-running` deletes a ref in the way. Only packet M2-6 (line 83) has it.
- The name of a ref is printed without quotes in today's advice (`leftovers.rs:103`), and Git allows a name that a shell would run.
- When only the end of a pack is damaged or cut, Git reads nothing of it, although each object in it can be whole. The advice "whatever is whole in it is read as before" is not true there. The words above say "whatever Git can still read".

GATE-BLOCKED: `verification/models.txt` names the promise `AStrangeRefStaysWithoutTheWord`, which the model no longer has. The lines that it needs are under "For the architect". Nothing outside the models changed, so the rest of `scripts/gate fast` was not run.

---

## State at the pause (2026-12-28), round 7c unfinished

The owner paused the project while round 7c was in work. This section says where it stands. Below it is the report of round 7b, unchanged.

**The model files are those of round 7b.** (They were at the pause. Round 7c, part 1, has changed them since.) Everything under `verification/models` in my copy (`.work/model-store`) is the same, byte for byte, as in the main tree at `b1719b2` (`Store.tla`: sha256 `72c1c7afb46f`). No model file is half written, and there is nothing to take from round 7c but this section and the appendix.

### What is written

The new text of `Store.tla` is a draft beside the model. The appendix at the end of this file has it as a patch. It applies to the `Store.tla` of round 7b and was made with the scripts `e1.py` and `e2.py` in `.work/_scratch/model-store/round7c/`, which Git does not track. **Do not land it:** its header is still that of round 7b, and it has not been through the fast gate. What it changes:

- **How a `git gc` packs** (`Forms`, `Stay`, `LeftOut`, `NamesIn`). "all" reads the copy that is whole. "usual", "big" and "auto" go by names, as Git does beside a `.keep`, over a person's `gc.bigPackThreshold`, and with `--auto`. gitregister's own `gc` has "all" (D96, point 9). A person's has it only when the store has the keys.
- **A drain removes the files that are no object right before its `gc`** (`Clears`, `MustAsk`; D96, point 9 c).
- **Empty files go before a write** with the lock, and also before the `git fetch` of a `sync` (`IsEmpty`, `Look`, `Remove`, `StartFetch`; D96, point 10). `FetchEnds` fails beside a damaged single file, as Git does.
- **Promises:** `ACommandFailsForAReason` is new, and `ADrainCanPack` has a second part, for the drain's clearing.
- **Worlds:** `RottenWorlds` (a damaged copy in a pack beside a whole single file, with a drain, a `sync`, a purge or a person's `gc` at work) and `EmptyWorlds` (an empty file with the name of what is written next). `EmptyHalf` is now one of these, and its old case is `ZerosHalf`.

### What was checked

Two runs of TLC on the draft, both finished before the pause, with every invariant and step property of the module and the new one. I made the configurations for them; they are not the `.cfg` files.

| Worlds | Distinct states | Depth | Result |
|---|---|---|---|
| `SmallWorlds`, those of `Store.cfg` | 190,139 | 83 | no error |
| The 13 worlds that are new or changed | 29,685 | 64 | no error |

**This does not show that the new rules are needed.** No rule was taken back yet, so nothing shows that the new text bites. Not run on the draft: `SmallRemovals` (`Store.purge.cfg`), any promise over time (`Store.ends.cfg`), two kills, and the full gate.

### What is only planned

- Each rule taken back alone (part c of the order), the cost for the promises about hooks (d), the tests, the README rows and the lines for `models.txt` (e), the sentences for ARCHITECTURE 5.1 and D96 point 7.2 (e), and what packet `M3-23` needs (f).
- The header: "Not exact here, and it hides a fault" goes, the tables get rows for points 9 and 10, and every row and bite is measured again. In the body, "the two keys" and "proposed for D96, point 7" are out of date in several comments.
- The whole case of the ref in the way.

### Tried with real Git

Both Gits (2.56.1 and 2.34.8), in temporary stores. Scripts and outputs are in `round7c/real/`.

- **A `git fetch` beside a damaged single file of an object that it brings** (empty, zeros or other bytes, cut; blob, tree, commit) ends with 128 in 18 of 18 cases, and leaves an unfinished pack when it is a blob or a tree. With the empty file removed first, 6 of 6 get through. When a pack has the object whole, 18 of 18 do. So "before a write" has to include every `git fetch` into the store. In the code that I read (`.work/accept-m44a`) nothing tidies before `Transport::fetch` (`crates/host/src/transport/fetch.rs`).
- **A person in a store with the four keys** of D72 and D96 point 10: `git gc` keeps the last whole copy. `git gc --auto`, `git maintenance run --auto` and a typed `git fetch` lose it, 3 of 3 with each Git; `git maintenance run` loses it with 2.56.1. With `gc.auto=0` as well, only `git maintenance run`, with and without `--auto`, still loses it, and only with 2.56.1. With `maintenance.strategy=gc` on top, that one is safe too.
- **`git maintenance run` of 2.56.1 packs the refs** although the store has `gc.packRefs=false` (against rule 4 of D72). With `maintenance.strategy=gc` it does not.
- **More than 6,700 young single objects that nothing reaches:** after a `gc` that packs everything the store is due again at once with 2.34.8, and not with 2.56.1. With `--auto`, as today, it is due again with both.
- **Time under the lock**, on a busy machine. The run with 2.34.8 at 3,000 MB was stopped at the pause.

| Packs | Git | Only what is new | Everything |
|---|---|---|---|
| 824 MB | 2.56.1 | 2.3 to 2.7 s | 6.2 to 7.6 s |
| 870 MB | 2.34.8 | 3.4 to 4.3 s | 6.7 to 8.2 s |
| 2,473 MB | 2.56.1 | 3.8 to 4.8 s | 15.9 to 23.7 s |

### Thoughts on the packing rules (not checked by the model)

- `AHookNeverWaits` should not change, because a hook never looks at the lock. The cost is with commands: they give up after 10 seconds, so beside a drain that packs everything in a store of about 2.5 GB one can end with status 2.
- That makes the alternative of D96 point 9 worth another look for large stores: `--auto` as long as `git count-objects -v` says `prune-packable: 0`. It held as a variant in round 7b.
- A drain can pack everything again and again: with 2.34.8 (above), or beside damage at which each `gc` stops. One idea is that a drain does not try again for a day, and `repair` always does. That needs a place to keep the time, so it is the architect's decision.
- Two more keys for a person's Git would close what the trials show: `gc.auto=0` and `maintenance.strategy=gc`. The draft has the first in a comment, marked as proposed.
- Point 9 c, the drain's clearing, is the rule most likely not to bite. The second part of `ADrainCanPack` was written to hold it.

### Thoughts on the ref in the way (not checked by the model, and nothing for an implementer yet)

*Round 7c, part 1, has checked them: see the section on top. The second way is real, and the fourth candidate is the rule, with four additions.*

Nothing of this case is in the draft. It comes from `docs/plan/reviews/M4-4a-purge-audit-round6b.md`, finding 2, and packet `M4-4a` point 14c waits for it. All of this is from reading the model and the code, and none of it from a run:

- **The model cannot see the loss today.** `Remove` has the step for a strange temporary ref: it goes on the person's word, in the same step in which the pack stays because `seen.walks` counts that ref. But the only such ref in the worlds (`Strange`) names nothing. And once a ref is gone, `Held` no longer has its objects, so `WhatIsNeededIsNeverDeleted` says nothing about them. A ref in the way has no step. For the store it seems to be the same as a strange ref.
- **What is missing** is a promise that whatever such a ref led to at the beginning, and had a whole copy, is never deleted; and worlds in which it leads into a refused pack, into a pack with its index, and into a damaged one, with locks and without.
- **With locks and without the word** neither the ref nor the pack should go, and a removal leaves both.
- **I expect a second way to the same loss, through a pack that has its index.** When the ref is gone, the next removal prunes its objects at once. Without locks step 5 of the same `repair --nothing-running` would do it, and with locks the `gc` of the same run, when the objects are older than two weeks. If that is so, none of the three candidates closes it, because all of them still delete the ref: (A) no such ref goes while a refused pack stays, (B) none goes that leads into a pack without an index, (C) they go and the pack is remembered. (C) also needs a file and a format.
- **A fourth candidate:** gitregister deletes no ref whose name it does not give, with the word either. `repair` names it, with the ID that it holds and the command that deletes it. That is what §5.6 does for the refs of others. It would cost the person one command more, change what D35 says, and change the tests that pin it (`a_ref_in_the_way_goes_only_on_the_word_of_a_person` and `strange_refs_go_only_on_the_word_of_a_person` in `crates/cli/tests/cli/repair.rs`, and others in `crates/host/tests/store/`).

### The next three steps

1. **Done in round 7c, part 1 (the section on top).** *What stood here:* **The ref in the way, if the purge is to land first;** it does not depend on the packing. Write the worlds and the promise named above. Run today's rule and see it fail. Then run (A), (B), (C) and the fourth, each as a change of the text. Only then write the sentence for ARCHITECTURE 5.1 and for D35 or D96, and the tests for point 14c.
2. **The packing.** Apply the patch of the appendix. (`Store.tla` has changed since: 17 of the 24 parts go in, seven have to be merged by hand; see "Not done, and known gaps" on top.) Run it with the worlds of `Store.purge.cfg` and `Store.ends.cfg`, and the new worlds with two kills. Then take back each rule alone, and note the promise and the number of states: a drain with "auto"; our own `gc` with "usual"; the drain's clearing; empty files before the write of an `import`, of a drain, of `repair`, before a fetch and with the word; each key of a person. A rule that breaks nothing is to be reported and not kept.
3. **Then the rest of a round:** the header, all rows and bites again on the new text, `ACommandFailsForAReason` in the `.cfg` files, the six configurations, the README rows, the lines for `models.txt`, the sentences for the specification, and what `M3-23` needs. That packet touches `pack` in `crates/cli/src/drain.rs`; `pack.rs`, `leftovers.rs` and `apply.rs` in `crates/host/src/store_io/`; and `Transport::fetch`.

### Stopped and left

- Stopped: the timing trial `q4.py` (process 79916) and the `git fast-import` that it had started (33971). Both were mine. No TLC was running.
- Left on disk, because nothing was to be deleted: `/private/tmp/claude-501/s/316734722964/scratchpad/r7c-wdqyd0jp`, 3.8 GB, the temporary directory of that trial. Nothing in it is needed.

---

MODEL: store

STATUS: done (round 7b: a rule in the place of D96 point 5; way 1 for `transcript --fetch` as the gated text; `gc.pid`; D96 points 1 to 3; the sentences of D94 read against the model; and a new fault, found on the way: gitregister's own `git gc` can delete the last whole copy of an object)
REQS: REQ-STORE-007, REQ-PRIV-002, REQ-SYNC-007, REQ-INST-006, REQ-NFR-004

**In short**

- **D96: there is a rule in the place of `git prune-packed`.** The model has it as its text, marked as proposed. When the leftovers are gone, `repair` removes loose files that are no object, but not one that is all that is left of what a ref needs. It runs its `git gc` also when it could not read an object, and looks again afterwards. A removal removes such files right before its `gc`. The healing is done by a `git gc` that packs everything. Every promise holds, and each part of the rule taken back alone breaks one. I repeated the sweep of the round 6 audit with the program that the auditor used: with the rule done by hand first, `repair` and `verify` end with 0 in 196 of 196 cases with each Git. Without it they do in 74 with Git 2.56.1.
- **New, and in the product on `dev` today: gitregister's own `git gc` can delete the last whole copy of an object.** It takes a damaged copy in a pack beside a whole loose file. The `gc --auto` of a drain goes by names there. In a store that the program made, the last whole copy was gone in 14 of 14 cases with each Git, and `verify`, which had passed before, failed in 8. Beside a pack with a `.keep`, which a killed `git fetch` leaves, the `gc` of `repair` does it too, and in 12 of 14 cases `repair` then says that all is in order. The cure is small. I have tried it in the model and with real Git, but it is not in the gated text: it changes D30, so it is yours to decide (decision 1).
- **Both of my earlier proposals were wrong, and I had sent both before the model had them.** `git prune-packed` deletes the last whole copy (4 states). A second `gc` with `--prune=never` would leave a removal waiting for ever, and if it counted as the removal's own, the purge would say "finished" with the whole session still in the store. The model has 23 worlds with damaged copies now, and each of the two fails there.
- **A `gc` in a store that is not whole makes nothing worse, but for one thing:** where a blob is gone or damaged, each one leaves an unfinished pack, nearly as large as the store. `repair` has to remove that.
- **D96 points 1 to 3 hold.** The index stays one step. Point 3 needed a wider guard and a wider promise: both spoke of gitregister's refs only.
- **Way 1 for `transcript --fetch` holds, and it is the model's text.** The refused tree was cheap to have, so it has worlds and a promise of its own (`WhatIsRefusedIsGone`). The words of D94 point 6 lack two clauses: step 5 has to ask the store whether there is anything that no ref reaches, and every `.keep` file has to go first.
- **`gc.pid`: the claim is about an older file.** Nobody but Git removes it in the model on `dev`. No promise would have noticed the step either, so there is one now: `GcPidIsLeftToGit`.
- **Of your sentences two contradict D94** (both say that a removal announces itself), and eleven more are not exact. All with words, below.
- Not asked for: `Announce.tla` still had a removal that announces itself in most of its worlds. I changed that too. It can be left out; the note is on top of `MODEL-announce.md`.
- The Mac's disk was full from 16:25 to 16:40. Every run of mine that ended in that window is thrown away and was made again after 16:41.

## In the place of D96 point 5

### The sentences, ready to paste

**DECISIONS D96, "point 7":**

> **Point 7, in the place of point 5** (round 7b of the model `store`, which has it as its text; trials with both Gits in temporary stores, `.work/_scratch/model-store/round7b/real/`). A `git gc` that packs everything puts a damaged copy right by itself: it reads the copy of an object that is whole, loose or packed, writes it into its pack, and deletes the others. (What it leaves out by name is point 9.) Two things kept it from that. Beside a loose file that is no object Git 2.56 ends a `git gc` that drops what is old with 128, whatever object that file has the name of, and a `git gc --prune=now` when no ref reaches that object. And `repair` left its `gc` out when it could not read an object. So:
> 1. *A loose file is no object* when it is there, the program can read it, and Git, shown the loose files alone, calls its object `missing`. Git is asked with `git cat-file --batch-check` and the names of all loose files, in an object directory that has a link to each `objects/xx` and no `pack`, without the code repository as alternate. Neither the first bytes of the file nor a phrase of Git about its own failure decides it.
> 2. *Who asks, and when.* `repair`, when the leftovers are gone and the packs have got their indexes, and before it reads the store for its plan or writes into it. A removal that takes objects away (§5.6, and `transcript --fetch` for what it brought and does not keep), right before its `git gc --prune=now`. A drain leaves such a file; `doctor` names it.
> 3. *What goes:* an empty file; one whose object the store has whole in a pack (read to its end, without the alternate); one whose object no ref of the store and not its `HEAD` needs (`git rev-list --objects --all`; when that ends with an error, only the first two go). *Any other stays and is named:* it is all that is left of an object that a ref needs, and to take it away is a person's decision, as with a pack (D90). A file at which Git stops with 128 instead of saying `missing` (its first bytes name no kind of object) stays and is named too: a stop is no proof, as in point 4. When Git cannot be asked at all, the command ends there with status 2: nothing goes, and nothing is written over such a file.
> 4. *An object that cannot be read does not keep `repair` from its `gc`.* It leaves the `gc` out only where that cannot help: a ref is damaged, or the object has no loose file that Git takes for it. When it had met such an object, it takes the step for captures and sessions once more after the `gc`, and only then says what is lost.
> 5. *When its `gc` ends with an error, `repair` removes what that left under a temporary name* before it answers, where it has the lock: where the object that has no whole copy is a blob, that is an unfinished pack, nearly as large as the store, one for each try.
> 6. *The `gc` has one form.* One with `--prune=never` gets through beside such a file and takes nothing away. A removal that waits for its `gc` would wait for ever, and if that one counted, the purge would say "finished" with the whole session in the store.
> 7. *Without locks* only `repair --nothing-running` removes such files, under its own lock file, because they have fixed names. The `gc` of a plain `repair` prunes nothing there and gets through beside them, so what the refs need is put right there as well.
> 8. *What `repair` advises.* While an object that it cannot read has a loose file, it names that file, to be moved out of the store before the next `repair`. It names the ref to delete and the import only when there is no such file and no pack that Git refused (point 8): with the damaged file in place an import writes nothing (the program on `dev`, 42 cases: after today's advice none can be read, and all can when the file was moved away first).
>
> *Costs.* One question to Git in each `repair` and each removal: 34 ms with 100 loose files, 115 ms with 1,000, 318 ms with 6,700, the number at which a drain packs. One walk by name when there is such a file and no pack has its object.
>
> *Not closed.* Two damages at once: a pack has an object whole, its loose file was cut, and the `gc` stops at another object that has no whole copy. Git 2.56 goes on stopping at the cut file, so that capture stays half done; nothing is lost, and point 8 is the way out. An object that nothing reaches, younger than two weeks, with a damaged file that Git still takes for it: `repair` ends with status 2 until it is old; a removal takes it away. A writer that writes an object again whose name a damaged file has (M7-5, item 124).
>
> *Alternatives.* `git prune-packed` (point 5): deletes the whole copy where the packed one is damaged. The `gc` once more with `--prune=never`: above. To remove every file that is no object: no walk, but the last that is left of a needed object goes. Never to remove one that no pack has: no walk either, but a purge then waits for a person beside a file that nothing needs. To ask only after a `gc` that failed: `repair` has written by then, and Git does not write a blob or a tree again whose name such a file has. To move such files aside: a purge would have to clean that place too. `git fsck`: it speaks in phrases, and reads the code repository. To ask the packs without the loose files, and read every object of them: closes the two damages at once as well, and reads every transcript at each `repair`.

**ARCHITECTURE §5.1, "Leftovers"**. The sentence that begins "With Git 2.56 a damaged loose copy beside a whole packed one still fails" goes. This comes a little later, after "Otherwise it stays and is named, with what Git said." and before what is said of `gc.pid` (so "either way" stays beside the two tries that it speaks of):

> *A loose file that is no object* is one that Git, shown the loose files alone, calls `missing` although it is there and can be read: an empty one, one with other bytes, one that is damaged in its first bytes. Beside one Git 2.56 ends a `git gc` with an error: one that drops what is two weeks old always, and one with `--prune=now` when no ref reaches the object whose name the file has. And no Git writes a blob or a tree again whose name it has. So `repair`, when the leftovers are gone and the packs have got their indexes and before it reads or writes anything, and each removal that takes objects away, right before its `git gc`, remove such a file when it is empty, when the store has its object whole in a pack, or when no ref of the store and not its `HEAD` needs that object. Any other stays and is named: it is all that is left of an object that a ref needs, and to take it away is a person's decision. So does a file at which Git stops with an error instead of saying `missing`. When Git cannot be asked at all, the command ends there with status 2. Without locks only `repair --nothing-running` does this, under its own lock file, because such a file has a fixed name; the `gc` of a plain `repair` prunes nothing there and gets through beside it. Every other damaged copy of what a ref needs Git puts right itself: a `git gc` that packs everything ("Packing") reads the copy that is whole, loose or packed, and deletes the others. So `repair` runs its `gc` also when it could not read an object, unless that cannot help (a ref is damaged, or the object has no loose file that Git takes for it: Git stops there and drops nothing). When it had met one, it takes the step for captures and sessions once more after the `gc`, before it says that something is lost, and when the `gc` failed, it removes with the lock what that left under a temporary name, which can be nearly as large as the store. While an object that it cannot read has a loose file, `repair` names that file, to be moved out of the store before the next `repair`, and not the ref. `git prune-packed` is no way to do this: it goes by names and can delete the one whole copy (DECISIONS D96, points 5 and 7; model `store`).

**The same, "The order of `repair`"**: "it removes leftovers, completes what a killed writer left" becomes "it removes leftovers and the loose files that are no object, completes what a killed writer left". In step 5 a clause more, below.

### The promises, and what breaks without each part

The rule stands under these promises. Three of them are new:

- `OneRepairIsEnough` (new): where every object that a ref needs has a whole copy somewhere, one undisturbed `repair` ends with "in order", whatever damaged copies lie beside them.
- `TheLastTraceStays` (new): a damaged file with something in it stays as long as a ref needs its object and no copy is whole.
- `RepairLeavesNothingUnfinished` (new): nothing with a temporary name is there when an undisturbed `repair` has answered, also after a `gc` that failed.
- `WhatIsNeededIsNeverDeleted`, `RefsNameWhatIsThere`: of two copies the whole one is never the one that goes (as long as the `gc` packs everything: the section on packing).
- `RepairSaysInOrderOnlyWhenItIs`, `NoLeftoverStays`: "in order" now says also that every needed object can be read and that no file is left that is no object.
- `FinishedHereIsGone`, `WhatIsRefusedIsGone`, `APurgeIsFinished`: a removal beside damage ends, and only when nothing is left.

Each part taken back alone, with every promise that fails and after how many states:

| Taken back, or put in its place | What fails |
|---|---|
| Such files stay | `EmptyCopy`: `OneRepairIsEnough` 9, `NoLeftoverStays` 37; `RefusedDamaged`: `WhatIsRefusedIsGone` 17 |
| Only `repair` removes them, no removal does | `RefusedDamaged`: `WhatIsRefusedIsGone` 17; `WordDamaged`: `APurgeIsFinished` 42 |
| All of them go, also one that is all that is left of what a ref needs | `LostBytes`: `TheLastTraceStays` 6 |
| `repair` asks before the packs have their indexes | `DamagedBytes`: `OneRepairIsEnough` 9 |
| `repair` asks right before its `gc`, so when it has written | `EmptyHalf`: `RefsNameWhatIsThere` 8, `OneRepairIsEnough` 10 |
| `repair` leaves its `gc` out when it could not read an object (the program on `dev`) | `CutCopy`: `OneRepairIsEnough` 8, `NoLeftoverStays` 19 |
| `repair` answers from its look before the `gc` | `CutCopy`: `OneRepairIsEnough` 15 |
| `repair` looks again after the `gc` and completes nothing | `CutCopy`: `RepairSaysInOrderOnlyWhenItIs` 15 |
| What its failed `gc` left stays | `LostCopy`: `RepairLeavesNothingUnfinished` 9 |
| **`git prune-packed`** in the place of the rule | `RottenPack`: `RefsNameWhatIsThere` 4, `OneRepairIsEnough` 8; `OlderGit`: `RefsNameWhatIsThere` 20; without locks, `RottenPack`: `RefsNameWhatIsThere` 4, `OneRepairIsEnough` 8 |
| **`git prune-packed`**, only when no `gc` can be at work | `RottenPack`: `RefsNameWhatIsThere` 4, `OneRepairIsEnough` 8 |
| **A second `gc` with `--prune=never`** in the place of the rule | `RefusedDamaged`: `WhatIsRefusedIsGone` 17; `PurgeDamaged`: `APurgeIsFinished` 65 |
| **The same, and it counts as the removal's `gc`** | `PurgeDamaged`: `FinishedHereIsGone` 22 |

### Your questions

**`--prune=never` and a removal that waits.** With the rule there is no such `gc`. In the place of the rule it fails twice: a refused tree stays and a purge never ends, and when it counts as the removal's `gc`, `here` goes with the whole session still in the store. What ends a removal is the question to the store, as D94 has it.

**A `gc` although an object is missing.** It drops nothing. (What a `gc` can lose while nothing is missing yet is in the section "New".) I ran each form of `git gc` (usual, `--prune=now`, `--prune=never`) with both Gits in seven kinds of damaged store: a ref that is empty or names nothing, also one of somebody else and `HEAD`, and a needed blob that is gone, empty or cut. All 42 runs ended with 128, no pack got its name, and every whole object was still there, also what only the damaged ref had reached. The harm is an unfinished pack in the 18 runs with the blob: three failed ones left three, 12 MB beside a store of 4 to 6 MB. The model has that file, and `RepairLeavesNothingUnfinished` is about it. A drain's `gc --auto` leaves one too then; the next writer removes it.

**Without locks.** What the refs need is put right by a plain `repair`: its `gc` prunes nothing and gets through (`NoLocksDamage`; with real Git 18 of 18 cases). The file itself stays until `repair --nothing-running`, and nobody else may remove it. A plain `repair` there does not ask, so it can write over such a file like any other writer (8 states, under "What no rule closes"). `git prune-packed` is wrong there too, also after a look for a `gc`.

**What no rule closes** is in the header, with its numbers: two damages at once (9 states), an unneeded young object with a damaged file (9), a file at which Git stops, and a writer that writes over a damaged file (8; decision 4).

### The property tests, by name

All with both Gits, and none of these names is taken. In `crates/cli/tests/cli/repair.rs` where nothing else is said.

| Test | What it does | Promise |
|---|---|---|
| `what_has_one_whole_copy_is_whole_after_one_repair` | Generated: which object, which copy (loose, in a pack, in a pack without its index), what damage. One damaged copy: status 0 and `verify` passes. Up to five at once: nothing that a ref needs loses its last whole copy | `OneRepairIsEnough`, `WhatIsNeededIsNeverDeleted` |
| `what_is_left_of_a_needed_object_stays` | Generated in the same way, with no whole copy: the file is there afterwards, byte for byte, and `repair` names it. An empty one goes | `TheLastTraceStays` |
| `an_empty_file_is_gone_before_repair_writes` | A capture without its entry, and an empty file with the name of the entry's blob or tree: one `repair` completes it, and it reads | `RefsNameWhatIsThere` |
| `a_file_that_is_no_object_goes_before_the_gc` | Empty, other bytes, cut after 8 bytes, zeros from the 12th on; for an object that a pack has, and one that nothing needs | `OneRepairIsEnough` |
| `a_file_at_which_git_stops_stays_and_is_named` | A flipped bit in the kind of the object: status 2, the file is named and untouched | the third part of the rule |
| `a_cut_copy_is_put_right_by_one_repair` | A capture whose manifest was cut and which a pack has: completed, status 0, no ref is named to be deleted | `RepairSaysInOrderOnlyWhenItIs` |
| `a_damaged_pack_beside_whole_copies_loses_nothing` | The mirror of the audit's case, against `git prune-packed` | `WhatIsNeededIsNeverDeleted` |
| `a_ref_that_leads_nowhere_costs_nothing` | Every other object is still there after `repair` | the same |
| `a_gc_that_failed_leaves_no_unfinished_pack` | A needed blob without a whole copy: no `tmp_*` or `.tmp-*` is left, however often `repair` runs | `RepairLeavesNothingUnfinished` |
| `repair_names_the_damaged_file_and_not_the_ref` | The advice, followed word by word, ends with status 0 | point 8 |
| `a_gc_that_drops_nothing_ends_no_removal`, `a_purge_beside_a_file_that_is_no_object_is_finished` (`purge/left.rs`) | A purge beside such a file: finished, and nothing of the session is in the store | `FinishedHereIsGone`, `APurgeIsFinished` |
| `what_is_refused_goes_beside_a_file_that_is_no_object` (`transcript/refused.rs`) | The same for a tree that `transcript --fetch` refuses | `WhatIsRefusedIsGone` |
| `a_file_that_is_no_object_waits_for_the_word` (`purge/unlocked.rs`, with M4-8) | Without locks a plain `repair` heals what the refs need and leaves the file; `--nothing-running` removes it | `NoLeftoverStays` |

### For the packet, as point 10

- One step in the host, beside `store_io/leftovers.rs`. `repair` calls it between its steps for leftovers and for captures; `remove_unreferenced` (`store_io/unreferenced.rs`) after `unkeep` and before its `gc`. The walk by name and the reader that reads to the end are there since round 6.
- *How the question is put to Git.* No variable is needed, so the environment that the host gives Git can stay as it is: a directory with a `HEAD`, an empty `refs`, a copy of the store's `config`, and an `objects` that has a link to each `objects/xx` answers the same as `GIT_OBJECT_DIRECTORY` (84 of 84 cases, both Gits, both hash functions; `pp23.py`). Git stops at the first file whose first bytes name no kind of object. It has answered for all names before it, so the count of its answers says which file that is, and the names after it have to be asked again (`pp24.py`). Whether a pack has an object whole is asked in the same way with one link, to `pack`, and the object read to its end: 72 of 72 answers were right, with a whole single file and a whole copy in the code repository beside a damaged one (`pp25.py`).
- *When the question cannot be put* (the links cannot be made, Git does not start), the command ends there with status 2, and a removal stays open. It must not go on: over a file that stays `repair` can write a commit of which a part cannot be read, as it can today (`RefsNameWhatIsThere`, 8 states). That it ends there costs no promise about the store (tried in every world with such a file, with one kill and with two; `prose104.py`).
- `doctor` gets a line for such a file, as it has one for a pack without its index, with `repair` as its fix (REQ-INST-003), and a test beside `a_pack_without_its_index_is_named`.
- Two tests of round 6 say in a comment that status 0 waits for this point: `repair::a_damaged_single_copy_costs_no_pack` and `purge::left::a_purge_beside_a_damaged_single_copy_is_finished_after_a_repair`. With it both expect 0 with both Gits.
- `pack()` in `crates/cli/src/repair.rs` leaves the `gc` out for every object that could not be read (`!seen.is_whole`). That becomes the condition of point 7.4. The test `a_store_with_lost_objects_loses_nothing_more` stays as it is: in each of its cases the object has no loose file, or a ref is damaged.
- `whole()` in `crates/cli/src/repair/captures.rs` looks only at the size of a transcript. So a transcript that was cut is not noticed before the `gc`; the `gc` puts it right all the same. When the `gc` fails, `repair` has to read what the refs need to its end (the walk of point 2) to name the files.
- The program must have read each file that it wants to remove: Git says `missing` also of a whole file that it may not open, and with few file numbers left (both tried; with 4 to 8 left the answers were right).

## New: gitregister's own `git gc` can delete the last whole copy

**What happens.** A `git gc` reads the whole copy of all that it packs. But some things it leaves out by name: what a pack with a `.keep` has, and in the `git gc --auto` of a drain, when too many loose objects made it run, what any pack has. At the end it deletes each loose file whose object some pack has, by name again. So where the copy in the pack is the damaged one and the loose file is whole, the last whole copy goes. D96 says "a gc reads what it keeps, and `git prune-packed` does not". In these two cases a gc does not either.

| What packs | The pack with the damaged copy | The last whole copy is gone | What is said then |
|---|---|---|---|
| A drain of the program on `dev`, begun by a hook (`pp31.py`) | an ordinary one | in 14 of 14 cases with each Git | nothing; `verify` fails in 8, and before the drain in none |
| `repair` of round 6 of M4-4a, and of `dev` (`pp34.py`, `pp29.py`) | one with a `.keep` | in 14 of 14 with each Git | "in order" in 12; `verify` fails in 14 |
| Git alone, in each form of the `gc` that we use (`pp26.py`, `pp27.py`) | one with a `.keep` | in 18 of 18 | |

An object that is both loose and in a pack is nothing unusual: a fetch brings again what the store has as loose files (`pp35.py`), and a `git gc` that was killed leaves both. Then one bad place in the pack is enough. The `.keep` of a killed `git fetch` stays until a removal, which takes it away before its `gc`; so a removal is not concerned.

**The model hid it.** Its `gc` has one form for everybody, the full one. With Git's packing as it is, `RefsNameWhatIsThere` fails after 24 states for a drain, after 11 for `repair` beside a `.keep`, and after 7 for a `git gc` that a person types beside one (`prose106.py`). The header says so, under "Not exact here". No rule and no number of its tables rests on it: of the 156 worlds of the six configurations 6 have a damaged copy in a pack, and in none of these is a drain or a fetch at work (asked of TLC, `prose110.py`).

**The cure has two parts**, and one alone is not enough: without the first `repair` still fails (11 states), without the second a drain does (24). A third part goes well with them.

1. Each `git gc` of gitregister gets `-c repack.packKeptObjects=true`. Git still deletes no pack that has a `.keep`, so a `git fetch` at work beside it is safe (its documentation says so, and 6 of 6 trials, `pp37.py`).
2. A drain packs everything, as `repair` does, and never with `--auto`. It sees for itself whether that is due, by the two measures that Git has for it. Its look for leftovers reads these directories already, and `doctor` has the first measure (`crates/cli/src/doctor/checks.rs`, near line 326).
3. Right before that `gc` the drain removes files that are no object, as a removal does (point 7). Git 2.56 stops beside such a file when it packs everything, while `--auto` gets through beside one whose object a pack has (`pp36.py`). Without this part nothing is lost, but each drain that finds the store due tries again, fails and logs it, until somebody runs `repair`. It costs one question to Git for each packing, about 0.3 s.

With the first two, every promise holds beside such packs: 37,671 states, with two kills 193,827, without locks 187,995 (there without `RepairOfAnOrderedStoreWritesNothing`, which that world breaks by itself: a store in order with a `.keep`, which `--nothing-running` removes by design), and over time. The three small sets of the gate have the same number of states as before. With the third part as well, also beside files that are no object: 17,618 states, with two kills 257,079, and over time (`prose111.py`). With real Git nothing was lost any more: 18 of 18 beside a `.keep`, and 14 of 14 objects of the program's store.

*What it costs.* The full pack under the lock, where a drain packs only the loose objects today, each time that about 6,700 of them have come together: up to 1.9 s more in stores of 16 to 435 MB, and 0.2 to 0.4 s more beside 60,000 small objects (the fastest of three runs each; `pp30.py`). A drain that has nothing to pack starts no Git for it any more. Beside a pack with a `.keep` that has the only copy of an object, damaged, the `gc` stops and drops nothing, where it goes through today; `repair` then names what is lost, which is right.

*If that is too dear*, a drain can go on with `--auto` as long as `git count-objects -v` says `prune-packable: 0`, and pack everything otherwise. That number is the loose files whose object some pack has, a kept one too (`pp33.py`), and only those are in danger. With part 1 every promise holds with it as well (15,063 states, with two kills 79,984, and over time; `prose107.py`). I would take the full pack: then there is one form of the `gc`, and it is the one that the model has.

*A `git gc` that a person types* in the store is not covered: beside a `.keep`, and where the person's own configuration has a `gc.bigPackThreshold` that the pack is over, because Git leaves out such a pack by name too. gitregister's own `gc` never sees that setting (the host drops the user's configuration for the store, `for_store` in `crates/host/src/environment.rs`). Two more keys in the store's own `config`, beside those of D72, cover both cases: `repack.packKeptObjects=true` (`pp32.py`, 6 of 6) and `gc.bigPackThreshold=0` (`pp39.py`, 12 of 12 with both keys, none of 12 with only the first).

**The sentences.** D96, "point 9", or a decision of its own, since it refines D30:

> **Point 9** (round 7b of the model `store`; trials `pp26.py` to `pp39.py` in the same directory). What point 5 says of a `git gc`, that it "reads what it keeps", is not so in two cases. It leaves out by name what a pack with a `.keep` has. And `git gc --auto`, when too many loose objects make it run, leaves out what any pack has. At its end it deletes each loose file whose object some pack has. Where the copy in the pack is the damaged one, that was the last whole copy: a drain of the program deleted it in 14 of 14 cases with each Git, and `repair` beside a `.keep` in 14 of 14. So (a) every `git gc` that gitregister starts has `repack.packKeptObjects=true` on its command line, (b) a drain packs everything, as `repair` does, and sees for itself whether that is due, by Git's own measures (D30), and (c) right before that it removes the files that are no object, as a removal does (point 7), or Git 2.56 would stop at them each time. *Cost:* up to about two seconds more under the lock, in the background, each time that about 6,700 loose objects have come together (stores of up to 435 MB, on a Mac). *Alternative:* `git gc --auto` as long as `git count-objects -v` says `prune-packable: 0`. It is cheaper in a large store, and a second form of the `gc` to keep right.

With (c), the sentence on a drain in point 7.2 becomes: "So does a drain, right before it packs (point 9). `doctor` names such a file." And in the text for "Leftovers" above, "and each removal that takes objects away, right before its `git gc`," becomes "and each removal that takes objects away and each drain that packs, right before its `git gc`,".

ARCHITECTURE §5.1, "Packing", in place of "after it has written, and while it holds `lock`, it runs `git gc --auto` in the store, in its own foreground, with Git's own thresholds given on the command line (about 6,700 loose objects, 50 packs) and unreachable objects kept for two weeks. `repair` does the same without the thresholds.":

> after it has written, and while it holds `lock`, it looks whether that is due, by Git's own measures (about 6,700 loose objects, which Git takes for 256 times the files in `objects/17`, or more than 50 packs that have no `.keep` file), and then removes the loose files that are no object ("Leftovers") and runs `git gc` in the store, in its own foreground, with unreachable objects kept for two weeks. `repair` does the same without that look. Neither uses `--auto`, which leaves out by name what a pack has, and each `git gc` of gitregister has `repack.packKeptObjects=true` on its command line, or it would leave out what a pack with a `.keep` file has. At its end Git deletes the loose copies of both, and where the copy in the pack is a damaged one, that was the last whole one (DECISIONS D96, point 9).

**The property tests**, for `RefsNameWhatIsThere` and `WhatIsNeededIsNeverDeleted`; the names are free:

| Test | What it does |
|---|---|
| `a_drain_that_packs_keeps_the_last_whole_copy` (`crates/cli/tests/cli/drain/leftovers.rs`) | Generated: an object of the store, damaged in a pack and whole as a loose file, and enough files in `objects/17`. One more prompt and a drain. All that a ref needs can be read |
| `a_kept_pack_costs_no_whole_copy` (`crates/cli/tests/cli/repair.rs`) | The same beside a `.keep`, for `repair` and for a drain with more than 50 packs |
| `a_drain_with_nothing_to_pack_starts_no_git_for_it` (`drain/leftovers.rs`) | Few loose objects, few packs: no `gc` among the commands of the host |
| `a_drain_that_packs_removes_what_is_no_object` (`drain/leftovers.rs`) | An empty file with the name of an object that a pack has, and enough to pack: packed, and the log is empty, with both Gits |

Of the tests of today `a_failure_to_pack_is_logged_and_changes_nothing_else` then needs a store with many loose objects: with few of them a drain starts no `gc` that could fail. The others stay as they are.

## Findings 1 and 4 of the audit of M4-4a, round 6

They are the state that point 7 cures, and it is in the gate (`DamagedCopy`, `DamagedBytes`, `CutCopy`).

*The auditor's sweep, repeated* (`pp34.py`, with the program of round 6 that the auditor used): each of the 14 objects of a store, once loose and once in one pack. That pack has its index, or none, or a `.keep`. Each copy is damaged in turn, the loose one in four ways.

| | Git 2.56.1 | Git 2.34.8 |
|---|---|---|
| The program of round 6 | `repair` does not end with 0 in 110 of 196 cases; in 12 of them it names a ref to delete. In 12 more it says "in order" and `verify` fails (the `.keep`) | 2 of 196 do not end with 0. In 12 more it says "in order" and `verify` fails (the `.keep`) |
| The rule and its `gc` by hand first, with `repack.packKeptObjects=true` | `repair` and `verify` end with 0 in 196 of 196 | the same, 196 of 196 |

*Your answer 1 to that audit asks two things of point 10, and the rule gives both.* Files that are no object go before `repair` reads anything, so the `gc` does not fail beside them, and the first sentence of finding 4 has no case left. A cut file is put right by the `gc`. Only after that, and after the step for captures and sessions was taken once more, does `repair` say what is lost (points 7.4 and 7.8). So it names no `update-ref -d` and calls no session missing for good before the cure has run.

*The ledger.* The program plans nothing while it cannot read the ledger ("captures cannot be compared with the ledger"). The gated text does not have that, so I measured it apart: the commit of the ledger or of a session damaged in each way, with the pack's index and without it (`prose105.py`). With the rule every promise holds: 3,733 states, with two kills 10,099, without locks 4,014, beside a drain, a `sync`, an `import` or a purge 32,212, and over time. Over time the case beside a purge needs somebody who runs `repair` at last while nobody has the lock (`prose109.py`): a purge that cannot read the ledger fails each time, and in the model it can be typed for ever. With the `repair` of today `OneRepairIsEnough` fails after 8 states, and after 15 when it answers from its look before the `gc`.

*One case needs two runs.* An event waits while the ledger cannot be read. `repair` drains first; that drain cannot fold the event and leaves it, as it should. Then `repair` puts the store right and ends with status 2, because one event waits. The next run or the next drain takes it. Nothing is lost, and every other promise holds (1,319 states). For one run to do, `repair` would have to drain again after its `gc`. I would leave it, and say so in the message: the event is taken by the next run.

## D96 points 1 to 3

| Point | What the model had | What I did |
|---|---|---|
| 1. Git is asked once more, beside nothing | To give a pack its index is one step, which comes to its end or not. That Git also refuses a good pack was in no world, and nothing said so | It refines that step and needs none of its own: nothing in the store changes between the two tries. A world has the audit's case (`DamagedCopy`). One condition for the code: the look for a `gc` (D80) comes after the *second* try, just before the index gets its name |
| 2. The walk reads what it walks | The guard has always been "can be read". So the model was stricter than the words of D90, and hid that they allowed less | No new step. A world in which the rule bites (`DamagedCopyFull`) |
| 3. Every ref counts, and `HEAD` | Guard and promise spoke of the refs of gitregister: the ledger, the copy of a remote's ledger, the ref of a session, the temporary ones. The audit's case B was outside of both | `Held` is what any ref of the store reaches, or its `HEAD`. The walk, `WhatIsNeededIsNeverDeleted` and Git's own `gc` go by it. Two worlds: `SomebodysPack`, and `SomebodyKeeps`, where such a ref reaches the session that is purged |

What a killed writer left under `refs/register/tmp/` goes with the pack and does not count in the walk. In my text of round 7 it did, and the pack stayed for one run more. Both hold.

Point 8, which came while I measured, is advice, and changes nothing here. The last part of point 7 is the same rule for a damaged file.

Point 6 costs a purge something. When its `gc` was killed between a pack and its index, and a loose copy is damaged, no later purge can give that pack its index: only a `repair` in between ends it (decision 3).

Each point taken back:

| Taken back | What fails, in states |
|---|---|
| Points 1 and 2: D90 as it was | `DamagedCopy`: `OneRepairIsEnough` 8, `WhatIsNeededIsNeverDeleted` 7 |
| Point 2 alone: the walk asks only whether each object is there | `DamagedCopyFull`: `WhatIsNeededIsNeverDeleted` 7 |
| Point 3: only gitregister's refs are walked | `SomebodysPack`: `WhatIsNeededIsNeverDeleted` 7 |
| What killed writers left under `refs/register/tmp/` goes after the look | `WritersPack`: `WhatIsNeededIsNeverDeleted` 7 |
| Point 6: nobody has the second try | `DamagedCopy`: `OneRepairIsEnough` 8 |

A slip of mine, found on the way: a drain gave a pack its index also where the disk is full. It does not any more. No result changed.

## What changed

- `verification/models/store/Store.tla`. For `transcript --fetch`: a tree that the checks refuse, a pack that Git keeps whole because of a `.keep` file, step 5 asks the store and drops everything at once, six worlds. For D96: damaged copies (single files that are no object, single files that were cut, copies in a pack), what Git does beside them, `Held`, the rule, and 27 worlds. A rule that is not decided is marked in the text as proposed for D96, point 7.
- New promises: `WhatIsRefusedIsGone`, `GcPidIsLeftToGit`, `OneRepairIsEnough`, `RepairLeavesNothingUnfinished`, `TheLastTraceStays`. Wider: `WhatIsNeededIsNeverDeleted`, `NoLeftoverStays`.
- `Store.cfg`, `Store.full.cfg`: `GcPidIsLeftToGit`. `Store.purge.cfg`, `Store.purge.full.cfg`: all five.
- `verification/models/README.md`: five new rows of `store` and more changed ones; two changed ones of `announce`. It is the file of `dev` at `b6bbdba` with these rows.
- `drain/Announce.tla` and its report: see there.

## `gc.pid`

*What the model does.* `Takes(p, x)` says `FALSE` for a `gc.pid` (line 621 of the file on `dev`), and only a `gc.pid.lock` goes by the person's word. `repair --nothing-running` asks Git first, as D94 point 2 has it (`Probes`). The line `[] x.what \in {"gc.pid", "gc.pid.lock"} -> HasWord(p)` was there from the first version on `dev` (`33f08d9`) and went with round 7 (`ac206b3`). These copies have the older file: `accept-m44a`, `accept-m510a`, `accept-m57c`, `accept-stack13`, `m321`, `m45a`, `m58`, and the two models' copies `model-comment2` and `model-drain`. The code of `accept-m44a` does what D89 says; only its copy of the model is old. The program on `dev` still removes the file (`crates/host/src/store_io/leftovers.rs:30`, `crates/cli/src/repair.rs:164`), until M4-4a lands.

*Checked, and not only read.* In all worlds of the two fast configurations a `gc.pid` goes in a step of a `git gc` and in no other.

*Which promises needed the step.* None: all hold without it, in all six configurations.

*What I found beside that.* With the old line put back, all promises about states and steps still held, with locks and without. Without locks that is because step 2 has asked Git before. With locks it is because a `git gc` that outlived its command still has the lock (D94 point 7). So the rule "nobody removes `gc.pid`" was in the text and in the model, and nothing in the gate held it there. `GcPidIsLeftToGit` does: with the old line it fails after 15 states with locks and 7 without. What does cost something is to remove the file *instead of* asking Git; the table of the header has that (`NoTwoGcAtOnce`, 10 to 16 states).

## The sentences for way 1, ready to paste

**§5.1, "The order of `repair`", step 3** (new: "and every `.keep` file"):

> (3) it removes what killed writers left, Git's lock files, the temporary refs and every `.keep` file too, and gives a pack without its index its index;

**The same, step 5:**

> (5) when there was such a file, or there is something to pack, or the store has an object that no ref of gitregister reaches (asked as in §5.6: a tree that `transcript --fetch` brought and refused can lie in a pack that an earlier `git gc` made, and nothing else shows it), it makes `refs/register/ledger.lock`, removes the loose files that are no object, and runs `git gc` with `gc.packRefs=false` and `--prune=now`; when that has ended it asks the store (§5.6), takes `here` out when nothing is left and its own directory is still there, and takes its lock file away, also when that gc failed; when something is left it says what keeps it and ends there, with status 2;

**§5.5, in place of "On a file system without locks the command fetches nothing and says so: … (DECISIONS D93)."**

> On a file system without locks the command looks for a lock file of Git under `refs/register/` before each `git fetch` into the store, and ends with status 2 when there is one. A purge can run whole there between the question and the fetch: its file keeps `here` whatever the store answers (§5.6), Git refuses the transaction that would write the ref, because the ledger has moved, the command says that the session was purged meanwhile, and `repair --nothing-running` removes what was brought. The command itself removes no object there. A tree that it refuses, and whatever else Git brought and no ref names, stays in the store until `repair --nothing-running` (§5.1, "The order of `repair`"). The command says so and names that command, asks the next remote all the same, and ends with status 2 whatever that one has (DECISIONS D93, D94).

**§5.6, a sentence before "When the index cannot be made, the purge stays open and names the pack."**

> A `.keep` file beside a pack goes before that gc, whoever made it: a `git fetch` that was killed leaves one, and every `git gc` leaves such a pack whole, with what nothing refers to.

**The sentence for §5.5 waits for one thing more.** While I measured, D93 point 5 got its form: the fetch names a commit by its ID, and a second look follows in the same hold of the lock. For the store this changes nothing: a try that brings what is not kept is like a tree that is refused. But the model of that sequence, `sharing/OnDemand.tla`, rests on the lock, and M7-5 item 123 asks for a round of it before M4-8 lifts the refusal. So step 5 of §5.1 can go in now, and the sentence of §5.5 with M4-8, after that round.

The clause "removes the loose files that are no object" goes with point 7 of D96. Mine, and not in D94: the third condition of step 5 with its reason, "when something is left …", "when its own directory is still there" at this place, the two clauses about `.keep`, and in §5.5 that the next remote is asked all the same and the status is 2 whatever that one has (as the command does with locks today). The `.keep` files can also go right before the `git gc` of step 5, as `unkeep` does in M4-4a: every promise holds with that too.

**Lines for `verification/models.txt`** (they replace those of the same configurations; the two of `Announce.tla` only with the changed file):

```
fast verification/models/drain/Announce.tla Announce.purge.cfg 281000 TypeOK NoTwoFoldAtOnce WhoWritesHasSeenWhatIsThere NoEventIsLost NoFileWithoutItsDrain FinishedHereIsGoneHere WhoGivesWayTouchesNothing AKilledDrainIsInTheWayForAnHour
full verification/models/drain/Announce.tla Announce.purge.full.cfg 3250000 TypeOK NoTwoFoldAtOnce WhoWritesHasSeenWhatIsThere NoEventIsLost NoFileWithoutItsDrain FinishedHereIsGoneHere WhoGivesWayTouchesNothing AKilledDrainIsInTheWayForAnHour
fast verification/models/store/Store.tla Store.cfg 190000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
fast verification/models/store/Store.tla Store.purge.cfg 244000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted FinishedHereIsGone WhatIsRefusedIsGone TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs OneRepairIsEnough RepairLeavesNothingUnfinished TheLastTraceStays AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
fast verification/models/store/Store.tla Store.ends.cfg 27500 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp APurgeIsFinished AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
full verification/models/store/Store.tla Store.full.cfg 2790000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
full verification/models/store/Store.tla Store.purge.full.cfg 5070000 TypeOK RefsNameWhatIsThere WhatIsNeededIsNeverDeleted FinishedHereIsGone WhatIsRefusedIsGone TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved NoTwoGcAtOnce TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs OneRepairIsEnough RepairLeavesNothingUnfinished TheLastTraceStays AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays GcPidIsLeftToGit RepairOfAnOrderedStoreWritesNothing
full verification/models/store/Store.tla Store.ends.full.cfg 579000 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp APurgeIsFinished AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
```

The line stays as it is for `Announce.cfg`, `Announce.ends.cfg`, `Announce.full.cfg`.

## The sentences of §5.1, §5.5, §5.6 and D94 against the model

The first two contradict D94. The others are true of a part, or lack a word.

| | Where, and what it says | The model | Words |
|---|---|---|---|
| 1 | §5.1 "Leftovers": "`repair`, before it puts events back, and whichever command does the removal here of §5.6 (…) announce themselves in the same way, because they change what a drain replaces. `purge` begins with a drain, so it makes its own announcement after that drain has ended, or the drain would give way to it." | Only `repair` announces itself (D94 point 1) | "`repair` announces itself in the same way before it puts events back, because it changes what a drain replaces." The sentence on `purge` goes |
| 2 | §5.6 "The commands": "Without locks it announces itself before it deletes anything (§5.1), and it removes no object" | the same | "Without locks it announces nothing (§5.1), and it removes no object" |
| 3 | Yours, §5.1 "A removal (…)": "takes it out, when its own directory is still there at its end" | It looks when everything of the session is removed; the command goes on after that (step 6) | "takes it out, when everything is removed and its own directory is still there then" |
| 4 | Step 2: "ends with status 2 and has removed nothing" | A `gc.pid.lock` and the announcements of step 1 are gone by then | "and has removed nothing else" |
| 5 | Step 5: "or with `--prune=2.weeks.ago` when no file has `here`"; "takes `here` out" | Way 1; and `here` goes only when nothing is left | above |
| 6 | §5.1 "Packing": "with locks `purge` and `scrub` prune on their own (§5.6)" | So do `sync` and `fetch` when they do a removal here, and `transcript --fetch` for what it refuses | "with locks every removal here prunes on its own (§5.6), and so does `transcript --fetch` for what it brought and does not keep (§5.5)" |
| 7 | The same: gitregister's gc "gives its values on the command line: the two weeks …; on a file system without locks it prunes nothing, but for the one that `repair --nothing-running` runs under `refs/register/ledger.lock`" | That one drops at once, not after two weeks | "…, which prunes at once" |
| 8 | §5.1 "Leftovers": "a `.keep` file of anybody else stays"; "`repair`, `purge` and `scrub` give such a pack its index" | The first is true of a writer; a removal takes all of them. The second lacks `transcript --fetch`, and `sync` and `fetch` when they do a removal | "stays until a removal (§5.6)"; "`repair` and every command that removes objects (§5.6) give such a pack its index" |
| 9 | §5.6 "Purge": "delete the local session ref and its state, and prune the store" | Without locks nothing is pruned | "and, with locks, prune the store" |
| 10 | §5.6: "The next `purge` of the session, every `sync` and every `fetch` do the removal here again before anything else, with the same check and the same status" | Without locks there is no check | add "(without locks there is no check, and the status is 2 until `repair --nothing-running` has ended it)" |
| 11 | §5.6 "What the store is asked": "The command then names `repair --nothing-running` and no cause" | True of a removal. `repair --nothing-running` itself asks as with locks and names what keeps the object. It also asks before its gc, when there was no removal | add "`repair --nothing-running` asks as a removal with locks does, before its `git gc` and after it, and names the cause" |
| 12 | §5.6 "A purge that was cut short": "every later command goes on from: `purge` of the session, every `sync` and every `fetch`, and without locks `repair --nothing-running`, before anything else" | In that command the removal is step 4 | "every `sync` and every `fetch` before anything else, and without locks `repair --nothing-running` as its fourth step" |
| 13 | D94 point 6: "drops what no ref reaches at once also when no file has `here`"; "a trial that is not in the gate, 587,582 states" | It has to look first whether there is something; and it is in the gate now | "asks whether the store has something that no ref reaches, also when no file has `here`, and drops it at once"; the number goes |

No contradiction, but a reason that has changed: `import` writes no `state/captured/` without locks because of a file written "after a purge said 'finished'". With D94 only the person's word says that, so the rule is now for a wrong word. It costs little and can stay. And two sentences outside of what you named: FORMATS §6 `purging` gives one condition for dropping `here` and lacks the second of D94 point 5 (nothing that a killed Git left under a temporary name); D93, "Not closed", says that Git's own pruning takes what a killed run brought, which is not so when the `git fetch` itself was killed (its `.keep` stays; M7-5, item 5).

These agree with the model as they are: your sentence in "Drain", step 2, after "DECISIONS D89:"; "A removal (…) announces nothing and waits for nobody …" but for row 3; §5.5 for `sync` and `fetch`; the points 1 to 5 and 7 of D94, what it costs, and what it says is not closed. Point 7 is the promise `GcPidIsLeftToGit` now.

## For M4-8

Before the packet the model `OnDemand` gets its round without locks (M7-5 item 123). The section "From the audit of M4-5a" can say: *the round is applied; step 5, §5.5 and §5.6 have the text.* Design 2a gets `transcript --fetch` beside `sync` and `fetch`, and Design 2 the two clauses of steps 3 and 5. In the Model section the worlds of `transcript --fetch` are `NoLocksFetch`, `NoLocksRefused`, `NoLocksBoth` and `WordFetch`, and the question before step 5 is `HasUnreached` in `Forgets`. In its table the row "the same, if `transcript --fetch` fetches there" loses the "if". Four rows more:

| Promise | The case that needs it | The test |
|---|---|---|
| `Store.WhatIsRefusedIsGone` | `transcript --fetch` brings a tree and refuses it | `what_a_fetch_refused_goes_when_nothing_is_running`: status 2, the message names `repair --nothing-running`, the tree is still there. Then, in any order, a plain `repair` (which packs it) and a second `--fetch`, also one that is killed inside `git fetch` and leaves its `.keep`. One `repair --nothing-running` ends with 0, and no file of the store has the word |
| `Store.RepairOfAnOrderedStoreWritesNothing` | the question to the store | a second `repair --nothing-running` after it starts no Git that writes |
| `Store.GcPidIsLeftToGit` | the person's word | acceptance 3 has it: a test that fails when `gc.pid` is removed |
| `Store.FinishedHereIsGone` | the question at the end of step 5 | `a_ref_of_somebody_else_keeps_a_removal_open`: `refs/heads/mine` on a commit of the purged session. `repair --nothing-running` ends with 2 and names the ref, and `here` stays. When the ref is gone, the next one ends with 0 |

Two tests of M4-5a expect today's refusal and change: `without_locks_nothing_is_fetched` and `at_each_request_the_lock_has_to_be_held` (`crates/cli/tests/cli/transcript/said.rs`). The command already ends with status 2 when something that it brought may still be in the store, also when the next remote had the transcript, so §5.5 asks for no new way to end. And one name: the README gives `purge/unlocked.rs` as the file of M4-8's tests, and M4-4a has a `purge/lockless.rs` for the same subject now. The tests can go there; then the README's rows change with them.

## Evidence

On the final bytes, no error in any (two workers, beside the work of other agents):

| Configuration | Gate | Distinct states | Depth | Time |
|---|---|---|---|---|
| `Store.cfg` | fast | 190,139 | 83 | 14 s |
| `Store.purge.cfg` | fast | 244,347 | 101 | 17 s |
| `Store.ends.cfg` | fast | 27,583 | 77 | 39 s |
| `Store.full.cfg` | full | 2,794,335 | 101 | 178 s |
| `Store.purge.full.cfg` | full | 5,073,542 | 151 | 314 s |
| `Store.ends.full.cfg` | full | 579,174 | 112 | 1156 s |

**The first final run failed, and it was my set of worlds.** `Store.ends.full.cfg` ended with a violated `APurgeIsFinished` (24 states, back to state 16). I had added that world late and had not run it over time: a purge alone, beside a damaged file that is all that is left of the purged session, with one kill. The kill hits the `git gc` in the instant in which it has `gc.pid.lock`. Only `repair --nothing-running` removes that file (D76, rule 1), and nobody was there to run it. So I took the kill out of this one world, and measured the harder case apart: with a `repair` beside it the purge ends, with one kill (8,150 states) and with two (46,803), but only when somebody runs it at last while nobody has the lock. Where nothing whole is left, `repair` never says "in order", and a model runs it for ever; it can then have the lock each time that the purge asks. The header says that now. The rules have not changed, and no row of its tables uses that set.

**The refused tree, taken apart.** Each clause taken back alone, with all promises that fail:

| Taken back | What fails, in states |
|---|---|
| Step 5 does not ask the store: it goes by `here` and by what there is to pack | `NoLocksRefused`: `RepairSaysInOrderOnlyWhenItIs` 36, `WhatIsRefusedIsGone` 36, `NoLeftoverStays` 50; `WordFetch`: `RepairSaysInOrderOnlyWhenItIs` 15 |
| Step 5 as D94 has it on `dev`: `--prune=2.weeks.ago` when no file has `here`, and no question | `NoLocksRefused`: `RepairSaysInOrderOnlyWhenItIs` 36, `WhatIsRefusedIsGone` 36; `WordFetch`: `RepairSaysInOrderOnlyWhenItIs` 15 |
| It asks, and drops only what is two weeks old | `NoLocksRefused`: no promise about states, `NoLeftoverStays` 44 |
| It always runs its `git gc` | `NoLocksRefused`: `RepairOfAnOrderedStoreWritesNothing` 23; `WordFetch`: `RepairOfAnOrderedStoreWritesNothing` 27 |
| It goes by the pack of what nothing reaches, and does not ask | `WordFetch`: `RepairOfAnOrderedStoreWritesNothing` 33 |
| The `.keep` files stay | `NoLocksRefused`: `NoLeftoverStays` 37; `WordFetch`: `NoLeftoverStays` 58; with locks, `PurgeFetch`: `APurgeIsFinished` 58 |
| `transcript --fetch` does not look for a lock file of Git | `WordFetch`: `RefsNameWhatIsThere` 28 |
| With locks: the refused tree goes only when it is two weeks old | `PurgeRefused`: `WhatIsRefusedIsGone` 18 |
| With locks: "refused" is said without a question to the store | `PersonRefused`: `WhatIsRefusedIsGone` 15 |
| With locks: an unfinished file does not count | `PersonRefused`: `WhatIsRefusedIsGone` 24 |
| The person's word takes `gc.pid` like any other leftover | `APersonsGc`: `GcPidIsLeftToGit` 15; `UnseenFull`: `GcPidIsLeftToGit` 7 |

*It does happen in these worlds:* the command says "refused" and the store is clean (20 states); it says that something remains, with locks, after a kill (15); the tree is in the pack of what nothing reaches when step 5 begins, and nothing else is there (27); the next `--fetch` brings the same tree and keeps it (37); a purge overtakes a `--fetch` (18).

Every number in both tables of the header is measured on this text, none is taken over, and so is each number in its prose and each "tried" that is about the model (22 runs, `prose100.py` and `prose101.py`). In the prose one had moved: rule 5 of D72 taken back leaves half a capture after 35 states, not 41. In the tables one row of round 7 was at fault: for "in step 6 the word still holds" nothing failed any more. A late edit of round 7 ends the word also when another program begins, so the change for that row took nothing back, and its number was from the text before the edit. With a change that does take the rule back the numbers are the same: `OnlyLeftoversAreRemoved` 39 (`WordImport`), 41 (`WordHook`) and 38 (`WordSync`). The rule stands.

**With real Git** (2.56.1 and 2.34.8, temporary stores, the same answers from both): a `git fetch` with `fetch.unpackLimit=1` has a `.keep` file beside its pack until it ends; after SIGKILL the pack, its index and that file stay; `git gc --prune=now` then ends with 0 and the transcript is still there; without the file the same gc takes it away. The script is `.work/_scratch/model-store/round7b/real/keep.sh`. For D96, in the same directory:

| Trial | What it showed |
|---|---|
| `pp19.py`: the whole rule by hand, 300 random cases with up to five damaged copies, each with both Gits, with the `gc` of `repair` and with that of a removal | No object that a ref needs lost its last whole copy. Every damaged file that was all that was left of one was still there, byte for byte (68 in each of the four runs). 2.56.1 could not read 3 such objects afterwards, the two damages at once of the header |
| `pp18.py`: one flipped bit, 2,160 of 2,736 cases | Git stops at 136 files with 128 instead of saying `missing` |
| `pp15.py`: which files Git calls `missing`, 1,476 cases | The first two bytes alone say something else in 559 |
| `pp10`: a `git gc` in a store that is not whole, 42 runs | above |
| `pp1.sh`, `pp3.sh`, `pp4.sh`: `git prune-packed` | It deletes the one whole copy |
| `pp13.py`: today's advice, with the program on `dev`, 42 cases | above |
| `pp21.py`: the same capture written again over a damaged object | A blob or a tree: `fast-import` and the transaction end with 0, and the ref cannot be read. A commit: `fast-import` ends with 128 and no ref moves |
| `pp20.sh`: does Git flush a loose object | 2.56.1 does when it is asked as the host asks it. 2.34.8 does not know `core.fsync` |
| `pp22.py`: the `gc` of a plain `repair` without locks (`--prune=never`) beside a damaged loose copy of a needed blob, tree or commit | 18 of 18: it ends with 0, the damaged file is gone, and all can be read |
| `pp23.py`, `pp24.py`, `pp25.py`: how the two questions are put to Git | above, under "For the packet" |
| `pp17.py`: what the question costs | the numbers of point 7 |
| `pp26.py`, `pp27.py`, `pp28.py`: what a `git gc` leaves out by name, in each form that we use | above, under "New" |
| `pp31.py`: a drain of the program on `dev`, begun by the hook of an agent, where the copy in the pack is damaged | The last whole copy is gone in 14 of 14 cases with each Git; 8 of these objects were still needed |
| `pp29.py`, `pp34.py`: the auditor's sweep, with the program on `dev` and with that of round 6 | above, under "Findings 1 and 4" |
| `pp30.py`, `pp30m.py`: a full pack against one with `--auto`, 6,800 loose objects | 1.4 to 4.2 s against 1.0 to 1.1 s beside 16 MB, 2.9 to 3.3 s against 1.0 to 1.1 s beside 82 MB, 2.1 to 2.3 s against 1.0 to 1.2 s beside 412 MB (2.56.1, three runs each); less of a difference with 2.34.8 |
| `pp32.py`, `pp33.py`, `pp35.py` to `pp39.py`: keys in the store's `config`, a user's `gc.bigPackThreshold`, what `prune-packable` counts, what a fetch brings again, the `gc --auto` of a drain beside a file that is no object, whether a kept pack stays | above, under "New" |

**The full disk.** A measurement of mine was cut off at 16:25, and I freed room by deleting only what my own earlier rounds had generated. All runs that ended between 16:25 and 16:40 are put aside and were made again after 16:41, also those that had looked right: the worlds one by one, the sets, the situations above, every rule taken back, and the trial with real Git. No result changed.

## Needs a decision

1. **How gitregister packs** (new; D96 "point 9", refines D30). (a) `repack.packKeptObjects=true` on every `git gc` of ours. (b) A drain packs everything, as `repair` does, not with `--auto`. (c) Right before that it removes files that are no object. I would take all three. (a) is one argument in `crates/host/src/store_io/pack.rs` and can go with point 10. (b) and (c) change the drain and need a packet. With (a) and (b) the product packs as the gated text has it already; a short round 7c then adds (c), the worlds, and the rows that fail without them. The changes for that are written and measured. Two more keys in the store's `config`, beside the two of D72, would cover a `git gc` that a person types there. They fit M2-9, which writes the first two and is not built yet.
2. **Point 7 of D96**, as above. I would take it whole. Its last part, what `repair` advises, is words only and can wait, but today's advice loses the session where the source is gone.
3. **Whether a removal has the second try too** (D96 point 6). Without it a purge whose `gc` was killed between a pack and its index, beside a damaged copy, needs a `repair` before it can end. With it every promise holds and no `repair` is needed. I would leave point 6 as it is: that state needs a killed `gc` and a damaged copy together, and the message says what to do.
4. **A writer beside an empty file** (new, for M7-5 as item 124, or with point 10). A capture that is written again over a damaged blob or tree is called written, its event goes, and the ref cannot be read. `repair` does it too, for an event that waits, because its drain comes before the question (11 states). It is more than theory with an older Git: the host asks Git to flush loose objects with `core.fsync=loose-object` (`store_io/apply.rs`), and 2.34.8 does not know that key, so a power cut can leave an empty file there while the event still waits. The cheapest cure needs no Git: whoever has the lock removes empty files under `objects/xx/` before it writes. The look for leftovers lists these directories already. Every promise holds with it in all worlds of the two fast configurations (434,486 states). I would take it. To ask Git each time would cover every file that is no object, for 30 ms and more in each write; nothing covers a file that was cut.
5. **The two clauses for way 1 that are mine.** Without the question to the store, the command says that all is in order over a refused tree (36 states). It costs one walk of the store in every `repair --nothing-running` without locks.
6. **The promise `GcPidIsLeftToGit`.** To leave it out, delete its name from the four lines; nothing else rests on it.
7. **`Announce.tla`** with D94 as its text.

What way 1 costs, since it is decided: objects that somebody might want back by hand, as those of a killed `import` whose source is gone, go at once with `repair --nothing-running` without locks, and not after two weeks. No file of gitregister names any of them.

## Not done / known gaps

- *Damage in the model* is there from the beginning; nothing gets damaged later. One object stands for a commit with all that is in it, so the model does not tell a damaged commit, at which Git stops, from a damaged blob, about which it says nothing. It takes the worse of the two.
- The model's `repair` notices every object that a ref needs and that it cannot read. The program notices what it reads, and of a transcript only the size.
- A program that cannot read the ledger plans nothing, and an event whose session cannot be read fails and waits. The text has neither. The first is measured apart (`prose105.py`, `prose107.py`, `prose109.py`; the section on the audit).
- Git's packing by names is not in the text: the header says so under "Not exact here", and the section on packing has what it hides.
- A `--fetch` that is killed before it has judged what it brought: nobody says that the tree is there. Without locks the next `repair --nothing-running` takes it away. With locks it goes after two weeks, or, with a `.keep`, with the next removal. The header has it under "What no rule closes".
- Of what §5.6 names as causes that keep an object, one ref is in the model now (`SomebodyKeeps`), and it stands for `HEAD` too. A reflog and a `.promisor` file are not.
- What follows from way 1 and D96 together: where locks are not supported and somebody's own ref names something of its own, every `repair --nothing-running` finds that object, runs its `git gc`, names the ref and ends with status 2, also with no purge open. It is the rule of §5.6 and does no harm.
- In no model: several remotes in one `--fetch`, the looks and tries of D93 point 5 without locks (`OnDemand.tla` has the lock; M7-5 item 123), how a tree is judged, and a session with a scrubbed snapshot (D77, M4-4b). `scrub` and `check --policy transcripts --fetch` take the same rule (D94, "Consequences"); the model has only `transcript --fetch`.
- `GcPidIsLeftToGit` is about the steps of gitregister. That Git itself takes over a file that is older than 12 hours, also of a living process, stays under "What no rule closes".
- It is bounded, as before: one kill in the fast gate and two in the full one. The promises over time had two kills with the damaged worlds as well, but for those in which a needed object has no whole copy, in a run of its own (215,541 states). Of these only the purge is checked over time, as said under "Evidence". `NoLeftoverStays` cannot hold there by design: the damaged file stays until a person or a purge does something about it.

## Out-of-scope observations

- **A drain in a store that lacks a needed object** runs into the failure of its `gc --auto` each time that there is enough to pack, and where that object is a blob it leaves an unfinished pack for the next writer to remove. One line in the log is all that says so. For M7-5: `doctor` could.
- The nine copies with the older `Store.tla` have an older `Announce.tla` (two of them none) and an older README as well. A test that names a promise from there can name one that has changed since.
- Packet M2-9 still has "`repair --nothing-running` removes the file" in Design 1; its section "After round 7 of the model `store`" takes that back. Who reads only the design builds the wrong thing.

---

The report of round 7, as it was. Its third question is answered by way 1 above, and its decision 1 is taken as D94.

MODEL: store

STATUS: done (round 7, part B: a purge, writers that come late, the ledger's lock file and `repair --nothing-running` without locks). The gated text has eight proposed rules. They are decisions 1 and 2 in `MODEL-announce.md`, and M4-8 needs both.
REQS: REQ-STORE-007, REQ-LEDGER-001, REQ-CAPTURE-008, REQ-PRIV-002

**In short**

- **The design of D89 holds with eight changes, most of them words.** With them every promise holds in 28 worlds with a purge or that command, with one kill and with two.
- **D80 and D89 point 3 do not fit where there are no locks** (your first question). An index that `repair --nothing-running` gives beside a `git gc` that outlived its command can cost a record: 18 states. The smallest rule: when there is a `gc.pid`, the command first runs a `git gc` that drops nothing, and goes on only when no `gc.pid` is left. With locks the two fit.
- **The rule of D90 holds** (your second question). The model now has that removal. Beside such a gc it needs the same rule as above: without it the whole store can go, 9 states.
- **The purge cannot end itself without locks**, whatever the store answers: 20 states, and the program that M4-4a has built does it. That is decision 1 in `MODEL-announce.md`.
- **Decision 1 also closes the case of `transcript --fetch`** (your third question). The purge's own file is the note, and the refusal of D93 can go when decision 1 is taken. A note that every later command finishes does not hold.

The sentences to change, the text for §5.1 and what M4-8 needs are in `MODEL-announce.md`, on top.

## What changed

- `verification/models/store/Store.tla`: the program `purge` (it stands for every command that does the removal here), `repair --nothing-running` without locks as a part of its own, a `git gc` that nobody sees (`stray`), `git gc --prune=now` with its `git prune`, D90, `transcript --fetch`, and 28 new worlds. Four new promises: `FinishedHereIsGone`, `NoTwoGcAtOnce`, `WhatIsNeededIsNeverDeleted`, `APurgeIsFinished`. The old worlds have as many states as before, but for those in which a `gc` can now go on without its command.
- Two old promises are said in another way, because the person's word now ends in the middle of the command (P4). `RepairSaysInOrderOnlyWhenItIs` is claimed without locks until somebody else has begun; before, it was claimed for the whole command. `RepairOfAnOrderedStoreWritesNothing` is claimed everywhere now, but for a plan that is out of date by then (Git's check of the old values stops that write).
- New: `Store.purge.cfg` (fast) and `Store.purge.full.cfg` (full). `Store.ends.cfg` and `Store.ends.full.cfg` have two and nineteen more worlds.
- `verification/models/README.md`: rows for the new promises.

## The first question: an index beside a gc that nobody sees

With locks D80 and D89 point 3 fit. A gc of ours that outlived its command still has the lock, so `repair --nothing-running` does not get it, and a person's gc is what the word excludes.

Without locks, as steps of the product (18 states):

1. A `git gc` was cut short long ago and left a pack without its index. It holds content that no ref names, for example of an `import` that was killed.
2. A hook's drain runs its `git gc`, of an older Git (2.34.8). That lists the packs, this one too, to delete them at its end.
3. The drain is killed. Its gc goes on. The person sees nothing at work and types `repair --nothing-running`, which gives the pack its index.
4. The person runs the `import` again. It finds the content in the pack and does not write it again.
5. The gc deletes the pack. The `import` moves the ledger, says "written", and the ledger names what is gone.

There is no `refs/register/ledger.lock` in this trace, so step (2) of D89 does not look for a gc. The step with real Git, from round 3: a pack that gets its index while a gc of 2.34.8 is at work is deleted with what an `import` found in it, in 20 of 20 rounds.

The same look saves more than a record. When the disk is full, a pack that such a gc has just named looks like one that can get no index. `repair --nothing-running` removes it by its name, while the gc deletes the old packs: 9 states (30 from a store in order), and nothing is left of the store.

**The rule (P2 in the model).** Where there are no locks, `repair --nothing-running` does this after its announcement and before it removes anything:

- A `gc.pid.lock` goes on the person's word, as today.
- When there is a `gc.pid`, it runs `git -c gc.packRefs=false -c gc.pruneExpire=never gc`. Git takes over the file of a process that has ended and refuses beside one that lives.
- When a `gc.pid` is there afterwards, it ends with status 2 and has removed nothing. The exit status of that gc says nothing: in a store in which a needed pack has lost its index it is 128 too.

I tried it with both Gits in seven states of a store (the process ended, alive, on another machine, older than 12 hours; a needed pack without its index; a spare one). Whether `gc.pid` is gone was the right answer each time, and nothing that a ref needs was lost. It costs one more `git gc`, and only when there is a `gc.pid`.

## The second question: D90

The model has a step for it (`Remove`): the look asks whether every ref can be walked without the pack, and the pack goes a moment later by its name. Three worlds have a pack that has lost its index, two of them with a full disk. The rule holds. Taken back, `WhatIsNeededIsNeverDeleted` fails after 9 states, and with locks after 8. Beside a gc that nobody sees it is not enough by itself, because the look and the removal are two steps; with P2 it is.

## The third question: `transcript --fetch` without locks (D93, point 4)

**There is a rule, and it is decision 1. No note is needed.** It was cheap. For the store `--fetch` is a writer like `import`: it asks the ledger, brings objects with a `git fetch`, and moves one ref in a transaction that names the ledger. The model has it now, with locks (`PurgeFetch`) and without (`NoLocksFetch`).

- *With the text of D89* the case of the audit fails after 20 states, and it needs no kill: Git refuses the transaction of the late `--fetch`, and what it has brought stays.
- *With decision 1* every promise holds, with two kills too (74,876 states). The purge's own file is the note. `here` stays in it whatever the store answers at the moment of the purge, no `sync` can take it out, and `repair --nothing-running` removes the transcript. The same holds for a tombstone that arrives: a clone in which somebody can type `--fetch` has the entry of the session, so the file is written (§5.6, "A clone needs no file when it has nothing of the session at all").
- *With locks* it holds as it is (154,742 states with two kills), also when `git fetch` alone is killed and its `index-pack` goes on. The purge then finds the unfinished file and takes it away, or finds what has come.

**The candidate, a note that every later command finishes, does not hold.** When a later command removes what no ref reaches, under the ledger's lock file but without the person's word, a writer beside it loses a record: an `import` finds content there that an earlier run had left, does not write it again, and the gc drops it (`RefsNameWhatIsThere`, 27 states). So a note too could only be finished by `repair --nothing-running`, and it would say what the purge's file says already.

**So it holds only with `repair --nothing-running`.** You wrote that the refusal is then probably the better product. With decision 1 I see it the other way: a clone without locks needs that command after each purge anyway, so `--fetch` asks for nothing new. What is left is a tree that the command brings and refuses. Without locks it may delete no object, and D93 has it removed before the command ends. Three ways:

1. *Lift the refusal, with decision 1.* The command says that what it refused stays in the store until `repair --nothing-running`. That command then has to drop what no ref reaches at once (`--prune=now`) also when no file has `here`, in place of after two weeks (step 5 of the text for §5.1 then has `--prune=now` alone). The model holds with that (all worlds with a purge or that command but one, one kill, 587,582 states; not in the gate). **I lean to this.**
2. *Keep the refusal.* Right without decision 1.
3. *Fetch into a directory of its own*, with the store and the code repository as alternates, read from there, and remove it at the end. The store never has an object of it, and any later command may remove an old one, so no person is needed. But the transcript is not kept. I tried it with both Gits: nothing reached the store or the code repository. It is in no model.

## The eight proposed rules

| | Rule | Without it |
|---|---|---|
| P1 | Only `repair --nothing-running` takes `here` out, whatever the store answers | `NoLocksSame`: `FinishedHereIsGone` 20; `NoLocksLeft`: `FinishedHereIsGone` 14; `NoLocksFetch`: `FinishedHereIsGone` 20 |
| P2 | It first makes sure that no `git gc` is at work, whenever there is a `gc.pid` | `UnseenHalf`: `RefsNameWhatIsThere` 18, `RepairOfAnOrderedStoreWritesNothing` 10, `RepairSaysInOrderOnlyWhenItIs` 28; `UnseenFull`: `RefsNameWhatIsThere` 9, `OnlyLeftoversAreRemoved` 7, `RepairOfAnOrderedStoreWritesNothing` 11, 1 more; `NoLocksFull`: `RefsNameWhatIsThere` 30, `OnlyLeftoversAreRemoved` 28, `RepairOfAnOrderedStoreWritesNothing` 32 |
| P3 | It takes away what killed writers left before it does the removal, and not last | `NoLocksLeft`: `FinishedHereIsGone` 27, `RepairSaysInOrderOnlyWhenItIs` 16 |
| P4 | Once its own lock file is there, it does nothing more on the person's word | `WordImport`: `OnlyLeftoversAreRemoved` 39; `WordSync`: `OnlyLeftoversAreRemoved` 38; `WordHook`: `OnlyLeftoversAreRemoved` 41, `NoTwoGcAtOnce` 51 |
| P5 | `sync` and `fetch` look for a lock file of Git before they fetch | `WordSync`: `RefsNameWhatIsThere` 31 |
| P6 | An unfinished file of Git keeps a purge open, with locks too | `PurgePerson`: `FinishedHereIsGone` 28 |
| P7 | A missing tombstone is written first, also when it is `repair` that finishes the purge | `WordImport`: `AnEntryHasItsSnapshot` 7 |
| P8 | It waits for the drains that it sees, and takes announcements away after that | `WordHook`: `RefsNameWhatIsThere` 30, `TheLedgerOnlyMovesForwards` 26, `OnlyLeftoversAreRemoved` 16, 6 more |

P1, P2, P4 and P8 change what the command does. P3 is an order. P5 is one look more in `sync` and `fetch`. P6 and P7 are words that an implementer could miss.

## Evidence

On the final bytes, no error in any (two workers, beside the work of other agents):

| Configuration | Gate | Distinct states | Depth | Time |
|---|---|---|---|---|
| `Store.cfg` | fast | 189,826 | 83 | 13 s |
| `Store.purge.cfg` | fast | 186,330 | 95 | 12 s |
| `Store.ends.cfg` | fast | 25,236 | 77 | 32 s |
| `Store.full.cfg` | full | 2,747,663 | 101 | 153 s |
| `Store.purge.full.cfg` | full | 4,732,838 | 118 | 254 s |
| `Store.ends.full.cfg` | full | 521,289 | 112 | 885 s |

The lines for `verification/models.txt` are in `MODEL-announce.md`, together with those of `Announce.tla`.

**Each part bites.** I measured both tables of the header again: every rule of D72, D76, D80, D85, D89, D90 and P1 to P8 taken back alone, with all promises that fail, and one change for each other promise. What is new in this round, besides the table above:

| Taken back | What fails, in states |
|---|---|
| D85: a drain does not heed the announcement of `repair --nothing-running` | `WordHook`: `RefsNameWhatIsThere` 30, `TheLedgerOnlyMovesForwards` 26, `OnlyLeftoversAreRemoved` 16, 6 more |
| D89, point 1: a purge without locks runs its `git gc --prune=now` itself | `NoLocksSame`: `RefsNameWhatIsThere` 29, `FinishedHereIsGone` 30 |
| D89, point 2: that gc runs without `ledger.lock` | `WordImport`: `RefsNameWhatIsThere` 28; `WordHook`: `RefsNameWhatIsThere` 30; `WordSync`: `RefsNameWhatIsThere` 29 |
| D89, point 3: the person's word removes `gc.pid` | `UnseenOld`: `RefsNameWhatIsThere` 19, `NoTwoGcAtOnce` 21, `RepairSaysInOrderOnlyWhenItIs` 18, 2 more; `UnseenHere`: `RefsNameWhatIsThere` 17, `NoTwoGcAtOnce` 16, `APackWithoutItsIndexStays` 27, 2 more; `UnseenFull`: `RefsNameWhatIsThere` 10, `OnlyLeftoversAreRemoved` 8, `NoTwoGcAtOnce` 10, 2 more |
| D90: a pack goes on the word alone | `LostPackFull`: `WhatIsNeededIsNeverDeleted` 9; `PurgeLost`: `WhatIsNeededIsNeverDeleted` 8 |
| nobody runs the purge again | `PurgeLeft`: `APurgeIsFinished` 12 |
| nobody says that nothing else is running | `NoLocksPurge`: `APurgeIsFinished` 25 |
| without locks, `repair` removes leftovers last (D89) | `NoLocksImport`: `APurgeIsFinished` 27 |

**With the real thing**, in temporary stores, each with Git 2.56.1 and 2.34.8:

- `git gc --prune=now` under a `ledger.lock` ends with 0 and drops what nothing reaches. Git refuses every transaction that names the ledger meanwhile, also as a check. The `pack-refs` of that gc fails there; 2.34.8 then ends with 128 beside a stale `packed-refs.lock` and removes nothing. With `gc.packRefs=false` both work.
- A `git fetch` into the store while `git prune --expire=now` is at work, and then the transaction: in 6 of 13 rounds the ledger named what was gone, in 7 Git refused. So the rule that Git refuses is not enough by itself (P5).
- SIGKILL to the `git gc` alone: its `git repack` goes on, and `gc.pid` stays with the number of an ended process.
- The program of M4-4a, for decision 1: `MODEL-announce.md`.

## Needs a decision

The two in `MODEL-announce.md`, and with the first one what becomes of the refusal of `transcript --fetch` (above, the third question: three ways, I lean to the first).

## The sentences against the model

In `MODEL-announce.md`, one table for both models.

## Not done / known gaps

- A scrub is only what it is for the store: a writer, and the same removal. Its own steps and two writers of `purging/<session id>` are in no model.
- The model has one ref for the purged session and one object for all that the store has of it.
- "What no rule closes" in the header has the cases that no rule closes. New there: a wrong word; a `git gc` whose process alone is killed; a `repair --nothing-running` that stands still for an hour before its lock file is there, and a hook's drain that is still at work after the 10 seconds.
- `Store.purge.full.cfg` has two kills in all worlds but one (`NoLocksDrainGc`: one).
- It is bounded, as before.

## Out-of-scope observations

- The purge of M4-4a (`.work/accept-m44a`) ends with status 0 and no file where there are no locks and the session is not here: `without_locks_a_purge_of_what_is_not_here_is_finished` (`crates/cli/tests/cli/purge/lockless.rs`) expects that. With decision 1 that expectation changes.
- `a_killed_drain_is_not_in_the_way_when_nothing_is_running` (M2-9): with P8 one run is still enough, and it takes the 10 seconds of the wait. The test needs the clock of `drain/announce.rs`.
- `scrub` and `check --policy transcripts --fetch` fetch a transcript in the same way (§5.6, §5.7). D93, point 4, says what `transcript --fetch` does without locks, and nothing about those two.

---

The report of round 3, as it was. Its decision is taken as D80.

MODEL: store

STATUS: done (round 3: D76, and point 7 of D78, are the model's text)
REQS: REQ-STORE-007, REQ-LEDGER-001, REQ-CAPTURE-008, REQ-INST-001, REQ-INST-004, REQ-INST-006, REQ-NFR-004, REQ-VER-007

**In short**

- **The text needs one more rule, or the store can still be lost.** The full configuration found this after D76 was in. `repair`, or a drain, gives a pack its index back while a person's `git gc` of an older Git is at work. An `import` that runs for the second time then finds its old objects in that pack and does not write them again. The `git gc` deletes the pack at its end, because it had the pack on its list, and a ref names a commit that is gone. No kill is needed. With a real Git 2.34.8, held at the right place by a wrapper, it happened in 20 of 20 rounds.
- **The rule that closes it** is decision 1: a pack gets its index only when there is no `gc.pid.lock` and no `gc.pid` younger than 12 hours. The model has it, marked as proposed. M4-4a (`give_index`) and M2-9 need the answer.
- With that rule TLC finds no error in any of the four configurations. They check 28 promises.
- Your points 1 to 4 are in. The keys that a drain writes were cheap to add, and so was `init` reading its section back. The assumption about `gc.pid.lock` is gone from the header.
- D78 landed while I worked, so `repair` now ends a merge that was cut short. That holds, and it may end the merge before or after it completes captures.
- The `sharing` report was right about my model: "never an entry without its snapshot" is false for a session that is captured again. The model now has such a session, and the promise has the wording of M2-10.

"The text" below is ARCHITECTURE and DECISIONS on `dev` at ddbc0e3, with the packets as they are there.

## What changed

Since round 2, in `verification/models/store/Store.tla`:

- Only `repair --nothing-running` removes `gc.pid.lock`. That file of a `gc` at work can now get any age.
- A drain that is about to pack writes the two keys if they are missing, then gives each pack without an index its index. Nobody packs while a pack without one is left, `repair` neither.
- A pack gets its index only when no `git gc` can be at work (the proposed rule, `AGcCanBeAtWork`).
- `repair` ends a merge that was cut short, and a `sync` ends it before it asks the remote (D78). `repair` does it here before it completes captures; the other order holds too (a trial, 6,847,905 states). No promise needs a next `sync` any more.
- A session can have been captured before, and a new capture then replaces the older snapshot (§5.3, steps 6 and 8).
- A drain can also end without packing, as when it gives way.
- The last look of `repair` is the listing that M2-9, point 4, asks for. The model had also looked for half a capture and for a missing key. No promise needs those two, nor the listing of remotes: `repair` knows whether it ended the merge.
- `init` reads its section back.
- Two new promises. `ADrainCanPack`: when a drain is about to pack and no other Git is at work, only two things keep it from packing: what the person's word removes, and for 12 hours the `gc.pid` of a killed `gc` that left a pack without its index. `AnEventKeyIsNotLeftAlone`: without locks, `init` mends an event key that has lost its command.

The files, in `/Users/tomas/experiments/gitregister/.work/model-store`:

- Four configurations, with the same names as in round 2, and new worlds in all of them.
- `verification/models/README.md`: 27 rows of `store`, one for each promise but one row for the two about hooks. The rest is the file of `dev` at ddbc0e3.

## Evidence

| Configuration | Gate | What it checks | Distinct states | Depth | Time |
|---|---|---|---|---|---|
| `Store.cfg` | fast | the 19 promises about states and steps, 13 small worlds | 184,885 | 81 | 10 s |
| `Store.ends.cfg` | fast | the 9 over time, 8 smaller worlds | 17,269 | 54 | 19 s |
| `Store.full.cfg` | full | the 19, 23 larger worlds: two kills, five programs, no locks after sleep | 2,605,553 | 101 | 4 min 8 s |
| `Store.ends.full.cfg` | full | the 9, 18 worlds: all small ones, two more without locks, three with two kills | 246,702 | 81 | 7 min 57 s |

No error in any. Two workers, beside the work of other agents (load 85 to 230).

Lines for `verification/models.txt`:

```
fast verification/models/store/Store.tla Store.cfg 184000 TypeOK RefsNameWhatIsThere TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays RepairOfAnOrderedStoreWritesNothing
fast verification/models/store/Store.tla Store.ends.cfg 17200 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
full verification/models/store/Store.tla Store.full.cfg 2600000 TypeOK RefsNameWhatIsThere TheRemoteOfARecordIsKnown ReportedIsThere WhoGaveUpWroteNothing AHookNeverWaits QueuedIsNeverLost TheHolderIsAlone NoReaderBesideItsWriter OnlyLeftoversAreRemoved TheStateSaysNoMoreThanTheStore RepairSaysInOrderOnlyWhenItIs AnEntryHasItsSnapshot NoEventKeyWithoutItsCommand ADrainCanPack TheLedgerOnlyMovesForwards AStrangeRefStaysWithoutTheWord APackWithoutItsIndexStays RepairOfAnOrderedStoreWritesNothing
full verification/models/store/Store.tla Store.ends.full.cfg 246000 TypeOK AHookEnds TheLockComesFree RepairEnds NothingTemporaryStays NoLeftoverStays TheLedgerCatchesUp AWaitingCommandGetsItsTurn AStoppedCommandKeepsNobodyAway AnEventKeyIsNotLeftAlone
```

**The new fault.** The two traces, for tests by name (M2-9). In both, an earlier `gc` of ours dropped a pack that nothing had reached for two weeks, and was killed when it had deleted the index and not yet the pack.

1. *With `repair`* (20 states). A person's `git gc` of 2.34.8 lists the packs, this one too, **and stops before it deletes them**. `repair` gives the pack its index. An `import` of the same session finds its objects there, writes nothing, and moves its refs. The `git gc` goes on and deletes the pack.
2. *With a drain* (34 states). The same, and it is the drain of a hook that gives the pack its index, because it is about to pack.

A `sync` in place of the `import` fails in the same way (21 states), when an earlier fetch of the same ledger was dropped like that.

With real Git, whose `git gc` a wrapper holds after it has written its packs and before it deletes the old ones, so that every round hits that place (scripts `revived.py`, `deletes.py` and `delay.py`, logs beside them, in `.work/_scratch/model-store/round3`):

| The person's `git gc` | An index at once | No index while there is a `gc.pid` |
|---|---|---|
| 2.34.8 | a ref names what is gone in 20 of 20 rounds, also when our own Git is 2.56.1 | 0 of 20 |
| 2.56.1 | 0 of 20: it does not list such a pack | not needed |

2.56.1 deletes the index of a pack first, and 2.34.8 the pack. So with these two versions the fault needs both on one machine, as when an IDE brings its own Git. I did not check the versions between them: one that lists such packs and deletes the index first could do it alone.

**The rules taken back**, each alone (the header of `Store.tla` has this for D72 too):

| Rule | In its place | What fails, and after how many states |
|---|---|---|
| D76, 1 | `gc.pid.lock` goes when it is an hour old | `RefsNameWhatIsThere` 26, `OnlyLeftoversAreRemoved` 7, `APackWithoutItsIndexStays` 25 |
| D76, 2 | a drain gives no pack its index | `ADrainCanPack` 19 |
| D76, 2 | a drain packs beside a pack that gets no index | `APackWithoutItsIndexStays` 25 |
| D76, 2 | `repair` packs beside one | `APackWithoutItsIndexStays` 12 |
| D76, 3 | a drain does not write the two keys | `RefsNameWhatIsThere` 35, `TheLedgerOnlyMovesForwards` 36, `ReportedIsThere` 39, `OnlyLeftoversAreRemoved` 27, `TheStateSaysNoMoreThanTheStore` 38 |
| D76, 4 | `init` does not read its section back | `AnEventKeyIsNotLeftAlone` 9 |
| D78, 7 | `repair` does not end the merge | `TheLedgerCatchesUp`, `NoLeftoverStays` (over time) |
| proposed | an index is given beside a `gc` | `RefsNameWhatIsThere` 20 (`repair`), `RefsNameWhatIsThere` 34 (a drain) |

**One run of `repair --nothing-running` is enough** (M2-9, point 5; a trial, not in the model): when nothing is killed during that run, it leaves no leftover, no event that waits or is set aside, no half of a capture and no merge that was cut short. It holds without locks (650,366 states) and with them (174,252; there no child keeps a copy of the lock for a moment, because the model has no clock and `repair` could give up at once). When its drain does not have the person's word yet, it fails after 41 states.

**The six promises of the task.** All hold in these configurations. The header says what gives each fairness.

| | In the model | Fairness it needs |
|---|---|---|
| 1. A ref names what is there; no ledger commit is lost | `RefsNameWhatIsThere`, `TheLedgerOnlyMovesForwards`; for a remote's records `TheRemoteOfARecordIsKnown`, `TheLedgerCatchesUp` | only the last: as `NoLeftoverStays` in 5 |
| 2. What was reported stays | `ReportedIsThere`, `WhoGaveUpWroteNothing`, `TheStateSaysNoMoreThanTheStore` | none |
| 3. No hook waits; nothing queued is lost | `AHookNeverWaits`, `QueuedIsNeverLost`, `AHookEnds` | only the last: the system runs the hook |
| 4. A dead program's lock comes free, a live one's is never taken | `TheHolderIsAlone`, `NoReaderBesideItsWriter`; `TheLockComesFree`, `AWaitingCommandGetsItsTurn`, `AStoppedCommandKeepsNobodyAway` | the last three: programs go on, and **every Git ends**, which nothing in the product makes sure of |
| 5. `repair` | `OnlyLeftoversAreRemoved`, `APackWithoutItsIndexStays`, `ADrainCanPack`, `AnEntryHasItsSnapshot`, `AStrangeRefStaysWithoutTheWord`, `RepairSaysInOrderOnlyWhenItIs`, `RepairOfAnOrderedStoreWritesNothing`; `RepairEnds`, `NoLeftoverStays` | the last two: as in 4. `NoLeftoverStays` also needs that a person runs `repair` again while something is left, at last with `--nothing-running`, and that time passes where an age decides |
| 6. Nothing under `refs/register/tmp` stays | `NothingTemporaryStays` | as in 4, and a later write or `repair`. Without locks also time, and at last `--nothing-running` |

`NoEventKeyWithoutItsCommand` and `AnEventKeyIsNotLeftAlone` are about `init` and `uninstall` (the second needs that `init` goes on), `TypeOK` about the model.

**What the text before D72 did not keep** (round 1; `-` holds). Each number is the length of a trace, in states:

| Promise | Crashes | SetAside | Sharing | APersonsGc | NoLocks | NoLocksRepair |
|---|---|---|---|---|---|---|
| `RefsNameWhatIsThere` | - | - | - | 15 | - | 16 |
| `TheLedgerOnlyMovesForwards` | - | - | - | 13 | - | - |
| `ReportedIsThere` | - | - | - | 17 | - | - |
| `OnlyLeftoversAreRemoved` | - | - | - | - | - | 14 |
| `TheStateSaysNoMoreThanTheStore` | - | - | - | 16 | - | - |
| `AnEntryHasItsSnapshot` | 11 | 10 | 12 | 10 | 12 | 10 |
| `RepairSaysInOrderOnlyWhenItIs` | 26 | 38 | 28 | - | - | 35 |
| `RepairOfAnOrderedStoreWritesNothing` | - | - | - | 44 | - | - |
| `NoLeftoverStays` | 37 | 47 | 57 | 48 | - | 44 |

With a hook and a drain in place of the `import`, `QueuedIsNeverLost` failed beside a person's gc too (19).

**The four older traces beside a person's `git gc`**, for the tests of M2-9. In each, the stand-in for that gc has to stop at the place in bold. The rounds with real Git are those of round 1 (scripts and logs in `.work/_scratch/model-store`: `person.py`, `pack.py`, `back.py`, `order.py`, `waits.py`).

1. *A pack without its index* (D72 rule 1, 18 states). The gc has given its new pack its name **and stops before it names the index**. A writer of ours finds a pack without an index. The gc names the index, the writer removes what has the name, and the gc deletes the old packs. Every ref names objects that are gone. An hour does not help: when an earlier gc over the same objects was killed at that place, the writer finds the old pack and then removes the new one, which has the same name. *Real Git:* the store was lost in 64 of 64 removals with 2.56.1 and in 70 of 70 with 2.34.8.
2. *`gc.pid`* (rule 2, 25 states). The store is one pack. An `import` has made its temporary refs and is killed. The gc writes one new pack, with the draft in it, **and stops before it deletes the packs that it had listed**. `repair` deletes the temporary refs, removes `gc.pid` and packs: without the draft its pack is the first one again, with the same name, so it deletes the other. The gc goes on and deletes the first one. *Real Git:* lost in 27 of 80 rounds with 2.56.1 and in 80 of 80 with 2.34.8.
3. *Old objects* (rule 3, 14 states). An `import` was killed more than two weeks ago, and its objects lie in a pack that nothing reaches. The same import runs again: `fast-import` finds the objects and does not write them. The gc looks at what the refs reach before that import has its temporary refs, **and stops before it deletes the old pack**. The import moves its refs. The gc goes on, and the ledger names a commit that cannot be read. *Real Git:* so with both.
4. *Refs* (rule 4, 20 states). The gc packs the refs: it has the lock file of the ledger's ref **and stops before it deletes the loose ref**. A writer of ours removes that lock file as a leftover, moves the ledger and says "written". The gc deletes the loose ref, and the ledger is back at its old value. *Real Git:* in 5 of 300 rounds with 2.34.8, in none of 300 with 2.56.1. So this test needs the older Git or a stand-in.

**It bites.** The header has two tables: each rule of D72 and D76 and the proposed one taken back, and 37 more changes, each with the promise that then fails and the length of its trace. Between them every promise fails at least once. By TLC's coverage every step of the model is taken in the fast or the full gate, but for the two that need a store without the keys beside a person's gc (`GcPacksRef`, `GcPrunesRef`).

**More of real Git in this round** (2.56.1 and 2.34.8, temporary stores)

- `git index-pack -o <name>` with a name that does not end in `.idx`: 2.56.1 ends with status 128 ("does not end with '.idx'"). With `--no-rev-index` it works, and so does 2.34.8. The index has the same bytes as the lost one.
- An index whose pack is gone: Git reads the store as before, and the next `git gc` deletes it (both).
- A `gc.pid` that is 13 hours old, of a process that lives: a second `git gc` takes it over and runs. With the time of that file set to now, it refuses (both).
- From `gc.pid.lock` to the start of `git repack`, which lists the packs, a `git gc` took 28 ms or more (60 runs of each Git, busy machine).

## Needs a decision

**1. A pack gets its index only when no `git gc` can be at work.** I recommend it, before M4-4a and M2-9 land. For §5.1, "Leftovers":

> A pack gets its index only while the store has no `gc.pid.lock` and no `gc.pid` younger than 12 hours (as long as Git respects it), looked at just before the index gets its name; `repair --nothing-running` does not ask. Until then the pack stays, nobody packs, and `repair` and `doctor` name it.

- What it costs: when a `gc` was killed in one of the short moments in which a pack has no index (between its two names, or while it deletes an old pack), nothing packs for up to 12 hours, and a purge stays open for as long. `repair --nothing-running` ends the wait at once.
- What is left: a `git gc` that starts between the look and the rename. Before it lists the packs it has to start another program, which took 28 ms or more here, and the look and the rename are two calls one after the other.
- What to change: `give_index` of M4-4a (`crates/host/src/store_io/index.rs` in `.work/m44a`), which has no such look now; one sentence in D76 or a decision of its own; M2-9, new point 2, and its tests of acceptance (the two traces above). The test `a_gc_that_was_killed_is_made_good` (`crates/cli/tests/cli/repair.rs`) kills a real `gc` at seven moments and expects that one `repair` is enough. When a kill hits one of those short moments, `repair` will then end with status 2, and `--nothing-running` finishes it.
- In the model only words change if you take the rule as it stands: "proposed" goes in the header of `Store.tla` and "NOT IN THE TEXT YET" at `AGcCanBeAtWork`, and the same in the README row of `APackWithoutItsIndexStays`.
- Other ways. *Let a pack wait only when it is not younger than the `gc.pid`*, because only such a pack can be on that `git gc`'s list: holds too (576,056 states in larger worlds). It saves the wait after a `gc` that was killed between its two names, but not after one that was killed between two deletions, and of those moments there is one for each old pack. *Ask whether the process in `gc.pid` lives*: holds too, and heals at once, but `std` cannot ask that, and the file can name another machine. *Pack first and give the index afterwards*: Git then judges the `gc.pid`, but the older Git deletes the pack, against §5.1. *Take Git's own `gc.pid.lock` meanwhile*: exact, but a kill leaves a file that only the person's word removes.

**2. Close Git's 12 hours for our own `gc`?** I recommend it, in M2-9. It is less urgent.

- Git respects the `gc.pid` of a living process for 12 hours only. A machine sleeps for longer than that while a person's `git gc` runs in the store. It wakes up, and a drain or `repair` starts a `gc` beside the first one. Each can then delete the pack that the other relies on: `RefsNameWhatIsThere` fails after 26 states.
- That is the danger of `gc.pid.lock` again. The sleep must be longer, but it can begin at any moment of the `git gc` and not in one instant only.
- The step: before gitregister starts a `gc`, it sets the time of a `gc.pid` that is there to now (`File::set_modified`). Git then asks whether the process lives, however old the file was. Every promise holds with it when a person's `gc` slept (139,341 states), but for the two cases below.
- What it costs: a `gc.pid` whose number belongs to another program by now, or that names another machine, is no longer taken over by us after 12 hours. Then nothing packs until `repair --nothing-running`.
- What it leaves, both only after a sleep of more than 12 hours: the fault of decision 1, whose rule goes by the same 12 hours (21 states); and a person who types `git gc` beside one of ours that slept. The second deletes a pack that has its name and not yet its index (`APackWithoutItsIndexStays`, 25 states). No ref loses anything by that, because while ours is at work nobody else moves a ref.
- Neither D76 nor the model has it. In `Store.tla` it is three lines, in `StartGc` and `AnHourPasses`.

## Where the text still says something else

The first six can become faults of the program. The others are small.

| Where | It says | The model has, or Git wants |
|---|---|---|
| §4.3; §5.5, step 4; D78, point 7; M2-9, new point 4 | a merge was cut short when the copy "is ahead of the local ledger" | ... when the copy has a record that the local ledger lacks (D78's "comparison of two trees"). `repair` drains first, so its own drain can have moved the ledger, and then the copy is not ahead in Git's sense. A `repair` that asks Git for "ahead" leaves the merge and says "in order" (42 states) |
| M2-9, new point 5 | `repair` "removes a stale `lock` file before its drain" | Git's lock files: `*.lock` under `refs/register/`, `packed-refs.lock`, `packed-refs.new`. Never `register/lock`: it "stays in place" (D26), or two programs can each have "the lock" |
| §5.1, "Leftovers" | the index gets "a temporary name beside it that does not end in `.idx`" | Add `--no-rev-index`, or Git 2.56.1 refuses the name. And the name must be one that a later writer removes as unfinished (`tmp_*`). M4-4a does both |
| §5.6; M2-9, design 5 | a purge stays open when Git refuses its `gc` because of a `gc.pid` | Also because of a `gc.pid.lock`. If a killed `gc` left that one, only `repair --nothing-running` helps, so the purge has to name that command |
| D76, "What it costs" | "One `index-pack` in a drain after a `gc` that was killed" | For a pack that gets no index it is one in every drain that comes to its packing, each reading the whole pack, until a person runs `repair --nothing-running`. A note of the pack that failed would save them |
| §5.1, "The order of `repair`" | nothing about the person's word | "With `--nothing-running` its drain already removes Git's lock files." Otherwise a reader builds the word into the last part only |
| §5.1, "Leftovers" | "Two things that a killed `git gc` leaves are not removed" | Three: the pack, `gc.pid`, `gc.pid.lock` |
| §5.1, "a drain that is about to pack" | not when that is | Before every `git gc --auto` of the detached drain. Only Git knows whether its thresholds are reached |
| M2-9, acceptance 2 | "`host` test `after_a_killed_gc_the_store_is_packed_again`" | It is in `crates/cli/tests/cli/repair.rs`. It plants a `gc.pid.lock` too, which plain `repair` now leaves and names, with locks as well |
| M2-9, acceptance 3 and new point 6 | keys "from `init` and from `repair`"; three more promises | Also from a drain, also when its `gc --auto` then has nothing to do. And two more promises: `Store.ADrainCanPack`, `Store.TheLedgerCatchesUp` |
| M7-5, items 63 and 67 | 63: the drain packs nothing while such a pack is there | It gives the index first (D76). Item 67 can name `Store.AnEventKeyIsNotLeftAlone` |

One question of words is open: `doctor` names a `config.lock`, and nothing says that `repair` does. The file is in nobody's way but that of a person's `git config`, so either is right. The model does not have it.

## Not done / known gaps

- `scripts/gate fast` was not run: this session was to start no cargo builds. The four `.cfg` files need their lines in `verification/models.txt`, or the gate refuses them.
- The model is bounded and is about the design, not the code. It knows of Git what its header says, nothing of bytes, and of time only the order.
- What Git versions between 2.34.8 and 2.56.1 do with a pack without its index was not tried.
- **No model has D41**, how two drains without locks keep apart. The header of `drain` leaves file systems without locks to `store`, and mine left D41 to `drain`; mine says so now. Every promise of `store` holds with two drains at work at once there. What D41 protects is the state of a session that both fold. It is a small protocol of its own (announce, look, give way), if you want it modelled.
- Not in the model: how a register is made and deleted, power cuts, `git maintenance` with other tasks than `gc`, the push and a remote that changes (`sharing`), the removal of content and what a tombstone in a merge asks for (`purge`).
- No configuration has what is known to fail: what 5.1 says a person must not type (`git repack -a -d`: store lost after 24 states), Git's 12 hours, a person's `git gc` in a store that does not have the two keys yet, and an `init` that is killed without locks before it has read its section back.
- That `repair` says "in order" only when it is so is not claimed beside a live Git of a person: that one can leave something after the look.
- An entry without its snapshot that an older version left cannot be found: it looks like the entry of a session whose content is elsewhere (D29). D72 rule 5 keeps new ones out.
- The tests that the README rows name were found by name and comment. I did not read each body, and ran none. Four of them are in `.work/m44a`, not on `dev`.
- The index of my copy still has round 2, staged by you. Round 3 is in the working tree. Stage again before you make a patch.

## Out-of-scope observations

None in this round.

---

## Appendix: the unfinished text of round 7c, as a patch

From the pause on 2026-12-28; see the first section. It applies to the `Store.tla` of round 7b, for example with `patch -p0` in the root of the repository. The result parses, and two sets of worlds were run on it. It is not to be landed as it is.

~~~diff
--- verification/models/store/Store.tla (round 7b, sha256 72c1c7afb46f)
+++ verification/models/store/Store.tla (round 7c, unfinished)
@@ -719,5 +719,5 @@
   reflocks,   \* the lock files of refs (`*.lock` under refs/register, `packed-refs.lock`, `packed-refs.new`)
   files,      \* what else a writer has while it works: see `Kinds`
-  guarded,    \* the store's own `config` has the two keys for a Git that gitregister does not start (5.1, "Packing")
+  guarded,    \* the store's own `config` has the keys for a Git that gitregister does not start (5.1, "Packing"; `Forms`)
   \* Beside the store
   queue, aside,   \* the events that wait, and those in `events/failed/`
@@ -743,6 +743,6 @@
 \* left: the refs that a transaction still has to move. found: what a `fast-import` found and does not write again. old, new:
 \* the packs that a `gc` found, and those that it makes. drops: what it drops of that which nothing reaches: "nothing", what
-\* is "old" (two weeks), or "all" (`--prune=now`).
-NoJob  == [does |-> "none", at |-> "", left |-> {}, found |-> {}, old |-> {}, new |-> {}, drops |-> "nothing"]
+\* is "old" (two weeks), or "all" (`--prune=now`). form: how it packs (`Forms`).
+NoJob  == [does |-> "none", at |-> "", left |-> {}, found |-> {}, old |-> {}, new |-> {}, drops |-> "nothing", form |-> "all"]
 Job(does, at, left) == [NoJob EXCEPT !.does = does, !.at = at, !.left = left]
 File(what, of, p) == [what |-> what, of |-> of, by |-> p, old |-> FALSE]
@@ -770,9 +770,13 @@
   /\ lock = Nobody /\ copy = FALSE
   /\ sign = IF w.stopped = {} THEN Nobody ELSE CHOOSE p \in w.stopped : TRUE
-  /\ packs = ({OfLedger(refs.ledger) \cup (IF w.packed THEN OfSession(refs.session) ELSE {}) \cup (refs.other \ w.nowhere)
-                \cup {Bad(x) : x \in w.rotten}}
-               \cup (IF w.unreached = {} THEN {} ELSE {w.unreached \cup {Times}})) \ {x.of : x \in w.files}
+  /\ packs = LET bad  == {Bad(x) : x \in w.rotten}
+                 pack == (OfLedger(refs.ledger) \ w.rotten) \cup (IF w.packed THEN OfSession(refs.session) ELSE {})
+                         \cup (refs.other \ w.nowhere)
+             IN ((IF w.kept THEN {pack, bad \cup {Keep}} ELSE {pack \cup bad})
+                 \cup (IF w.unreached = {} THEN {} ELSE {w.unreached \cup {Times}})) \ ({x.of : x \in w.files} \cup {{}})
   /\ broken = w.broken
-  /\ single = (IF w.packed THEN {} ELSE OfSession(refs.session)) \ ({x.of : x \in w.broken} \cup w.nowhere)
+  \* What the pack has damaged of the ledger is there as a single object too, or `w.lost`.
+  /\ single = ((IF w.packed THEN {} ELSE OfSession(refs.session)) \cup (w.rotten \cap OfLedger(refs.ledger)))
+              \ ({x.of : x \in w.broken} \cup w.nowhere)
   /\ temps = w.temps /\ guarded = w.guarded
   \* Without locks a `git gc` of ours that drops something runs under a lock file that `repair` made (5.1).
@@ -830,4 +834,6 @@
 Reads  == There \ {x.of : x \in {y \in broken : y.is = "cut"}}
 Kept  == {x \in packs : Keep \in x}                    \* the packs that Git keeps whole
+\* What the packs of S have, by name. A name does not say whether the copy is whole.
+NamesIn(S) == UNION S \cup {x \in w.rotten : Bad(x) \in UNION S}
 \* What the refs of gitregister reach, of the temporary ones those in T.
 ReachedWith(T) == OfLedger(refs.ledger) \cup OfLedger(refs.remote) \cup OfSession(refs.session) \cup refs.other
@@ -863,10 +869,13 @@
 GetsNoIndex(x) == x.of = {} \/ w.full
 GetsIndex(p, x, damage) == ~GetsNoIndex(x) /\ (p = "repair" \/ x.of \cap {y.of : y \in damage} = {})
-\* Proposed for D96, point 7. Git 2.56 stops its `gc` beside a file that has the name of a single object and is none ("empty",
+\* D96, points 7 and 9. Git 2.56 stops its `gc` beside a file that has the name of a single object and is none ("empty",
 \* "nothing"), and a write of that object leaves the file as it is. So `repair` looks for such files before it reads and writes
-\* anything, and each removal that takes objects away before its `gc` (`AsksFiles`). They have fixed names, so without locks
-\* that is for `repair --nothing-running`.
-Clears(p) == (IsRepairing(p) /\ w.locks) \/ TakesObjects(p)
+\* anything, and each removal that takes objects away and each drain that packs right before its `gc` (`AsksFiles`). They have
+\* fixed names, so without locks that is for `repair --nothing-running`.
+Clears(p) == ((IsRepairing(p) \/ p = "drain") /\ w.locks) \/ TakesObjects(p)
 IsNothing(x) == x.is \in {"empty", "nothing"}
+\* An empty one can be told by its size alone, without Git. So "whoever holds the lock removes the empty files under
+\* `objects/xx/` before it writes" (D96, point 10), with the other leftovers (`Look`), and a `sync` before its `git fetch`.
+IsEmpty(x) == x.is = "empty"
 \* What stays until somebody runs `repair --nothing-running`, with locks too. (A `gc.pid` goes with the next `git gc`.)
 OnlyTheWordRemoves(x) == x.what = "gc.pid.lock" \/ (x.what = "pack" /\ GetsNoIndex(x))
@@ -1071,5 +1080,5 @@
   /\ plan' = [plan EXCEPT ![p].seen = [files |-> {Name(x) : x \in {y \in files : Takes(p, y)}},
                                        locks |-> IF IsSure(p) THEN {x.ref : x \in reflocks} ELSE {},
-                                       none |-> {},
+                                       none |-> IF IsSure(p) THEN {x.of : x \in {y \in broken : IsEmpty(y)}} ELSE {},
                                        walks |-> ReachedWith({x \in temps : x.by = Newer}) \cup w.mine \subseteq Reads]]
   /\ Goto(p, "remove")
@@ -1111,9 +1120,11 @@
         \* The one Git that can be at work without the lock is the `index-pack` of a `git fetch` that was killed alone (D51).
         /\ robbed' = robbed \cup {x \in taken : x.from \in Programs /\ job[x.from].does # "index"}
+  /\ LET names == plan[p].seen.none
+     IN broken' = {x \in broken : x.of \notin names} /\ single' = single \ names
   /\ plan' = [plan EXCEPT ![p].seen = NoneSeen]
-  /\ Goto(p, IF IsRepairing(p) /\ Clears(p) /\ HasNothing THEN "files" ELSE Cleaned(p))
-  /\ UNCHANGED <<job, reader, run, said, locks, refs, single, broken, events, others, mistaken>>
+  /\ Goto(p, IF IsRepairing(p) /\ Clears(p) /\ (\E x \in broken' : IsNothing(x)) THEN "files" ELSE Cleaned(p))
+  /\ UNCHANGED <<job, reader, run, said, locks, refs, events, others, mistaken>>
 
-\* The files that have the name of a single object and are none (proposed for D96, point 7). Git says which they are: shown the
+\* The files that have the name of a single object and are none (D96, point 7). Git says which they are: shown the
 \* single files alone, it calls them missing. Such a file goes when there is nothing in it, when the store by itself has its
 \* object whole in a pack, or when no ref needs that object. Any other stays: it is all that there is of what a ref needs, and
@@ -1125,5 +1136,5 @@
   /\ MustAsk(p) /\ Runs(p)
   /\ \E answers \in IF Held \subseteq There THEN {TRUE} ELSE BOOLEAN :
-       LET Goes(x) == IsNothing(x) /\ (x.is = "empty" \/ x.of \in There \/ (answers /\ x.of \notin Held))
+       LET Goes(x) == IsNothing(x) /\ (IsEmpty(x) \/ x.of \in There \/ (answers /\ x.of \notin Held))
        IN plan' = [plan EXCEPT ![p].seen.none = {x.of : x \in {y \in broken : Goes(y)}}]
   /\ Goto(p, "clear")
@@ -1351,4 +1362,21 @@
               [] OTHER                      -> "nothing"
 
+\* How it packs. "all": what the refs reach goes into one new pack, and of each object Git reads the copy that is whole, single
+\* or in a pack. In the other forms it goes by names, and does not see whether that copy is whole (all tried with both Gits).
+\*   "usual"  `git gc` as it comes. A pack that has a `.keep` stays as it is, and what it has is left out of the new one.
+\*   "big"    The same for each pack over the `gc.bigPackThreshold` that a person can have in a configuration of their own.
+\*   "auto"   `git gc --auto` when there are too many single objects: every pack stays, and only the single objects that none
+\*            of them has go into the new one. Git starts one by itself after a `git fetch` that a person types.
+\* At its end each of them deletes every single object that any pack has, by name again (`GcDropsIndexes`): where the copy in
+\* the pack is the damaged one, that was the last whole copy. "Each `git gc` of gitregister has `repack.packKeptObjects=true` on
+\* its command line", and a drain packs everything too, and not with `--auto`: it "sees for itself whether that is due" (D96,
+\* point 9). A person's one reads the store's `config`, which has that key as well, `gc.bigPackThreshold=0` (point 10) and
+\* `gc.auto=0` (proposed).
+Forms(p)   == IF p # "person" \/ guarded THEN {"all"} ELSE {"usual", "big", "auto"}
+Stay(form) == CASE form = "auto" -> packs                              \* the packs that it leaves as they are
+                [] form = "big"  -> Kept \cup {x \in packs : ~Rest(x)}
+                [] OTHER         -> Kept
+LeftOut(form) == IF form = "all" THEN {} ELSE NamesIn(Stay(form))      \* what it does not pack, because one of these has it
+
 \* The store has a `gc.pid` that Git still respects.
 MustProbe == /\ \E x \in files : x.what = "gc.pid" /\ ~x.old
@@ -1364,5 +1392,6 @@
         /\ UNCHANGED <<job, files>>
      \/ /\ \A x \in files : x.what # "gc.pid.lock" /\ (x.what = "gc.pid" => x.by = Gone)
-        /\ job' = [job EXCEPT ![p] = [NoJob EXCEPT !.does = "gc", !.at = "locked", !.drops = Drops(p)]]
+        /\ \E form \in Forms(p) :
+             job' = [job EXCEPT ![p] = [NoJob EXCEPT !.does = "gc", !.at = "locked", !.drops = Drops(p), !.form = form]]
         /\ files' = files \cup {File("gc.pid.lock", {}, p)}
         /\ Goto(p, "packing") /\ UNCHANGED <<run, said>>
@@ -1375,5 +1404,5 @@
 CannotHelp == \E x \in Reached \ Reads : x \notin {y.of : y \in {z \in broken : ~IsNothing(z)}}
 SkipGc(p) ==
-  /\ pc[p] \in {"pack", "pack now"} /\ ~MustAsk(p) /\ Runs(p)
+  /\ pc[p] \in {"pack", "pack now"} /\ (p = "drain" \/ ~MustAsk(p)) /\ Runs(p)
   /\ (IsRepairing(p) => ~HasWork \/ ~MayPack \/ CannotHelp) /\ (TakesObjects(p) => ~MayPack)
   /\ IF IsAlone(p) THEN Fail(p)
@@ -1411,18 +1440,19 @@
 
 \* Where a ref names what has no whole copy, whoever made that ref, it stops here and drops nothing (`GcFails`; tried with both
-\* Gits). It reads the copy that is whole, wherever that lies (tried; what Git leaves out by name beside a `.keep`, and in the
-\* `--auto` of a drain, is not here: header, "Not exact here"). It lists the packs that are there: Git 2.34 also those without
-\* an index, which it will delete with the others; a newer one does not see them (tried with both). Then it writes a pack of
-\* all that the refs reach and one of the rest, and their indexes, all under temporary names. (Git 2.34 leaves the rest as
-\* single objects: there as well, and so in one world, `w.loosens`.) What the world calls `unreached` is older than two weeks.
+\* Gits). It lists the packs that are there: Git 2.34 also those without an index, which it will delete with the others; a newer
+\* one does not see them (tried with both). Then it writes a pack of all that the refs reach and one of the rest, and their
+\* indexes, all under temporary names (`Forms`). (Git 2.34 leaves the rest as single objects: there as well, and so in one
+\* world, `w.loosens`. So does the form "auto".) What the world calls `unreached` is older than two weeks.
 GcWrites(p) ==
   /\ IsAt(p, "list") /\ Held \subseteq There
   /\ \E listed \in {packs, packs \cup {x.of : x \in {y \in files : y.what = "pack"}}} :
-       LET stays == (There \ UNION Kept) \ (CASE job[p].drops = "old" -> w.unreached \ Held
-                                               [] job[p].drops = "all" -> There \ Held
-                                               [] OTHER                -> {})
+       LET form  == job[p].form
+           stays == (There \ LeftOut(form)) \ (CASE job[p].drops = "old" -> w.unreached \ Held
+                                                 [] job[p].drops = "all" -> There \ Held
+                                                 [] OTHER                -> {})
            other == stays \ Held
-       IN /\ job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "written", !.old = listed \ Kept,
-                       !.new = {stays \cap Held} \cup (IF other = {} \/ w.loosens THEN {} ELSE {other \cup {Times}})]]
+           spare == IF other = {} \/ w.loosens \/ form = "auto" THEN {} ELSE {other \cup {Times}}
+       IN /\ job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "written", !.old = listed \ Stay(form),
+                                                 !.new = ({stays \cap Held} \ {{}}) \cup spare]]
           /\ single' = IF w.loosens THEN single \cup (other \ {x.of : x \in broken}) ELSE single
           /\ files' = files \cup {File("unfinished", stays \cap OfOther, p)}
@@ -1449,15 +1479,15 @@
 \* It deletes the packs that it found at the beginning, but for one with the name of a new one. 2.56.1 deletes of each the index
 \* first, as here; 2.34.8 the pack first, and an index without its pack harms nothing (tried). It does not look whether its own
-\* packs can be read (tried with both Gits: the store is lost). A single object goes when it is in a pack that can be read, and
-\* a damaged one too: it goes by its name, and the pack was made a moment ago from what is whole. What is dropped because it is
-\* old goes in every form that it has (tried).
+\* packs can be read (tried with both Gits: the store is lost). A single object goes when any pack with an index has its name,
+\* also one that stays, and whatever the two copies are like (tried). What is dropped because it is old goes in every form that
+\* it has (tried).
 GcDropsIndexes(p) ==
   /\ IsAt(p, "indexed")
-  /\ LET gone == (job[p].old \ job[p].new) \cap packs
+  /\ LET gone  == (job[p].old \ job[p].new) \cap packs
+         names == NamesIn(packs \ gone)
      IN /\ packs' = packs \ gone
         /\ files' = files \cup {File("pack", x, p) : x \in gone}
-        /\ single' = single \ UNION (job[p].new \cap packs)
-        /\ broken' = {x \in broken : /\ x.of \notin UNION (job[p].new \cap packs)
-                                     /\ job[p].drops = "old" => x.of \notin w.unreached \ Held}
+        /\ single' = single \ names
+        /\ broken' = {x \in broken : x.of \notin names /\ (job[p].drops = "old" => x.of \notin w.unreached \ Held)}
   /\ job' = [job EXCEPT ![p].at = "dropping"]
   /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, temps, reflocks, events, others, ghosts>>
@@ -1617,20 +1647,26 @@
   /\ pc[p] = "fetch" /\ Runs(p)
   /\ IF ~w.locks /\ reflocks # {}
-       THEN Fail(p) /\ UNCHANGED <<job, files>>
+       THEN Fail(p) /\ UNCHANGED <<job, files, broken>>
        ELSE /\ job' = [job EXCEPT ![p] = Job("fetch", "", {})]
             /\ files' = files \cup {File("unfinished", {}, p)}
+            \* It has not looked for leftovers yet. With the lock nobody else makes or takes such a file, so this is one step.
+            /\ broken' = IF w.locks THEN {x \in broken : ~IsEmpty(x)} ELSE broken
             /\ Goto(p, "fetching") /\ UNCHANGED <<run, said>>
   /\ reader' = reader \ {p}
-  /\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>
+  /\ UNCHANGED <<plan, locks, refs, single, packs, temps, reflocks, events, others, ghosts>>
 
 \* "The objects go to the store and no ref is written." Of an `index-pack` that goes on alone nobody hears, and the `.keep` of
 \* its pack stays, because the `git fetch` that would have removed it is gone. What `transcript --fetch` has brought and the
 \* checks refuse it removes at once with locks, as a purge does. Without them it says that it stays, and ends (5.5).
+\* `index-pack` compares each object with the copy that the store has. Where that one is damaged, and no pack has it whole, it
+\* stops, and leaves its unfinished pack (tried with both Gits).
+Brings(p) == IF p = "sync" THEN OfLedger(OfRemote) ELSE OfOther
 FetchEnds(p) ==
   /\ job[p].does \in {"fetch", "index"}
-  /\ IF Mine(files, p) # {}
-       THEN /\ LET brings == IF p = "sync" THEN OfLedger(OfRemote) ELSE OfOther
-               IN IF job[p].does = "index" THEN packs' = packs \cup {brings \cup {Keep}} /\ UNCHANGED single
-                                           ELSE single' = single \cup (brings \ There) /\ UNCHANGED packs
+  /\ LET stops == \E x \in broken : x.of \in Brings(p) \ There
+     IN IF Mine(files, p) # {} /\ ~stops
+       THEN /\ IF job[p].does = "index" THEN packs' = packs \cup {Brings(p) \cup {Keep}} /\ UNCHANGED single
+                                         ELSE single' = single \cup (Brings(p) \ There) /\ UNCHANGED packs
+            /\ files' = Not(files, p)
             /\ IF job[p].does = "index" \/ ~IsAlive(p) THEN UNCHANGED <<pc, said>>
                ELSE IF ~(Fetches(p) /\ w.refused) THEN Goto(p, IF p = "sync" THEN "read" ELSE "move") /\ UNCHANGED said
@@ -1638,8 +1674,7 @@
                ELSE Goto(p, "free") /\ said' = [said EXCEPT ![p] = "something remains"]
             /\ UNCHANGED run
-       ELSE \* Its unfinished pack was removed: Git fails.
+       ELSE \* Git fails, there or because its unfinished pack was removed.
             /\ IF job[p].does = "fetch" /\ IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
-            /\ UNCHANGED <<single, packs>>
-  /\ files' = Not(files, p)
+            /\ files' = Left(files, p) /\ UNCHANGED <<single, packs>>
   /\ job' = [job EXCEPT ![p] = NoJob]
   /\ plan' = [plan EXCEPT ![p] = IF ~IsAlive(p) THEN NoPlan ELSE IF Fetches(p) /\ w.refused THEN [@ EXCEPT !.adds = {}] ELSE @]
@@ -1833,5 +1868,5 @@
   /\ pc \in [Programs -> Steps]
   /\ \A p \in Programs : job[p].does \in {"none", "import", "move", "gc", "fetch", "index"}
-                         /\ job[p].drops \in {"nothing", "old", "all"}
+                         /\ job[p].drops \in {"nothing", "old", "all"} /\ job[p].form \in {"all", "usual", "big", "auto"}
   /\ reader \subseteq Programs
   /\ run.part \in 0..3 /\ run.word \in {"no", "yes", "was"} /\ run.bad \in BOOLEAN
@@ -1881,4 +1916,10 @@
   /\ said["link"] = "busy" => ~IsRecorded("l")
 
+\* 2. With the lock a command does not fail for something that a killed writer or a power cut left there, but where a file with
+\* something in it is damaged. (A Git of a person in the store can take an unfinished file from it.)
+ACommandFailsForAReason ==
+  w.locks /\ (\E p \in Commands : said[p] = "failed") =>
+    kills # w.kills \/ "person" \in w.cast \/ \E x \in w.broken : ~IsEmpty(x)
+
 \* 3. A hook's next step is there to be taken in every state of the world (REQ-CAPTURE-008, REQ-NFR-004).
 AHookNeverWaits == pc["hook"] \in {"begin", "queued"} => ENABLED HookStep
@@ -1919,10 +1960,12 @@
 \* 5. "A `gc` which was killed between its two names is healed without a person" (5.1): when a drain is about to pack and no
 \* other Git is at work, nothing keeps it from it but what only the word of a person removes, and for 12 hours the `gc.pid` of a
-\* `gc` that was killed and left such a pack (`AGcCanBeAtWork`).
+\* `gc` that was killed and left such a pack (`AGcCanBeAtWork`). And where all that the refs need has a whole copy, no file that
+\* is no object stops the `gc` that it has begun: it would stop there each time that the store is due (D96, point 9).
 ADrainCanPack ==
-  /\ pc["drain"] = "pack" /\ \A q \in Cast \ {"drain"} : ~IsAtWork(q)
-  /\ \A x \in files : ~OnlyTheWordRemoves(x) /\ (x.what = "pack" => GetsIndex("drain", x, broken))
-  /\ MayPack \/ ~AGcCanBeAtWork
-  => ENABLED (GiveIndexes \/ (StartGc("drain") /\ job' # job))
+  /\ /\ pc["drain"] = "pack" /\ \A q \in Cast \ {"drain"} : ~IsAtWork(q)
+     /\ \A x \in files : ~OnlyTheWordRemoves(x) /\ (x.what = "pack" => GetsIndex("drain", x, broken))
+     /\ MayPack \/ ~AGcCanBeAtWork
+     => ENABLED (GiveIndexes \/ AsksFiles("drain") \/ (StartGc("drain") /\ job' # job))
+  /\ IsAt("drain", "list") /\ Held \subseteq There => ~IsBeside("drain")
 
 \* 2. Objects, then refs, then state (5.1): so a state file never says more than the store has.
@@ -1946,5 +1989,5 @@
 \* two runs with nobody else at work writes nothing. (Its second part is a drain, for the events that wait. Where others can be
 \* at work, it can have planned to complete what one of them has completed since. The old values stop that write, so it is not
-\* counted here: `PlanHolds`.)
+\* counted here: `PlanHolds`. And `repair --nothing-running` without locks takes every `.keep` file away.)
 IsQuietAround(p) == \A q \in Cast \ {p} : ~IsAtWork(q)
 PlanHolds(p) == plan[p].ledger = refs.ledger /\ plan[p].session = refs.session /\ plan[p].remote = refs.remote
@@ -1952,5 +1995,5 @@
   [][(/\ pc'["repair"] # pc["repair"] /\ ~IsAtWork("repair") /\ run.part # 2 /\ aside = {}
       /\ IsMended /\ IsPacked /\ ~here /\ IsQuietAround("repair") /\ Mine(reflocks, "repair") = {}
-      /\ (run.part = 0 => ~HasUnreached)
+      /\ (run.part = 0 => ~HasUnreached /\ Kept = {})
       /\ (pc["repair"] \in {"make", "move"} => PlanHolds("repair")))
      => UNCHANGED <<store, rest, guarded, events, job>>]_vars
@@ -2027,8 +2070,9 @@
 \* --fetch`, and the clone knows the entry of the session and has not its content. refused: the checks refuse what it brings.
 \* ahead: see `OfRemote`. full, lost: the damage that D90 is about. broken, rotten: the damaged copies of single objects and in
-\* the pack (D96). half: the captures that have no entry yet, because their writer was killed between its two transactions.
-\* nowhere: the objects that have no whole copy from the beginning. loosens: every `git gc` leaves what nothing
-\* reaches as single objects, as Git 2.34 does. mine: what a ref names that is not gitregister's, or `HEAD`. unseen: a `git gc`
-\* whose command was killed before is still at work, and what it drops.
+\* the pack (D96). kept: these last are in a pack of their own, and it has a `.keep`. half: the captures that have no entry
+\* yet, because their writer was killed between its two transactions. nowhere: the objects that have no whole copy from the
+\* beginning. loosens: every `git gc` leaves what nothing reaches as single objects, as Git 2.34 does. mine: what a ref names
+\* that is not gitregister's, or `HEAD`. unseen: a `git gc` whose command was killed before is still at work, and what it
+\* drops.
 
 World(cast) == [cast |-> cast, locks |-> TRUE, slept |-> FALSE, kills |-> 0, older |-> {}, aside |-> {}, temps |-> {},
@@ -2036,5 +2080,6 @@
                 signs |-> FALSE, endless |-> FALSE, stopped |-> {}, later |-> {}, alone |-> FALSE, other |-> {}, here |-> FALSE,
                 same |-> FALSE, fetches |-> FALSE, refused |-> FALSE, ahead |-> FALSE, full |-> FALSE, lost |-> FALSE,
-                half |-> {}, broken |-> {}, rotten |-> {}, nowhere |-> {}, loosens |-> FALSE, mine |-> {}, unseen |-> ""]
+                half |-> {}, broken |-> {}, rotten |-> {}, kept |-> FALSE, nowhere |-> {}, loosens |-> FALSE, mine |-> {},
+                unseen |-> ""]
 
 Crashes   == [World({"hook", "drain", "import", "repair"}) EXCEPT !.kills = 1, !.copies = TRUE]
@@ -2187,11 +2232,32 @@
 LostEmpty   == [LostCopy EXCEPT !.broken = Damaged(Before, "empty")]
 LostBytes   == [LostCopy EXCEPT !.broken = Damaged(Before, "nothing")]
-\* `repair` writes a commit of the ledger again, of which a part is an empty file: it wrote it before, and the power went.
-EmptyHalf   == [RepairAlone EXCEPT !.half = {"i"}, !.broken = Damaged({[of |-> "ledger", set |-> {"i"}]}, "empty")]
+\* `repair` writes a commit of the ledger again, of which a part is a file of zeros: it wrote it before, and the power went.
+ZerosHalf   == [RepairAlone EXCEPT !.half = {"i"}, !.broken = Damaged({[of |-> "ledger", set |-> {"i"}]}, "nothing")]
 LostRotten  == [RottenPack EXCEPT !.lost = TRUE, !.nowhere = OfSession({}), !.files = {File("gc.pid", {}, Gone)}]
 NoLocksDamage == {[x EXCEPT !.locks = FALSE] : x \in {EmptyCopy, CutCopy, RottenPack}}
 \* The `git gc` of a drain beside such files, and that of a person who has the older Git.
-DrainDamaged  == [World({"hook", "drain", "repair"}) EXCEPT !.broken = Damaged(Before, "nothing")]
+DrainDamaged  == [World({"hook", "drain", "repair"}) EXCEPT !.broken = Damaged(OfSession({}) \cup Before, "nothing")]
 OlderGit      == [World({"import", "person", "repair"}) EXCEPT !.unreached = Before, !.loosens = TRUE]
+\* What a `git gc` that goes by names would lose (`Forms`): a single object is whole, and the copy in a pack is not. A drain
+\* packs beside it. Or that pack has a `.keep`, and a `sync` fetches, a purge takes objects away, or a person packs.
+Rotten(cast) == [World(cast) EXCEPT !.kills = 1, !.packed = FALSE, !.rotten = OfSession({})]
+RottenDrain  == Rotten({"hook", "drain", "repair"})
+RottenKept(cast) == [Rotten(cast) EXCEPT !.kept = TRUE]
+RottenSync   == RottenKept({"sync", "repair"})
+RottenPurge  == [RottenKept({"purge", "repair"}) EXCEPT !.other = OfOther]
+RottenPerson == RottenKept({"person", "repair"})
+RottenWorlds == {RottenDrain, RottenSync, RottenPurge, RottenPerson}
+\* An empty file has the name of what is written next: by an `import`, by a hook's drain, by that of `repair`, by `repair`
+\* itself, by a purge, by a `git fetch`, and by `repair --nothing-running` without locks (D96, point 10).
+Empty(x, S)  == [x EXCEPT !.kills = 1, !.broken = Damaged(S, "empty")]
+LedgerOf(x)  == {[of |-> "ledger", set |-> x]}
+EmptyImport  == Empty(World({"import", "repair"}), OfSession({"i"}))
+EmptyDrain   == Empty(World({"hook", "drain", "repair"}), OfSession({"e"}))
+EmptyAside   == Empty([RepairAlone EXCEPT !.aside = {"a"}], OfSession({"a"}))
+EmptyHalf    == Empty([RepairAlone EXCEPT !.half = {"i"}], LedgerOf({"i"}))
+EmptyPurge   == Empty(Removal({"purge", "repair"}), LedgerOf({"p", "t"}))
+EmptySync    == Empty(World({"sync", "repair"}), LedgerOf({"r"}))
+EmptyWord    == Empty(Word({}, {}), LedgerOf({"p", "t"}))
+EmptyWorlds  == {EmptyImport, EmptyDrain, EmptyAside, EmptyHalf, EmptyPurge, EmptySync, EmptyWord}
 \* A removal beside such a file, and one of the purged session is cut: the purge, `transcript --fetch`, the person's word. In
 \* `PurgeNeedsRepair` the pack has lost its index, and beside a damaged copy only `repair` can give it one (D96, point 6).
@@ -2207,5 +2273,6 @@
 NothingWhole  == {LostCopy, LostEmpty, LostBytes, LostRotten} \cup PurgeRuined
 DamagedWorlds == {EmptyCopy, CutCopy, RottenPack, CutImport, DrainDamaged, OlderGit, PurgeDamaged, RefusedDamaged,
-                  WordDamaged, DamagedBytes, EmptyHalf} \cup PurgeNeedsRepair \cup NoLocksDamage \cup NothingWhole
+                  WordDamaged, DamagedBytes, ZerosHalf} \cup PurgeNeedsRepair \cup NoLocksDamage \cup NothingWhole
+                 \cup RottenWorlds \cup EmptyWorlds
 
 SmallRemovals == {PurgeImport, PurgeSame, PurgeFetch, PurgeRefused, PersonRefused, PurgeLeft, PurgeLost, NoLocksSame,
~~~
