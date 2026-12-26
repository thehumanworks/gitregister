PACKET: M3-18-squash-origin-under-load
STATUS: done
REQS: REQ-LINEAGE-001, REQ-LINK-008, REQ-CAPTURE-008, REQ-CAPTURE-009

The product was wrong. A drain that looked at the transcript of an open session while the file was empty let the commit go without its session, for good. Now the commit waits, as it does for a transcript that is missing or stops before the commit.

The loop also showed a second, rarer failure with another cause. There the test was wrong, and it is corrected too.

## The order that lost the origin

1. The commits a, b and A (the amended a) and the pair a to A wait for the transcript of the open session. They were decided once, and nothing of the session was captured yet.
2. The agent squashes A and B to N. The drain that the hooks start comes late.
3. The test's `Stop` writes the transcript anew with `cat > file`, so for a moment the file is empty.
4. The late drain reads it just then. An empty file states no session, so the look gave "of no known format, or of another session" (one line `drain-capture other-session` in the log).
5. B and N are new in the queue and are decided in this round. The open session had no facts and counted as one that nobody waits for. B was settled without a link, and its event was gone.
6. The drain after `Stop` reads the whole file and links a and A. N gets A as its only origin.

**Why the product is wrong.** ARCHITECTURE 5.1 keeps a commit, one day at most, while a session that is open in its worktree "has a transcript that stops before the commit". An empty file does. The code already waited in the neighbouring cases: the file is missing or unreadable, a Codex thread is only begun, or the session was captured before.

It is not only a matter of the test. Claude Code writes lines before the first message that names the session (the first two of our fixture), and a drain can come then.

## What changed

- `crates/core/src/drain/look.rs`: new `Refused::Begun`, for a file that does not say yet of which session it is.
- `crates/core/src/drain/round/decision.rs`: an open session with such a file is waited for, like one that cannot be read.
- `crates/core/src/drain/round/candidates.rs`: a file found through a marker that is only begun counts as "not there yet", as before.
- `crates/core/src/drain/log.rs`, `commits.rs`: the word in the log stays `other-session`; one comment.
- `crates/cli/src/drain/look.rs`: `is_only_begun` decides it: no whole line yet, or for Claude Code no message yet. A compressed file and a file that names another session are refused as before, and hold up no commit.

The event of the session itself is settled at once with one line in the log, as before.

- `crates/cli/tests/cli/install/squashed.rs`: the helper `drains` replaces three plain calls of `drain` (next section), and one new test.
- `crates/core/tests/drain/world.rs`: the test shell gives `Begun` for a transcript without a whole line.

