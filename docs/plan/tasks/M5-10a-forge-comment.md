# M5-10a-forge-comment: `forge comment`
Milestone: M5    Agent: implementer    Depends on: M5-9-forge-sync

## Goal
`git register forge comment` creates or replaces one comment on a pull or merge request that lists the linked sessions of its commits, without any text of a transcript.

## Requirements
- REQ-FORGE-001, REQ-FORGE-002: one comment, created or updated, per commit the linked sessions and how to open them; link metadata only, never transcript text.

## Design
ARCHITECTURE §5.11 `forge comment`, §7.6 (Markdown rules), FORMATS §8 `forge comment`, DECISIONS D53 point 12.

Fixed:
1. The comment's text is made by a pure function in `crates/render` from plain values. Its first line is `<!-- gitregister:comment -->` and never changes; its second is `<!-- format=1 commits=<16 hex digits> records=<n> -->` (§5.11 says what the digest and the number are; computing them from the ledger and the list is a pure function in `crates/core/src/forge/`). The body has no carriage return, no white space at a line's end, no line feed at its end, and a visible last line that says gitregister replaces the comment and edits are lost. Two bodies are equal after carriage returns and white space at line ends are removed from both.
2. **The decision of a run is one pure function** in `crates/core/src/forge/` (what was listed, the account, what this run has created so far, its body and numbers; the answer: the next request to send, or the end with its `action`). The shell only sends what it says and feeds the answer back. It follows §5.11 "The protocol" and the model's steps one for one: list (pages from the last to the first when there are several), then the commits, then keep the smallest ID of its own, replace or leave, delete the others; list once more after a create; one create at most; five listings at most; no write repeated; status 2 after a refused or unanswered write. If the code needs a step the model does not have, stop and report.
3. The account: GitLab `GET /user` (`id`), compared with a note's `author.id`; a note with `system` true is never ours. GitHub `GET /user` (`id`), compared with a comment's `user.id`; where that is refused, the GraphQL `viewer { databaseId }` through the same program or `curl`. Neither answers: status 2 before any write, with a sentence that says what was asked. Read the forges' pages first and say what you read (DECISIONS D69 "Not confirmed" lists what the architect's reading left open). The lists: GitHub `GET /repos/{owner}/{repo}/issues/{n}/comments` (ascending ID, `per_page=100`); GitLab `GET /projects/:id/merge_requests/:iid/notes?sort=asc&order_by=created_at&per_page=100` (its default order is the newest first). Writes: `POST` the same paths; `PATCH /repos/{owner}/{repo}/issues/comments/{id}` and `PUT …/notes/:note_id`; `DELETE` of both. Hosts and tokens are those of M5-9 after D67 and D68 (no job token).
4. The request's commits are the forge's list; sessions are this clone's ledger's. A commit the ledger has nothing for is listed with "no session recorded". A list that the forge cut is said in the comment. Nothing that only this clone knows is in the body, except that a session marked private here shows its digits only.
5. Never in the body: a title, a prompt, a path, a remote's URL, an author's address. A unit test builds a comment from sessions whose every text field holds a marker string and searches the body for it.
6. The size: a body over 60,000 bytes is cut at a commit boundary with a last line that says how many commits are not listed.
7. FORMATS §8 `forge comment`: `action` also `left`; `records`, `deleted`, `found`.
8. A write counts only when its answer names the comment: a create or a replace is taken when the body of the answer is an object with the comment's `id` (and for a replace the same `id`), a delete when the status is the forge's for a deletion. `gh` and `glab` can end with 0 and print no status line (M5-9, report of round 2, table F), and a refused `POST` must not look like a success. Anything else is a write that was not answered: status 2, and no write is repeated (D69, R1). A stand-in test for each program that prints a refusal with status 0.

