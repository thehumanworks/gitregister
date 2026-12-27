# Audit: M5-10a part B (`forge comment` after D91, model rounds 2 and 2b)

2026-12-27, the `spec-auditor` agent (read-only; saved by the architect as received).

VERDICT: **FIX**

There is one privacy hole (finding 1). It is in the design as much as in the code. Points 7, 8, 16, 17, 19 and 20 hold. The property tests are not bent, and no changed expectation is.

The audited tree is `.work/accept-m510a`. Paths below are relative to it. Probes, logs and the auditor's copy are in `.work/_scratch/audit-m510b/`.

| Point | Met | Tested | Evidence |
|---|---|---|---|
| 7, where a list ends | yes | yes | Break 11: 2 e2e tests red |
| 8, what a page says counts | yes | yes | Break 10: `the_created_comment_changes` red |
| 16, a newer second comment stays | yes, but finding 1 | yes, except one printed line (finding 5) | Breaks 1, 6, 7 |
| 17, what counts of a held session | yes; finding 6 for a remote that is not shared with | yes | Breaks 8, 9, 15 |
| 18, a link that only this clone has goes | **no**: finding 1 | not for that case | Probe A; breaks 3 to 7 |
| 19 | yes | yes | Breaks 8, 9; both joint breaks (question 4) |
| 20 | yes | yes | Question 4 |
| 10, the way out | in part: findings 2, 3, 4 | the sentence is tested | Breaks 13, 14 |

I found no new command, flag, key or dependency. `text=` and `left` are specified.

## Findings, most severe first

**1. Privacy: a run leaves a held session's local-only line on the page when its commit has left the request and a newer second comment is there.**
- **Where:** `crates/core/src/forge/held.rs:52-54`. `alone` collects links only for the request's present commits. `crates/core/src/forge/decision.rs:94` then replaces nothing.
- **Reproduction** (`q1.py`, part A):
  1. This clone comments on commits [c, d]; the comment shows its manual link of session S on c.
  2. The branch is rewritten to [d, e].
  3. Another clone's comment, from 3 records, stands second.
  4. `private S`, then `forge comment 7`.
- **Result:** no write. It prints "left as it is ... 3 records, and this clone has 0 ... 2 comments of its own stay there". Comment 100 still shows S with the name of its AI model. A second run does the same, and nothing says that S is shown.
- With one comment only (A2) the text is replaced, because the list differs.
- **Against:** §5.11, "When the comment there shows a link of such a session which this clone has and no remote has ... the run replaces that text"; REQ-PRIV-001 and REQ-PRIV-004.
- **Why nothing caught it:** the model leaves out links to commits outside the request (`Comment.tla:73`), and the small forge's list only grows.
- It needs two comments of one account, so it is rare, but nothing tells the user.

**2. A session that a commit message names, whose entry only this clone has, blocks the comment, and the advice cannot help.**
- **Reproduction** (`q1.py`, part C): the message has `Agent-Session: S`, there is no link, the run comments from 1 record, then `private S`.
- **Result:** the next run says "made from 1 record, and this clone has 0. Run 'gitregister fetch origin' to get the others". Nobody else has that record. The AI model's name stays on the page.
- Another clone with one real link of its own is also refused (1 against 1), until it has more records or the list changes.
- D91 point 5 accepts that the model's name stays. It does not list the blocking. The premise of point 10 ("the numbers count only what other clones can have") is untrue for a text made before `private`.
- This is a decision for you. At the least, the sentence is wrong here.

**3. When two comments stay, nobody is told that the first shows a held session's link.**
- **Where:** `decision.rs:112`. `shows_held` is taken only from the comment that is reported as found.
- **Reproduction** (`q2.py`, part E): S was shared, then marked private, with a newer second comment. The first still shows S and its model, and the output lacks the §5.11 sentence.

**4. The sentence can be untrue.**
- **Where:** `crates/cli/src/forge/comment/page.rs:88` says "which a remote has".
- **Reproduction** (`q2.py`, part D): the link shown belongs to another clone that never shared it. No remote has anything, and the sentence still says so.

**5. The survivor that the report names is real.** Without the line about two that stay after `created`, `--test cli forge` and all of e2e `forge_comment` stay green (run twice).

**6. Low.**
- **A person's edit beside a newer second comment:** if the edit changes the bullet, the link's line stays (`q1.py`, part B). So line 36 of the implementer's report, "replaced, or deleted as a second one, whatever its lines show", is not true.
- **A remote that is not shared with:** a withdrawal counts although it never goes there (`q2.py`, part J: 2 records become 3).
- **A head over 64 KiB:** it is reported as "larger than 16 MiB" (`crates/host/src/forge.rs:163`). The limit also stands beside the 16 MiB, while the packet counts headers towards it. The implementer's report says this openly.

## The six questions

**1. The points, and the line parser.** See the table. The parser itself is sound. An edit by hand breaks `text=`, so I recomputed the digest to reach the parser (`q4.py`):
- **Correctly not taken for ours:** last digit differs, digits one longer or one shorter, another time, another kind, the session on the commit line, the line under another commit, "named, not recorded".
- **Correctly taken:** the unchanged line, also with another commit line before it.
- Nine AI-model names with our own syntax in them did not mislead it.
- **Newer format:** left when it is first. When it is second, the run replaces its own first comment and says that two stay.