**The second failure (test wrong).** A `drain` that finds the lock busy for ten seconds ends, says nothing and leaves the queue to the holder. ARCHITECTURE 5.1 says so. The test read the queue right after such a drain. `drains` runs it again when it took ten seconds or more, because only then can it have given up. No expectation changed, in this test or any other.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`)
- e2e: `cargo test -p e2e` after `cargo build --workspace`: 234 passed, 0 failed. I added none there; the new test with real hooks is in `install/squashed.rs`.
- Loops of `a_commit_that_was_amended_before_a_squash_is_decided`. Each run does both Gits. Four at once, load about 25 to 68, most of it from other work:

| Loop | Runs | Failed |
|---|---|---|
| before, test unchanged | 200 | 3, each with one of two origins |
| before, with prints between the last hook and `Stop` | 170 | 38, each with one of two origins and one `other-session` line |
| product fixed, with the same prints | 200 | 0 |
| product fixed, test unchanged | 200 | 1, the second failure: all 9 events still queued after `drain` |
| product and test fixed | 240 | 0 |

  The last loop ran a build that also noted each drain that gave up. There was none.
- tests added:
  - `install::squashed::a_squash_keeps_its_origins_when_the_transcript_is_empty_for_a_moment`: the order above, with the queue held back, both Gits. No load and no sleeping.
  - `drain::waiting::a_commit_waits_for_a_transcript_that_is_only_begun`: Codex and Claude Code, with an empty file, a part of the first line, and the lines before the first message.
  - `drain::waiting::a_commit_does_not_wait_for_the_file_of_another_session`
  - core: `failures::a_commit_waits_for_a_transcript_that_is_only_begun`, `named::a_named_session_whose_file_is_only_begun_is_not_there_yet`, and one more row in `a_refused_transcript_settles_its_event`.
- red before the fix: the squash test (one of two origins) and both `..._that_is_only_begun` tests. `..._does_not_wait_for_the_file_of_another_session` passed before too: it holds the limit of the rule. The test in `named` was written after the fix; the mutation below shows that it can fail.
- mutation check, five by hand, all caught:
  - the rule in `decision.rs` switched off: `failures::a_commit_waits_...`
  - `Begun` taken out of `candidates.rs`: `named::a_named_session_whose_file_...`
  - `NoConversation => false`: `waiting::a_commit_waits_...`
  - `Compressed => true`: `waiting::a_commit_does_not_wait_...`
  - the `!` before `bytes.contains` removed: both tests in `waiting`
- `cargo mutants` on the changed lines of `core`: 8 mutants, 5 caught, 3 unviable, 0 missed.
- the second failure, by a trial that is not kept: with the lock held for 16 seconds, `drain` ended after 11.6 seconds with status 0 and all 6 events still queued. With `drains` the test then passes.

## Not done / known gaps

- That the one failed run of the fourth loop had a busy lock is an inference. The trial gives the same picture, but the run left no record of the lock.
- A file under an open session of Claude Code that never gets a message, such as one with other text, now holds its commits for up to a day. For that time `tool-commit` evidence of another session that rests on the words of a command alone is held back too. A missing file already does the same.
- No test for a file of Antigravity that is only begun. It takes the same branch as Codex.

## Needs a decision

None that blocks. I recommend one sentence in ARCHITECTURE 5.1: a transcript that does not say yet of which session it is (empty, a part of its first line, or only the lines before the first message) counts as one that stops before the commit.

## Out-of-scope observations

- `install/{detached,rewritten,news,temporary}.rs` call `drain` and then read the queue. They can fail like the second failure when a hook's drain has the lock for ten seconds. `drains` would serve there too.
- `install::drained::what_the_hooks_queue_is_done_in_the_background` failed once during M3-15 at a load of about 200, with one `session` event left. By reading only: it waits for the capture, which the drain of an earlier commit can already have made. I did not see it fail in this packet.
- `cargo mutants --in-diff` finds nothing, with status 0, when Git is set to `diff.mnemonicPrefix`. Use `git diff --src-prefix=a/ --dst-prefix=b/`.

# Round 2

STATUS: done. The three MINOR findings of the audit are closed as decided. Where round 1 above says otherwise (the word in the log, a file with other text holding commits for a day, no test of Antigravity), this section holds.

## What changed

- `crates/cli/src/drain/look/begun.rs` (new, moved out of `look.rs`): `is_only_begun`, narrowed to the sentence in 5.1. It looks at the bytes, and reads whole lines with the JSON reader that is there.
  - Every line has to be the beginning of a JSON object: a brace, then a quote or the end, no control character, and UTF-8 up to a character that is cut. The length does not matter.
  - Claude Code: also fewer than 1,000 whole lines, no line with the `sessionId` of another session, and no other agent's format. The lines of a sub-agent have the ID of the session that started it, and that is no other session.
  - Codex and Antigravity: no whole line yet.
- `crates/core/src/drain/log.rs`, `crates/host/src/log.rs`: the word `begun`. `crates/host` is not in the packet's file list, but its log has its own list of the words and does not compile without the new one.
- `crates/core/src/drain/round/finish.rs`: the line for a begun file is written only in a round that has an event of that session. No new state was needed: the round knows its own events.
- `crates/core/src/drain/look.rs`: one comment.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`)
- `drain::`, `install::squashed`, `status::`: 173 passed, 0 failed. End-to-end after `cargo build --workspace`: 234 passed, 0 failed. After these two runs I added one row to a test and nothing else; the gate ran again on the final tree.
- Loop of `a_commit_that_was_amended_before_a_squash_is_decided`: 40 runs, 0 failed, load about 25 to 48.
- tests added:
  - `drain::waiting::whatever_can_be_the_beginning_of_a_transcript_is_waited_for` (8 files): cut after the brace, in a character and in an escape; a first line of 9 MiB; 999 lines; a cut line; the lines of a sub-agent; a line of Claude Code under Codex.
  - `drain::waiting::a_commit_does_not_wait_for_a_file_that_is_no_beginning` (23 files): each file that you named, and the same after a good line or a good part. It takes the place of `a_commit_does_not_wait_for_the_file_of_another_session`, whose three files are among them.
  - `drain::waiting::a_begun_transcript_is_said_once_for_an_event`: one line for `Stop`, none for three later rounds that read the file again, one more for the next `Stop`; `status` shows `begun`.
  - core: `failures::a_file_that_is_only_begun_is_said_for_its_own_event`.
- red before the change: these tests, except that `whatever_can_be...` failed on a mistake in its helper at that time (it read the queue after `show`, which drains by the real clock).
- changed expectations, all from your decision on the word: an empty file is `begun` and not `other-session` in `refused::a_transcript_that_is_refused_is_not_tried_again`, `antigravity::another_file_in_the_folder_is_no_conversation` (which also has a cut first step now) and two core tests of round 1.
- a break for each rule: `cargo mutants` on the whole of `begun.rs`, 27 of 27 caught; on the changed lines of `core`, 6 caught and 1 unviable, among them the condition for the line switched on, off and turned round. By hand: `rest.starts_with('.')` removed, caught by `whatever_can_be...`.

## Not done / known gaps

- A line of another agent's format without a line feed under Codex waits, because it cannot be told from a first line that is only begun.
- The same holds under Claude Code for a line of another session or agent that is cut: it waits until the line is whole, even when the other ID can already be seen in it.
- A line that starts like an object and is damaged further on counts as a beginning, as the reader too passes over damaged lines.
- When a session's start was settled before anybody looked at its file, a commit that waits for it gives no line in the log until the next event of the session. `status` counts the commit as waiting.
- The number 1,000 stands in the adapters (private there) and now in `begun.rs`. The tests with 999 and 1,000 lines hold the second one only.

## Needs a decision

None.