## Model
`verification/models/comment/Comment.tla` (checked; `docs/plan/reports/MODEL-comment.md`; DECISIONS D69). The property tests drive the pure function of point 2 against a small forge of their own (a list of comments, writes that land at once, late or never, a second run that steps in between, a person who edits, takes over or deletes, a list that lags) and carry, each with `// model: Comment.<name>`:
- at every write: `OnlyOursIsReplaced` (the comment replaced or deleted has the first line and the run's account), `UnchangedSendsNothing` (no write when the one comment there has an equal body), `ANewerTextIsLeft` (no replace of a text for the same list from more records), `ARunCreatesOnce`;
- after all runs, when nothing went wrong and the runs did not overlap: `OneCommentInTheEnd`, `ACommentIsThere`, `TheLastRunWins` (the text is not older than that of any run that ended);
- after any sequence at all: one more undisturbed run leaves exactly one comment of the account, with a text not older than its own; and `EveryRunEnds` (a run ends within its five listings whatever the forge answers).
The tests need none of the model's bookkeeping (`calm`, `due`, `best`, `same`).

## Files
May create or change: `crates/render/src/comment.rs`, `crates/render/src/lib.rs`, `crates/render/src/markdown.rs` and `crates/render/src/markdown/page.rs` (visibility only, so that the escaping of §7.6 is used and not copied), `crates/cli/src/forge/**`, `crates/cli/src/forge.rs` (the `mod` line and the entry), `crates/cli/src/lib.rs` (the dispatch of `comment` beside `sync` and the refusal sentence), `crates/core/src/forge/**` and `crates/core/src/forge.rs` (the new questions, `Project::url` for `graphql`), `crates/host/src/forge.rs` (the method `DELETE` and its test; nothing else in the host crate; added on 2026-12-27 after the implementer asked), `crates/cli/src/table.rs`, `crates/cli/src/help.rs`, tests of these crates, `tests/e2e/tests/forge_comment.rs`, `tests/e2e/src/**`, `docs/plan/reports/M5-10a-forge-comment.md`.

## Seen on the real GitLab (2026-12-26, `docs/plan/reviews/M5-9-real-gitlab-trial.md`)
Notes come newest first by default, 20 a page, with `X-Total-Pages`; ask with `sort=asc&per_page=100`. A system note has the `author.id` of the account that merged, with `system` true. Create answers 201 with the note, replace 200, delete 204 with an empty body, a deleted note 404. A stored body has `\n` line ends, keeps spaces at the end of a line and loses line feeds at its end. `glab api --include` prints `HTTP/2.0 <status>` first and ends with 1 for a refusal. The stand-ins of the tests answer like this.

## Acceptance
1. e2e for each forge with the stand-ins of M5-9: first run creates, second run with the same links is `unchanged` and sends no write, a run after a new link replaces; a comment of the same first line by another account is left alone and a new one is created.
2. e2e, the model's traces with a stand-in that can hold a request back: (a) two runs, the first create held until the second run has listed: in the end one comment; (b) two comments of the account there: the older is kept, the other deleted, `deleted` is 1; (c) a clone with fewer records runs after one with more: `left`, no write, both numbers in the text; (d) a comment of format 2 there: `left`; (e) our comment is the first of page 2 and a comment of page 1 is deleted between the two readings: found, no create; (f) the account cannot be learnt: status 2, the stand-in's log has no write; (g) a write answered 403 or not at all: status 2, no second write; (h) the forge returns the body with carriage returns and without the white space: `unchanged`.
3. e2e: the number from the argument, from each pipeline variable, and status 2 without any; `--dry-run` sends no write (the stand-in's log) and prints the body.
4. e2e: the body compared whole with a fixture for a request of three commits (linked, named-only, none); a private session shows its digits only.
5. The marker test of point 5 and the size rule of point 6.
6. The property tests that the Model section names. `scripts/gate fast` and the e2e package pass.

## Round 2 (2026-12-27, after the audit: `docs/plan/reviews/M5-10a-audit.md`, BLOCK; DECISIONS D81)
Tests first for each point. Part A is built now; part B waits for the second round of the model `comment` and for the architect's word.

Part A
1. *Held sessions* (finding 1; D81 point 1): digits only for every session of which `Sharing::is_held` says that nothing may be sent, with the ancestry that `sync` uses (`crates/core/src/sync/ancestry.rs`), no limit of depth of the comment's own. One reading of the marks for `sync` and `comment`: move what `comment/private.rs` copied from `crates/cli/src/sync/there.rs` to a place both use (`there.rs` joins the file list for that move and for nothing else). Tests: the auditor's probe (a transcript with `cwd` `/usr/share`, linked, `--dry-run`: digits only, before and not after `allow`), and a `private` 18 levels up.
2. *What counts* (finding 4; D81 point 2): `records` leaves out the records of held sessions. The sentence of `left` also says, when this clone holds back sessions of these commits, how many, and that they do not count. No new member in the JSON.
3. *Whose number* (finding 3; D81 point 3; §5.11): the pipeline's number only when the remote's project is the pipeline's own; otherwise status 2 with a sentence that says to give the number. Tests for both forges, with `--remote` and without (a fork: `CI_PROJECT_PATH` differs from `CI_MERGE_REQUEST_PROJECT_PATH`).
4. *The lock test* (finding 7): in `crates/cli/tests/cli/forge.rs`, `a_commit_that_is_linked_while_the_lock_is_waited_for_is_left_as_it_is` lets its pause wait until the lock is free after `other.unlock`, as `is_free` can tell. No change of the product.
5. *Words* (finding 8): after a replace that was answered "no such comment" at every listing while the list still shows the comment, the sentence says that, and that a token without the right gets the same answer; a deletion answered "no such comment" is said in the output (one line; it still does not count in `deleted`, and the status stays); a comment that was created and deleted at once is not reported as "Created" alone.
6. *Help*: one line of `help forge` says what `comment` sends (provider, model, the session's digits, kind and time of each link, the two hidden lines), for REQ-PRIV-001; the page stays under 40 lines. The four statements about `sync` that had to go are for the guide (M7-5 item 91), not for this packet.

Part B (not before the architect says so)
7. *Where a list ends* (finding 2; D81 point 4): by the `Link` header, in `keeping.rs` and in `crates/cli/src/forge/ask.rs` (joins the file list), for the stand-ins too; a test with a short page before the last for both forges and the three ways, and one with no `Link` header and full pages.
8. *The created comment that a person took over, and the newer second comment* (findings 5 and 8): as the model's second round decides.
9. *Property tests* (finding 6): seed 128999 as a named case; a property that fails without rule R3 at the gate's number of cases; one run of 200,000 cases by hand, reported.

### After the re-audit of part A (2026-12-27, `docs/plan/reviews/M5-10a-audit-round2.md`: PASS with notes), also part B
10. *The way out after `private`* (note 1): when this clone holds back sessions of these commits and the comment is left because it was made from more records, the sentence does not send the person to `fetch` for records that nobody else has. It says that the comment may still show such a session as it was before, and that deleting the comment on the forge and running the command again gives one with the digits only. `fetch` is named only when no session is held back. (Whether a rule can take the session off by itself is with the model's second round; until it says so, this is the answer.)
11. *A purged session* (note 2), with or after `M4-4a`: what `sync` holds back of a purged session and of what it started is not shown and not counted; the tombstone that `sync` sends is. Not built before `purge` is on `dev`; the rule gets its sentence in §5.11 then.
12. *The marks reader* moves from `forge/comment/marks.rs` to `crates/cli/src/marks.rs` (joins the file list): `sync` must not depend on the comment's module.
13. *The pipeline's number as a table* (question 6 of the re-audit, which rests on reading only): unit tests in `crates/core/tests/forge_comment.rs` for a port in the remote's address, a trailing `.git`, a subgroup and a part of one, `GITHUB_SERVER_URL` with a path, each variable empty, and a fork's pipeline for a request of the upstream project.
14. *A state file that cannot be opened* (note 5): a test that fails when such a session is skipped instead of counted as private, for `sync` and for the comment.
15. *Small things* (note 6): the two comment lines that are too long (`crates/render/src/comment.rs:4`, `crates/render/tests/comment.rs:175`); `help forge` says that in a pipeline the number is known for the pipeline's own project.

## Out of scope
The pipeline files (M5-10b). Review threads, status checks, labels. A live run against a real forge (the owner's decision).
