# M3-15-unreached-commit-waits: a commit that nothing reaches waits for its pair
Milestone: M3    Agent: implementer    Depends on: M3-12-found-session-is-news

## Goal
A commit that is replaced before a drain has decided it keeps its session: the event of a commit that nothing reaches is kept for 60 seconds after a drain first found it so, and the pair that Git names a moment later passes the session on. Today such an event is dropped at once, and the session is lost for good.

## Requirements
- REQ-LINEAGE-001: links follow a commit through amend, rebase and squash.
- REQ-CAPTURE-008, REQ-NFR-003: a hook never blocks a commit, and a drain with nothing to do costs nothing.

## The defect
Fourth audit of M3-12, real hooks, only the hooks' own drains: an agent commits and a person runs `git commit --amend` at once. Lost: 10 of 12 (Git 2.56.1) and 8 of 12 (2.34.8) after one amend, 12 and 10 after two; `dev` before M3-12 loses the same. With three seconds between commit and amend: 0 of 8. Third audit: after `rebase --quit` at an `edit` stop nothing starts a drain, and an amend seconds or hours later loses the session (4 of 4, both Gits); a `cherry-pick` of two commits or a `rebase` at once loses it in most runs. Where: `Sorted::answer` in `crates/core/src/drain/round/commits.rs`, the arm `Standing::Gone | Standing::Unreached => Settled`; `round/commits.rs` recalls only a commit with `is_decided`. The old commit's event is deleted before the pair is in the queue, because Git runs `post-commit` before `post-rewrite`.

## Design
Fixed (ARCHITECTURE §5.1, "One more commit is kept"; FORMATS §6 `tried`, optional `unreached`; the reference vectors for it are put into your copy by the architect before you start):
- A drain that finds a `commit` event whose commit nothing reaches and no rewrite in the queue names notes its own time under the event's name in `unreached` and keeps the event. A drain that finds it still so 60 seconds or more after the noted time drops the event and the note.
- The note goes when the commit is reached again or a rewrite names it; the commit is then decided like any other. A noted time later than the drain's own counts as the drain's time.
- Until its time is over the event is no work unless the queue got a new event: a queue that holds only such events is learned from the file system alone, with no Git process and no lock. `status` counts the event as waiting.
- The rule replaces the narrower one of M3-12 ("stays for the next drain"); nothing of it may be lost: every test of M3-12 for that rule still passes or is replaced by a stronger one, named in the report.
- The clock is the host's, given to `core` as a number, as elsewhere.
- The check for a withdrawn session in `Round::needed` (`crates/core/src/drain/round/rewrites.rs`) is reached by nothing: with a panic in its place every drain test passes and so do 100,000 cases of the property (round 5 of M3-12). Remove it, or keep it with a test that reaches it; the report says which and why.
The implementer's choice: where in `core` the time is compared, and how the round gets the notes.

## Files
May create or change: `crates/core/src/drain/**`, `crates/core/src/state/**` or wherever `tried` is read and written, `crates/cli/src/drain/**`, `crates/cli/src/status/**`, their tests, `tests/e2e/tests/**` for new tests.
Must not change: the hooks' order or what they write; `docs/spec/**`, `scripts/**`.

## Acceptance
1. With real hooks and both Gits, only the hooks' own drains: an agent's commit amended at once by a person (one amend, two amends), a `cherry-pick` of two commits, a `rebase` at once, and `rebase --quit` at an `edit` stop followed by an amend: the session is on the final commit with the replaced commit as origin, in every one of 20 runs each. The tests fail on the code before this packet.
2. An aborted rebase: its events are gone after a drain that runs 60 seconds later (the test gives the clock, it does not sleep), and `status` counts them meanwhile.
3. A queue that holds only noted events whose time is not over starts no Git process (count them).
4. A property test: for any order of the events of a commit, its rewrite and the drains between them, with the pair arriving within 60 seconds, the new commit has the sessions it has when the pair is there from the start.
5. The `tried` vectors of `docs/spec/vectors/local.json` pass; a file without `unreached` has the bytes it had before.
6. `scripts/gate fast`; the end-to-end package; mutants of the changed lines in `core`.

## Out of scope
The temporary commits of a squash (M3-12). A time limit for anything else in the queue.

## Round 2 (2026-12-25, the implementer's own open case)

1. ARCHITECTURE §5.1 now says: a pair whose new commit is gone is not done with while that commit is itself kept (it has a note whose minute is not over, or a rewrite in the queue names it as its old commit). The case: an agent's commit A is amended to B during a rebase; more than 60 seconds later the rebase is given up with `--quit` and B is amended to C; C has A's session. A core test at 61 seconds and at an hour, a command-level test with both Gits, and the property of `bound.rs` widened so that it makes pairs more than a minute apart. `left` in `round/rewrites.rs`, `resting` in `chains.rs`.
2. The report lists the eighth changed test (`an_event_without_a_place_is_named_when_it_was_tried`).
3. What stays bounded: say in the report how long such a pair can stay at most, and that an aborted rebase still leaves nothing after its minute (acceptance 2 again).
