# Audit: M4-5a, round 2 (`transcript --fetch`)

2026-12-27, the `spec-auditor` agent (read-only; saved by the architect as received). Copy: `.work/m45a`.

VERDICT: **FIX**. One finding, narrow. No BLOCK: I found no lost data.

The four faults of round 1 are closed and tested. What is left: with a remote that answers differently at each connection, content that nothing judged can still stay in the store. D93 point 1 and packet point 1 say that it is removed.

| Packet point | Met | Tested | Evidence |
|---|---|---|---|
| 1. Git brought another commit | In part, see finding 1 | Yes, for the cases that are met | Breaks A to E and G are red |
| 2. Git's words | Yes | Yes | Breaks K, L and M are red |
| 3. Endless listing | Yes | Yes | Break H is red |
| 4. No locks, no fetch | Yes | Yes, at both requests | Breaks I and J are red |
| 5. Tests of the models | Yes, for `steps.rs` | Yes | Break G is red there. I did not check the README rows |
| 6. Report | Not checked closely | n/a | n/a |

## Findings

**1. FIX: unjudged objects stay in the store in 15 of 256 schedules** (reproduced)
- **Where:** `crates/cli/src/transcript/bring.rs:193` and `:207`; `crates/host/src/transport/fetch.rs:102` and `:112`.
- **What I ran:** a remote that serves one of four commits at each of three connections, all 64 orders, from four states of the clone. The commits:
  - `old`
  - `new`
  - `bad`: falsified text
  - `child`: falsified text, with `new` as its parent
- **Result by starting state:**

| The clone has the old state | Schedules with leftovers |
|---|---|
| As a kept ref | 0 of 64 |
| As its own ref | 4 of 64 |
| Not at all | 4 of 64 |
| Only in the code repository, fetched by hand | 7 of 64 |

- **(a) The look sees `new`, the fetch gives `child`; the third connection does not matter.** Status is 0 and the right transcript is printed. `git fsck --unreachable --no-reflogs` names 5 objects, and the falsified text is in the store.
  - Cause: `new` came fresh as the parent, so the answer is `Whole` without another look, `was_here` is false, and nothing is removed.
  - This needs a session commit with a parent. In the plan code only ledger commits seem to have one (read, not tried), so it takes a foreign or hostile remote.
  - The report's known gaps name this only for a ledger.
- **(b) Only the code repository has `old`; the look sees `old`, the fetch gives `new`, `bad` or `child`, the look after it sees `old`.** The command says "has only an older state" with status 2. 6, 6 and 11 objects stay.
  - Cause: `still_here` asks the store alone.
  - The report names this gap. It needs refs fetched by hand and a ref that goes back.
- **What limits it:** in all 256 runs nothing false was printed or kept under a ref. The next removal, such as a purge, takes the objects.
- **Possible direction:** ask `Store::unreached()` after every fetch and remove when it names something. If you prefer to accept the gap, D93 has to say so, because its text now promises the removal.

**2. Hardening, not new: a removal beside a push ends `sync` with a false reason** (reproduced)
- **Where:** the message is at `crates/cli/src/sync/pushed.rs:316`.
- **What happens:** `sync beta` checks its ledger draft with `rev-list`. If a removal runs just before the next call, the push, the draft is gone. The command says "a push got no answer … The remote gave no answer" with status 2.
- **Not caused by this packet:** a `purge` at the same call (96) gives the same result, and it has a second such place (172). `--fetch` only makes removals more frequent.
- **Nothing was lost:** in all three cases the next `sync beta` ended with 0, the own session was on the remote, and `fsck` named nothing missing.
- `or_moved` does not catch it, because the result is not `NotTried`.

**3. For you to decide: a ledger's file name reaches the sentence and `error`** (reproduced)
- A remote's ledger with a file `EVILNAME-https:--x` gives "not a valid ledger: EVILNAME-https:--x: a ledger has no file at such a path" in `error` of `--json`.
- `fetch --json` does the same. These are not Git's words, but D93 point 2 says "the remote's name and gitregister's own word".
- I did not check whether a very long name is cut.

## The eight points

1. **Old faults: closed.** My old probes for faults 1 to 3 now behave. Those for fault 4 stop at their first step, because the command refuses with status 2. Each fault has a test that goes red without its fix.
2. **Attacks on point 1:** see finding 1. For a ledger's commit that is away and back, `fetch`, `sync` and `transcript --fetch` each end with 0, keep the right ledger, and leave 10 objects. That gap is stated in the report. No decision accepts it yet.
3. **Removal: one way only.** `bring.rs:310` calls `remove_unreferenced` under the lock it holds, as the purge does (`sync/leaving.rs:238`, `sync/taken.rs:169`).
   - This copy does not have D89's look for a gc at work. The function gets it when M4-4a lands, so check that after the rebase.
   - I ran a `--fetch` at every call where the other command did not hold the lock:

