PACKET: M3-19-lock-turn
STATUS: done
REQS: REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004, REQ-STORE-007

A command now gets its turn: over all strict end-to-end rounds, 960 commands ran against a loop of commits and none was refused the lock. The gate and the full end-to-end package pass.

## What changed

- **A waiting command is seen** (`crates/cli/src/place.rs`). A command that finds `lock` busy takes the system's lock on the empty file `register/lock.wait`. It gives that back when it has `lock`, gives up, or ends in any other way.
- **`drain` gives way** (`crates/cli/src/drain.rs`). Every `drain` command, typed or started by a hook, does not ask for `lock` while somebody has `lock.wait`. It looks again after each round and gives `lock` back if somebody waits. It then does not pack either; the next drain that writes can.
- **What it left is not stranded.** A drain that gave way starts over: it looks at the queue, waits for its turn, and does the rest. Its wait is the one it has always had: 200 requests, 50 ms apart, about 10 seconds. If it gets no turn in that time it ends, and the next drain does the rest.
- **A command's own drain ends** (`drain.rs`, `drain/queue.rs`). The drain before an answer does what the queue had at its first look, however many rounds that takes. It starts no round for later events. One that comes in time for a round that happens anyway is done with it. If later events are left, the answer has the existing line on standard error and `queueNotRead`.
- `drain::Packing` is now `drain::Purpose` (`Queue` or `Answer`), because it decides more than packing.
- `tests/e2e/tests/commit_during_uninstall.rs`: the repeat and its count are gone. A refusal fails the test.

**Why an exclusive lock and not a shared one:** the host has only the exclusive one. A command that does not get `lock.wait` tries again with its next request for `lock`, 50 ms later, inside the same 10 seconds. So nobody waits for the signal, and a drain's short look cannot stop a command from giving it.

**What a typed `drain` prints when it leaves events:** nothing, with status 0, as before.

## Evidence

**Gate and end-to-end:** `scripts/gate fast`: RESULT: PASS. Full e2e package: 239 passed, 0 failed (load 45 to 27). Both on the final code of M3-19 and of Round 2 of M3-17 together.

**The two end-to-end tests, strict:** two sets of 60 runs of each command with each Git. Set 1 is before Round 2 of M3-17, set 2 is the final code.

| Command | Runs per set, both Gits | Refused, set 1 and 2 | Runs with a commit in Git's own window |
|---|---|---|---|
| `uninstall` | 120 | 0, 0 | 1, 0 |
| `uninstall --delete-data` | 120 | 0, 0 | 1, 1 |
| `init --hooks config` (two cases) | 240 | 0, 0 | 2, 1 |

Load at the starts: 25 to 40 (set 1), 26 to 31 (set 2). Before the cure, 18 of 313 lock requests of this test were refused (load 24 to 64).

**A control on the same day**, with my own loop (moves that start at a random moment under commits, Git 2.56.1): the program without the cure was refused in 15 of 45 moves (load 57 to 38), the final one in 0 of 45 (load 38).

**Tests that do not depend on load** (`crates/cli/tests/cli/drain/turns.rs`; an event is added in each round, 30 in all):

| What is shown | Result |
|---|---|
| A command begins to wait in round 3 | The drain gives `lock` back after round 3, stays off while `lock` is free and the command waits, then does all the rest |
| The command never lets go | The drain ends after 199 pauses; its events stay |
| `sessions --json` during the stream | Answers after 1 round, says that events wait |
| The first look needs 2 rounds, an event comes in the second | 2 rounds, the late event stays |
| Two commands and a drain wait at once | Command, command, drain |

**Fail without the cure:** with "gives way" taken out, 3 tests fail; with the bound on a command's drain taken out, 2 fail. I wrote the code shortly before the tests, so this is the proof that they test it.

**Mutations:** 29 by hand on the changed lines. 26 are killed, some of them only after I added assertions. The other 3 were on a sum over the turns that nothing used; I removed that code.

**An idle drain start:** its counting tests pass unchanged (0 Git processes, 0 locks, 0 reads). `lock.wait` is looked at only after the drain has found work: once for each request for `lock`, and once after each round.

**`lock.wait` as a file:** tests hold that a look never creates it, that a deleted register stays deleted during a wait, and that a link or a directory of that name is not used: nothing is created or locked at a link's target outside the repository, and a lock held there keeps no drain away. `uninstall --delete-data` removes it with the rest.

