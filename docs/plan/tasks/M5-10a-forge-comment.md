# M5-10a-forge-comment: `forge comment`
Milestone: M5    Agent: implementer    Depends on: M5-9-forge-sync

## Goal
`git register forge comment` creates or replaces one comment on a pull or merge request that lists the linked sessions of its commits, without any text of a transcript.

## Requirements
- REQ-FORGE-001, REQ-FORGE-002: one comment, created or updated, per commit the linked sessions and how to open them; link metadata only, never transcript text.

## Design
ARCHITECTURE §5.11 `forge comment`, §7.6 (Markdown rules), FORMATS §8 `forge comment`, DECISIONS D53 point 12.

Fixed:
1. The comment's text is made by a pure function in `crates/render` from plain values; its first line is an HTML comment that names gitregister and a format number, and only a comment that begins with exactly that line and was written by the same account as the current one is ever replaced (work out from the forges' documentation how a comment's author is compared with the current login, and say what you read). A body that is equal to the existing one is not sent (`unchanged`).
2. The request's commits are the forge's list; sessions are this clone's ledger's. A commit the ledger has nothing for is listed with "no session recorded". A list that the forge cut is said in the comment.
3. Never in the body: a title, a prompt, a path, a remote's URL, an author's address. A unit test builds a comment from sessions whose every text field holds a marker string and searches the body for it.
4. The size: a body over 60,000 bytes is cut at a commit boundary with a last line that says how many commits are not listed.

## Model
`verification/models/comment` (to be written before this packet goes out): the comment on a request as a small protocol against a forge that gitregister does not control. Its steps: list the comments, find the one that is ours (first line and account), create or replace or leave; and in between a second `forge comment` of the same or another clone, a pipeline that runs it twice at once, a person who edits or deletes the comment, a forge that answers a write with a failure after doing it. The promises the code must keep and carry as property tests (`// model: Comment.<name>`): at most one comment of ours per account stays after any two runs have ended (`OneCommentInTheEnd`); a comment of somebody else is never replaced (`OnlyOursIsReplaced`); a run with nothing new sends no write (`UnchangedSendsNothing`); the body after the last run is that of the newest ledger a run saw (`TheLastRunWins`). What the model finds about two runs at once (two comments) is decided before this packet starts.

## Files
May create or change: `crates/render/src/comment.rs`, `crates/render/src/lib.rs`, `crates/cli/src/forge/**`, `crates/core/src/forge/**` (the new questions), `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, tests of these crates, `tests/e2e/tests/forge_comment.rs`, `tests/e2e/src/**`, `docs/plan/reports/M5-10a-forge-comment.md`.

## Acceptance
1. e2e for each forge with the stand-ins of M5-9: first run creates, second run with the same links is `unchanged` and sends no write, a run after a new link replaces; a comment of the same first line by another account is left alone and a new one is created.
2. e2e: the number from the argument, from each pipeline variable, and status 2 without any; `--dry-run` sends nothing (the stand-in's log has no write) and prints the body.
3. e2e: the body compared whole with a fixture for a request of three commits (linked, named-only, none); a private session shows its digits only.
4. The marker test of point 3 and the size rule of point 4.
5. The property tests that the Model section names. `scripts/gate fast` and the e2e package pass.

## Out of scope
The pipeline files (M5-10b). Review threads, status checks, labels. A live run against a real forge (the owner's decision).