| Other command | Calls where a removal ran | Ended badly |
|---|---|---|
| `sync origin` | 62 | 0 |
| `sync --dry-run origin` | 69 | 0 |
| `fetch origin` | 32 | 0 |
| `sync beta` (sends) | 108 | 1 (finding 2) |

   - `drain` and `import` I only read: the `apply` calls I saw are given the lock. I did not run them beside a removal.
4. **Changed expectations: all follow from decided points.**
   - `dry.rs`: connection 4 is the extra look. The old expectations stand and one was added.
   - `answers.rs` and `unwritten.rs`: the question asked before the fetch, and the look after the last one.
   - `fetched.rs` and `world.rs`: Git's lines are counted apart, and gitregister's own must still be exactly one.
   - `a_scrubbed_snapshot_does_not_come_back`: emptying the store isolates the rule. With `is_scrubbed` alone removed, exactly this test is red.
5. **Git's words:** in my trials nothing of them reached standard output, the sentence or `error`.
   - Trials: a missing path, a dead address, two addresses with credentials, and a `remote:` line with a password. The password was stripped or the words held back.
   - Control characters come out as `\u{1b}`. No test in `said.rs` has one, but the type `Safe` forces the escaping.
   - `cut_words` cuts the whole text at 1024 bytes, not each line, so the total is bounded.
   - With several remotes the `Git:` lines do not name the remote (from reading; the report says so too).
6. **Files outside the lists: needed.** The two `show.rs` files only fill the new field `Answer.git`. `disturbed.rs` serves the test at the second lock request. `dry.rs` is under point 4.
7. **The implementer's notes on `sync`:**
   - *A moved session ref leaves objects:* **true.** Three schedules each ended with 0 and left 5 objects with the falsified text. Low severity, a hardening item.
   - *The endless tree ends a `sync`:* **not true for the tree of finding 3.** `sync` took about 3 s, ended with 0 and sent its own session to both remotes. The transcript is listed as "held back, not here". It leaves 26 objects and does not say that the remote's tree is invalid. I did not look for another way to `OutputTooLarge`.
8. **Fourteen breaks, all red, each file restored with the same SHA-256.**

| Break | Red tests |
|---|---|
| A: no look when the commit was here | 5 |
| B: a ref that is gone counts as whole | 1 (host only) |
| C: no look when filled from the code repository | 2 (host only) |
| D: no removal when the commit was here | 1 |
| E: no removal when the ref was replaced | 1 |
| F: no scrub rule | 1 |
| G: moved counts as refused | 4 |
| H: endless listing is this clone's fault | 1 |
| I: no lock question at the fetch | 1 |
| J: no lock question before the remotes | 1 |
| K: words not cut | 1 |
| L: words in the sentence | 2 |
| M: words replaced by their length | 2 |
| N: no tombstone question | 1 |

## Out of scope
Nothing found that the packet or D93 does not ask for. `scripts/remote` in the staged diff is the architect's, according to the report.

## What I ran
- **Unbroken code:** `sync::` and `fetch::` 143 passed; `register-host --test transport` 87 passed. The 61 `transcript::` tests passed in the runs of breaks B and C, which only the host tests catch.
- **Not run:** the gate, the whole suite, Linux, ssh or http remotes, and a removal in the middle of a running Git process (only between calls).
- **Probe files:** a test compiles only inside the crate, so three probe files and their `mod` lines were in the copy for a while. They are removed. The staged diff is byte for byte what it was, and nothing is unstaged or untracked.
- **Where they are:** `.work/_scratch/audit-m45a-r2/` has `probe.diff`, `audit_probe2.rs`, `audit_probe3.rs`, `breaks.py`, `breaks.txt` and the outputs.
- **Guard hook:** it refused nothing.
- **Processes:** none of my runs is still going. Four orphaned `git push` processes from test directories are still alive: 40053, 54806, 57049 and 66958, started today between 01:31 and 03:22. None of my files names their directories, so I could not tell whose they are and left them. A test may be leaving pushes behind.

## The architect's answers (2026-12-27)
Finding 1: DECISIONS D93 point 5 (what the fetch brought is compared with the look) closes both ways without a walk of the whole store; point 7 accepts extra objects in a pack. Finding 2: M7-5 item 115. Finding 3: D93 point 6, the name leaves the sentence and `error`. The ledger's commit and `sync`'s leftovers: M7-5 item 114. The four processes were leftovers of this project's test runs (`gitregister-test-*` directories under the dev shell's temporary directory); the architect stopped them by their IDs (M7-5 item 116).
