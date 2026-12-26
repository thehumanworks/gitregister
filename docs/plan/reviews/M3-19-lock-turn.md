# Audit: M3-19-lock-turn

2026-12-26, read-only, by the auditor of M3-11, in `.work/accept-m319` `30e9d13` (dev with M3-9, plus M3-17 rounds 1-2 and M3-19; parent `63762c9`). M3-19's files only. macOS, Git 2.56.1 in the hand trials; the end-to-end test uses both Gits.

**ACCEPT. No BLOCK, no MAJOR, 4 MINOR, 2 notes.** No command was refused the lock in 288 strict end-to-end runs (three runs of `commit_during_uninstall`, load 40 to 67), nothing was lost in any trial, and no form of `lock.wait` held up a commit.

## Findings and what was decided

1. MINOR: a waiting command that is stopped (Ctrl-Z) keeps every drain away for as long as it is stopped (`place.rs`: a drain does not ask while `lock.wait` is held). Shown: three commits after a stopped `link`; their drains gave up after 11.3 s with `lock` free, 3 events stayed (`status` shows them, the next `sessions` worked them). Decided: the last request of a drain's bounded wait asks whatever the sign says (ARCHITECTURE 5.1); round 3.
2. MINOR: a failing event can be set aside within one drain after two waiting commands, because each turn starts with no memory of what failed (`drain.rs`). Shown with a missing transcript in 30 rounds: no waiter 1 try, one waiter 2 tries, two waiters `events/failed/`. Give-ways alone never set aside an event that did not fail. Decided: a drain that gave way is still one drain (5.1); round 3.
3. MINOR, specification: after a reader whose own drain holds `lock` for more than 10 s the hook's drain gives up and the reader does not take the late event (shown: 12.4 s, 1 event left, `status` showed it, the next `sessions` worked it). Written into 5.1; the comment at `drain.rs` ("leaves its event to whoever has it") is corrected in round 3.
4. MINOR: no test holds that an idle start does not look at `lock.wait` (a look added at the start of every turn passes 240 CLI and 35 unit tests). Round 3.

Notes: without locks `lock.wait` is never created and a look finds nobody (written into 5.1); a `lock.wait` that the user cannot open brings back the old behaviour without a word (M7-5 item 52).

## What was tried

- Give way after every round that left work, all `drain::` tests: 159 of 162 pass, the three others are no state errors. `decided`, waiting rewrites and rebases survive a give-way.
- No deadlock by reading (`lock.wait` is only ever tried without waiting, nobody who holds `lock` asks for it). A killed waiter: the next drain went on at once, 5 of 5. 40 drains at once ended in 3.9 to 5.0 s (parent 3.1 to 6.7 s). Without locks (simulated), 12 of 12 runs left nothing.
- `lock.wait` as a FIFO, an unreadable file, an empty and a full directory, a dangling link, links to a file, a FIFO and `/dev/zero`, a file with text: every commit status 0 with no output in at most 0.64 s, every drain ended, nothing created or locked behind a link, `uninstall --delete-data` removed everything; deletion while a `link` and a reader wait: 25 of 25 ended with no register.
- The reader's first look is fixed by names, up to 10,000. 40 commits each followed at once by `sessions --json`: nothing left, `queueNotRead` false each time.
- Cost, medians of 60: idle drain 22.6 ms (parent 22.4), `post-commit` hook 27.4 ms (parent 29.6).
- 18 hand breaks in `place.rs`, `drain.rs`, `queue.rs`: all caught but the idle look (finding 4). The four changed expectations allow exactly the one empty file `lock.wait`.
- Scope: nothing beyond `lock.wait`; `crates/host` unchanged; leaving it out of `OWN_NAMES` is right.

## Not verified by the audit

Linux; a real file system without locks; the old Git in the hand trials; the gate; the M3-17 files; a reader whose own drain really runs longer than 10 s; more than 10,000 events.