**Changed expectations of existing tests:** four, all for the same reason. After a refusal the register was to be as before; now it is as before plus the empty file `lock.wait`, and nothing else.
- `import::a_busy_lock_is_waited_for_and_not_for_ever`
- `link::a_busy_store_is_waited_for`
- `repair::a_busy_register_is_left_alone`
- `install::serial::a_lock_that_cannot_be_had_ends_the_command`

Test helpers: `disturbed.rs` got `contends` (the lock's true answer) and does not count requests for `lock.wait`.

### The cause, from the first round of this packet

**How:** `commit_during_uninstall.rs` ran against a build that wrote each request for `lock`, each release and each round of a drain to a scratch file. Two sets: four rounds with the lock calls only, two rounds with the drain's rounds as well. macOS, load 24 to 64 at the starts that I saw.

| | Set 1 | Set 2 |
|---|---|---|
| Commands that asked for the lock | 313 | 167 |
| Refused after their wait | 18 | 8 |
| Waited more than 1 s | 62 | 25 |
| Longest hold by one drain | 27.3 s | 24.4 s |
| Median hold by a drain | 0.13 s | 0.04 s |

**Who held it in the 26 refused waits:**
- One drain alone: 14
- Two drains: 4
- 5 to 18 drains: 8. Here the drains do take turns, so that part of my reading is real, but it is the smaller part.

**The order of events in one refused wait** (`uninstall`, second set):
1. A drain takes the lock 9.2 s before `uninstall` first asks.
2. It does 51 rounds, with 1 event in most of them and 2 at most, about 0.43 s each and 0.67 s at the longest. No Git call hangs.
3. After each round it looks at the queue, finds the event of a newer commit, and starts again (`rounds` in `crates/cli/src/drain.rs`).
4. `uninstall` asks 200 times and gives up. The drain ends after 21.5 s.

The other three long holds of that set have the same shape: 56, 60 and 62 rounds in 23.0 to 24.4 s. It did not pack in any of them.

**Both Gits:** at least 6 of the 18 refusals of the first set were in repositories whose commits were made by Git 2.56.1. My earlier sentence that all slow runs were with 2.34.8 was true of the runs I had looked at, and is not true in general.

**Not reproduced without the end-to-end test:** my own loop had no wait over 0.28 s in 192 runs (load 33 to 38). I did not find out why. The test for acceptance 2 will not depend on load: a stand-in adds an event during each round.

## Not done / known gaps

- **One long round** still holds the lock until it ends, and a command can then be refused after 10 seconds.
- **A typed `drain`** goes on for as long as commits come, as you decided.
- **A long first look of a reader:** if a command's own drain holds the lock for more than 10 seconds, the drain of a hook that came meanwhile has given up, and its event waits for the next hook or command. The answer says that events wait. Before, the reader would have done that event too.
- **Tries:** a drain that gave way counts as a new drain. An event that fails can use up its three tries sooner when commands wait often.
- **A look can mislead:** two drains that ask at the same instant can each take the other for a command. Then one gives way for 50 ms and goes on.
- Linux was not run for this packet.

## Needs a decision

1. **Sentences for ARCHITECTURE 5.1:**

> A command that finds `lock` busy, every command but `drain`, takes a lock of the operating system on the empty file `register/lock.wait` and keeps it until it has `lock` or gives up. If another one has it, the command tries again with its next request for `lock`. The system frees it when the command dies, so there is no age and no process number to check. The command `drain`, typed or started by a hook, never takes it. It looks whether somebody has it before each request for `lock` and after each round. While somebody does, it does not ask for `lock`; after a round it gives `lock` back, does not pack, and begins again with the same bounded wait of 10 seconds, so that what it left does not depend on another commit. The drain that another command runs before its answer does not give way. It does what the queue had at its first look and starts no round for what came later; if such events are left, the answer says so (`queueNotRead`). Open: a single round that is itself long is still waited for, up to the 10 seconds, and a typed `drain` goes on while events come.

2. **Sentence for ARCHITECTURE 7.2**, after the row about the register's own names:

> `lock.wait` differs: a link there, or anything else that is no regular file, is not used and is not refused. The waiting command then gives no signal and creates nothing, and a drain's look does not follow it.

3. **Proposal, not built:** a command that waits says nothing for up to 10 seconds. A line after one second would need a requirement.

## Out-of-scope observations

- `doctor` could name a link at `lock.wait` cheaply: one more look at a file's metadata, beside the ones it does for the other names.
- I was wrong in the first report about `crates/cli/src/repair/leftovers.rs`. It has no list of the register's files and is unchanged. The list is `OWN_NAMES` in `crates/host/src/host.rs`, also unchanged.

## Round 3

The four items for this packet are built. A stopped command no longer keeps the drains away, and a drain that gives way tries a failing event once.

### What changed

1. **A stopped waiter** (`crates/cli/src/place.rs`). The last of a drain's 200 requests asks for `lock` whatever the sign says. The requests before it still do not ask while somebody waits.
2. **One drain, one try** (`crates/cli/src/drain.rs`, `crates/core/src/drain/`). `drain()` keeps what failed over its turns.
   - Carried: the events that failed, with their session, commit or rewrite, so that nothing is decided without them; and which snapshots were news already.
   - Not carried: what only waited or was held by a pause. Another command can have changed that, so the next turn looks at it as a new drain does.
   - Dropped: a failed event that is not in the queue any more when the next turn has the lock. Another command did it or set it aside, so it holds nothing up.
   - The pure part is `Carried::for_next_turn`. `has_unread_state` became the set of events that it is about.
3. **Comments in `drain.rs`** say what is true now: the drain of a hook waits and gives up after a while, so what comes late is done by it or by the next drain.
4. **An idle start does not look at `lock.wait`:** held in the shared test helper `drain_with` for every drain that asks for no lock, and by number in two tests of the idle start.

### Evidence

| Test (`crates/cli/tests/cli/drain/turns.rs`) | What it holds |
|---|---|
| `a_command_that_is_stopped_does_not_keep_the_drains_away` | Sign held all the time, `lock` free: all 30 events done, one request for `lock` and 199 pauses for each round |
| `a_drain_that_is_kept_away_ends` | Sign held and `lock` busy, from the start or from round 2: gives up after 199 pauses, the events stay, the next drain does them |
| `what_failed_is_tried_once_in_a_drain_that_gives_way` | The auditor's case with 0, 1, 2 and 4 waiters: one try, event still queued; the next drain counts 2, the third sets it aside |
| `what_another_command_did_between_two_turns_counts` | The transcript comes and another command does the event in between: the later commit gets its link |

- **Gate and end-to-end**, on the final code of both packets: `scripts/gate fast` PASS (load 7 to 26); the whole e2e package 294 passed, 0 failed (load 26 to 20), with `commit_during_uninstall` strict.
- **Core tests:** a failed session, unreadable state, commit and rewrite each hold up what depends on them in the next turn, and are not tried again. A commit kept because Git was at work is looked at again.
- **A property over random queues** (3,000 cases in the suite): a drain in turns records the same snapshots as one that keeps the lock, misses no link, and counts no event twice. I also ran it once with 200,000 cases and unlimited room in a round: no failure.
- **It found a fault in my first version:** without the news already told, a drain in turns could go on for ever. That is why they are carried.
- **Mutations by hand:** 17 on the core lines and 11 on the command's lines. Two lived, each on a line that changed nothing that can be seen; I took both lines out again. The others are killed.

**Changed expectation:** `a_drain_that_is_kept_away_ends` had the lock free while the sign was held, and expected the drain to give up. That is the behaviour you decided against. It now has the lock busy.

### Not done / known gaps

- With a stopped waiter a drain does one round in about 10 seconds for as long as the sign stays. For the usual one round that is a delay of 10 seconds.
- An event that fails for the third time is set aside and holds nothing up in the next turn, as in the next drain.
- The line "Tries: a drain that gave way counts as a new drain" under "Not done / known gaps" above is no longer true.
- A stopped process (Ctrl-Z) was not tried with the real program; the tests hold the real system lock on the sign.

### Out-of-scope observation

**A drain can go on without end while it holds `lock`, also before this packet.** The property tests of the base show it when run with more cases (`every_event_is_accounted_for`, 20,000 cases, seed 16919). In the case that I looked at, session states could not be written, and commits needed more transcripts than one round has room for. Each round then reads the first transcript again and has no room for the next. The tests make the room as small as one file. In 200,000 cases with unlimited room it did not happen. I did not change it.