**2. Privacy.**
- **The page:** yes, finding 1, and the edited text in finding 6.
- **The output:** after `private`, a fresh comment shows only the 12 digits. The printed text and the `--json` fields outside `body` do not name the session; `body` has the digits, as specified.

**3. Where a list ends.**
- By reading and by the host tests, `Link` parsing, the 64 KiB limit and a differing last status behave as specified. Break 12 turns a host test red.
- Both lists of `forge sync` use the same `goes_on`. I found no earlier behaviour lost: e2e `forge` passes all 28.
- One consequence of the text: a full page whose `Link` header has no paging relation ends the list silently. I read this in the code and did not run it.

**4. Do the property tests carry the promises?** Partly the promise, partly a copy of the sentence.
- `make` in `crates/core/tests/small_forge/texts.rs:254` asserts the product's count against the test's own `counted()`. A wrong count therefore turns `the_last_run_wins` red through that assertion, and not through the promise.
- With product and copy wrong together (every record counts; none counts), `the_last_run_wins` stays green. `a_clone_that_holds_back_counts_as_another_does` and named unit tests go red. So point 19 is the independent guard, and rows 45 and 54 are covered.
- **Row 47:** not weakened against the model, which also clears all of `best` in that step. It is wider than the packet's words. Excusing only the runs of other clones also passes (4,000 cases), so it can be narrowed. With no excuse it fails at seed 4.
- **The changed assertion** (`Left || took_off`): right. It is D91 points 2 and 5 together. Without `took_off` it fails at seed 1375, and `the_link_goes_from_the_comment_that_the_run_created` covers the case by name.

**5. The five changed expectations.** By reading, each is D91 or a changed point, and none is bent:
- `the_comment_lists_every_commit`, `left` to `replaced`: D91 point 5.
- `fetch` named again: point 10 as changed.
- `records_of_a_held_session_do_not_count` replaced: D91 point 3.
- The host's `curl` tests: point 7.
- The renderer's tests with `text=`: D91 point 4.

**6. Seventeen breaks of my own** (`brk.log`, `brk-again.log`). Sixteen go red, and only the known survivor stays green.

| # | Break | Red |
|---|---|---|
| 1 | no line about two after `created` | **none** |
| 2 | the link's commit is not compared | `a_link_that_this_clone_does_not_have_is_left` |
| 3 | the link's words are not compared | 6 tests, among them `what_only_this_clone_knows_goes` |
| 4 | a remote's equal link is not recognised | 5, among them `which_links_only_this_clone_has` |
| 5 | a newer format is read for links | `a_link_that_only_this_clone_has_goes` |
| 6 | nothing replaced although the first has to go | that one and `the_link_goes_from_...` |
| 7 | a newer second one that has to go is spared | 3 tests |
| 8 | a withdrawal always counts | 6 tests |
| 9 | a tombstone always counts | 2 tests |
| 10 | the first pass keeps a comment that is not ours | `the_created_comment_changes` |
| 11 | the `Link` header is ignored in `ask.rs` | 2 e2e tests |
| 12 | a head with another status is taken | `what_a_program_says_without_an_answer_is_not_passed_on` |
| 13 | the held-link sentence is not said | `a_private_session_that_was_shared_stays_on_the_page` |
| 14 | `shows_held` for any link | `a_link_that_this_clone_does_not_have_is_left` |
| 15 | remotes read only for held sessions | `a_record_of_a_newer_format_counts_when_a_remote_has_it` |
| 16 | `text=` over the raw text | `the_second_line` |
| 17 | the link's time is left out | 1 render and 3 e2e tests |

## What I ran
- **Filtered tests**, on a clean build in my copy: core `forge_comment` 34 and properties 21, host `forge` 15, render `comment` 8, cli `forge` 1, e2e `forge` 28 and `forge_comment` 31. All passed.
- **In the audited tree:** `forbidden`, `perimeter`, `deps` and `req-trace` exit 0. The added lines have no new `allow`, `ignore` or `unsafe`.
- **The full disk:** my first build failed with "No space left on device". I repeated the filtered tests, probe sets `q1` and `q2` and breaks 1 to 4 after 16:40, with the same results. Breaks 5 to 17 finished after space was free.
- **Deleted outside this audit's folder:** when the disk was full I removed build output of my own earlier audit, `audit-m510a/copy/target` and `audit-m510a/old/target`.

## Not verified
- The gate, the whole suite, Linux, TLC, the 200,000-case run and a real forge.
- The `Link` cases by hand with the binary; for those I rely on the host and e2e tests.
- Fan-out to a remote part that lacks records of older commits.

My copy equals the audited tree again after the breaks. The audited tree has no unstaged change, and nothing I started still runs.

## Questions
1. Finding 1: should `alone` cover every link of a held session in this clone's ledger, whatever its commit? If so, the model and the small forge need a commit that leaves the list.
2. Finding 2: is the block accepted? If so, D91 should list it, and the sentence should not name `fetch` there.

## The architect's answers (2026-12-27)
1. Yes, as a proposal that the model `comment` checks first (round 2c): what the comment there shows is compared with every link of a held session that this clone has and no remote has, whatever its commit.
2. Not accepted as it is. Proposal for round 2c: what the comment shows of an entry (provider, AI model) of a held session whose entry this clone has and no remote has or gets goes by the same rule as such a link, since only this clone can have written it. D91 point 5 has the wider rule ("the name of the AI model as well") as one that fails in the model; the narrower one is to be tried.
3. Findings 3, 4, 5 and 6 are fixed in part C of the packet, before round 2c is in.
