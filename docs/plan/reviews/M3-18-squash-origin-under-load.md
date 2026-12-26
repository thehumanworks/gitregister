# M3-18-squash-origin-under-load: audit

Spec-auditor, 2026-12-26, on the scratch commit `db43658` over `7b83205` in a clone of its own. Verdict: **PASS**, no BLOCK, no MAJOR, 3 MINOR, one older observation.

## The cause, made to happen without load

The queue held back, the transcript changed by hand, one drain, then the whole file and `Stop`; both Gits.

| File at the late drain | Before: origins of the squash | After |
|---|---|---|
| whole | 2 of 2 | 2 of 2 |
| empty | **1 of 2** | 2 of 2 |
| a part of line 1 | **1 of 2** | 2 of 2 |
| Claude Code's two lines before a message | **1 of 2** | 2 of 2 |
| missing | 2 of 2 | 2 of 2 |

It is not only about squashes: a plain commit of the open session, looked at while the file is empty, had no link before and has one after.

## What was checked

- 24 kinds of file, each with the session open and ended. An ended session waits for none of them. The one day is kept (trial and a core test).
- Other sessions: a `tool-commit` link that rests on an output with the commit ID is recorded at once; one that rests on the words of the command alone waits until the silent session ends or a day is over, as it already does for a missing file.
- A drain start with nothing new costs nothing: 0 Git processes, 0 locks, 0 reads.
- 10 breaks of the auditor's own, all caught. 171 of 171 tests of `drain::`, `install::squashed` and `status::` pass at a load of about 60.
- The test helper `drains` (runs `drain` again when it took ten seconds or more) is not a weaker expectation: a drain that gives up early still fails the test, and a lock that is never free fails after 120 s.
- No new log word, key, output, format or dependency.

## Findings

1. MINOR: `is_only_begun` took in more than ARCHITECTURE 5.1 says: for Claude Code any file without a message (a Codex file, plain text, a binary file, 1,100 lines without a message, the first lines of another Claude session), for Codex any bytes without a newline. Effect: up to a day of waiting while the session is open; nothing lost. Decided: the rule is narrowed and 5.1 names what is not a begun transcript (round 2).
2. MINOR: a silent file costs one log line, one read and more Git (33 processes for 22) in each round that looks at the commit. Decided: no log line for a round that only looks again (round 2); the Git processes go to M7-5 item 41.
3. MINOR: the log and `status` show a begun file as `other-session`, which sends a user to a wrong file. Decided: the log word `begun` (round 2).
4. Older, the same before the change: a session that was captured before, whose last event is a start and whose file is now empty, makes every drain start work (21 Git processes, a lock, a read) for as long as a commit with its marker waits. M7-5 item 42.

## Not checked by the audit

`scripts/gate`, the end-to-end package, `cargo mutants`, Linux; the implementer's loops under load; a begun file of Antigravity or of a sub-agent; the change on top of M3-11, M3-14 and M3-16 (the acceptance run does that).
