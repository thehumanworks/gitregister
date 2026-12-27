# Audit of M5-10a, `git register forge comment` (2026-12-27)

AUDIT: M5-10a-forge-comment (`.work/accept-m510a`, `git diff HEAD~1 HEAD`, 27 files)

VERDICT: **BLOCK**, for two small things that each need a word from the architect first (findings 1 and 2). If the answer is "a session of mixed scope may be shown" and "a real GitLab never gives a short page before the last", this is PASS with notes. Everything else is right or minor.

The protocol follows the model, no write was ever repeated after an unclear answer, no comment of another account and no system note was touched, and no title, prompt, path, remote URL, address or commit subject reached any output that I looked at.

| Requirement | Met | Tested | Evidence |
|---|---|---|---|
| REQ-FORGE-001 (GitHub) | Yes against stand-ins; finding 1 is open | Yes | `forge_comment` e2e 13 of 13; my probes with a stand-in `gh` that keeps state |
| REQ-FORGE-002 (GitLab) | Yes against stand-ins; finding 2 depends on the real forge | Yes, but no test has a short page before the last | the same with `glab` |
| Design 1, 6, 7 (text, size, JSON) | Yes | Yes | `crates/render/tests/comment.rs` 7 of 7 |
| Design 2 and Model | Yes, one for one | Yes, with gaps (finding 6) | `crates/core/src/forge/keeping.rs`; 11 rules broken by hand, each red somewhere |
| Design 3 (account) | Yes | Yes | `crates/cli/src/forge/comment.rs:154-179`; e2e `without_an_account_nothing_is_written` |
| Design 4, 5 (privacy) | By the letter of §5.11 yes; finding 1 | Yes for `private` and its children | probe below |
| Design 8 (a write counts only when named) | Yes | Yes | `keeping.rs:326-347`; probe with six kinds of refusal |
| Acceptance 1 to 6 | Yes | Yes | the implementer's table is right; I did not run the gate as a whole |

## Findings, most severe first

**1. A session of mixed scope is shown in full, although nothing of it may be shared until `allow` (privacy; a decision).**
`crates/cli/src/forge/comment/private.rs:30-37` hides a session only when `effective(...) == Sharing::Never`. A session of mixed scope is `Sharing::Default { shared: false }`, for which `Sharing::is_held` says "nothing of the session may be sent" (`crates/core/src/sync/sharing.rs:83`). §5.5 says that such a session "is `never` until `allow`, its links included", and REQ-PRIV-004 calls it "held back by default". The comment gives its provider, model, session digits and the kind and time of its link to the forge.
§5.11 names only "a session marked private", so the code follows its own section; the two sections do not agree.
Reproduce: `import` a transcript whose `cwd` is `/usr/share` (`import` prints "mixed scope", the ledger entry has `scope: mixed`), `link` it, `forge comment 7 --dry-run`. The body has `` `my-agent`, `mixed-model`, session `ac725ceab77e`, manual link of … ``.
Suggested: digits only for every held session, and drop the early return at line 30, or say in §5.11 why the comment is different. A pipeline is not affected, because `sync` never sent it these records.

**2. A page of comments with fewer than 100 is taken for the last one. If GitLab gives a short page earlier, every run adds a comment.**
`keeping.rs:160` (and `crates/cli/src/forge/ask.rs:257` for the other lists). From memory and **not verified**: GitLab's notes API takes the page from the database first and then removes the notes that the account may not read (such as a mention from a project that it cannot see), so a page can have 99 while more follow.
Reproduce with a stand-in: 100 comments of others, one of them left out of page 1, ours as number 101. Three runs made three more comments; four of ours were there in the end, each run with status 0 and "Created". `OneCommentInTheEnd` does not come back by itself, because no run sees page 2.
The tests cannot see it: the small forge keeps the page full on purpose ("The page has as many as before, so that the reading goes on", `crates/core/tests/forge_comment_properties.rs:273`), and the model has pages of one size as an assumption.
Suggested: for GitLab read on until a page is empty, or use the forge's own word for the next page. Please check on the real GitLab: a merge request with over 100 notes and a mention from a private project, asked with a token that cannot read that project.

**3. In a pipeline, `--remote <other>` without a number writes into another project's request (minor to medium; a decision).**
`comment.rs:103-134` takes the number whatever project the remote leads to. Probe: `GITHUB_REF=refs/pull/7/merge`, `GITHUB_REPOSITORY=o/r`, `--remote other` (`x/y`) sent `POST repos/x/y/issues/7/comments`; the same with `CI_MERGE_REQUEST_IID` on GitLab. The text of §5.11 allows it, but the number means nothing there and people of an unrelated request are notified. Suggested: use the pipeline's number only when its project (`GITHUB_REPOSITORY`, `CI_MERGE_REQUEST_PROJECT_PATH`) is the remote's, else ask for the number. From memory, not verified: a GitLab pipeline of a fork can have the IID of the target project while `origin` is the fork, so this could happen without `--remote`.

**4. Records that can never be shared make every other clone say `left`, with advice that does not help (minor, design).**
`records` counts private, mixed and unshared sessions too (`crates/core/src/forge/mark.rs:70-97`). Probe: a clone with two private sessions writes the comment from 4 records. A second clone without them, but with a newer link, has 2: "was left as it is … Run 'gitregister fetch origin' to get the others". `fetch` can never bring them, so the pipeline's newer link stays off the page until the list of commits changes or its number passes 4. §5.11 says this of diverged ledgers "until they are synchronized"; here that never comes. Counting only what may be shared would close most of it, but the count would then fall when somebody says `private`, so it needs thought.

**5. The comment that the run has just created counts as its own even when the list shows that a person has taken it over (minor; the model does the same).**
`keeping.rs:335` puts it into `own`, and `keeping.rs:172-178` only adds to that map. When the second listing shows this ID without the first line, the run still replaces or deletes it. Shown in the scratch copy: after `Create` answered with ID 4 and a list where 4 says "my own words now", the next write is `Replace(4)`; with an older comment of ours there it is `Replace(2)`, then `Remove(4)`. The window is the time between two requests. §5.11 keeps it "when the list does not show it", not when the list shows it as somebody's. The model has the same step (`Lands`, `Reads`), so it goes to the modeler first.

**6. The property tests are narrower than the report says (tests).**
- `ANewerTextIsLeft` as written is not true of the code. With `CASES` at 200,000 instead of 4,000, six tests fail on the unbroken code, all at seed 128999: "ANewerTextIsLeft: (2, 2) (2, 1)". The cause is finding 5 (created comment, newer text seen on the way forward, taken over, then replaced), together with a `seen` that also counts the pass which the code throws away. Seeds are fixed, so the gate is not flaky.
- The model's rule R3 (pages back from the last): no property test fails without it at 4,000 cases, only the unit test `the_pages_are_read_back` and, by its design, the e2e test of point 2e. At 200,000 cases two property tests catch it.
- "List again after a 404 on a replace" is caught only by the unit test `a_write_that_was_not_answered_ends_the_run`.
- "The largest ID is kept": unit tests only, as the report says. It breaks no promise of the model, so that is right.

**7. The unexplained failure of the lock test: a wait that a loaded machine can miss, in the test and not in the product (test).**
See answer 6. `crates/cli/tests/cli/forge.rs:30`.

**8. Smaller things.**
- A replace that is always answered 404 while the list still shows the comment is sent five times, and the message then says that the comment "went away each time … somebody else changes it" (`comment.rs:330`). From memory, GitHub answers 404 where a token lacks a right, so the words can mislead. A deletion answered 404 with the comment still there ends with status 0 and says nothing, at every run.
- When two of ours are there and only the *second* is newer than this clone, the older text is replaced and the newer comment deleted (probe: 1 record and 9 records there, 2 here: `PATCH 100`, `DELETE 101`). The model decides the same way (`Decision` reads only the oldest). Status 0, nothing said.
- A comment that was created and deleted at once is reported as "Created the comment"; there is none. §5.11 lets the run end there; the words could say it.
- A `private` more than 17 levels above a session does not reach it here (`private.rs:19,80`), but does in `sync` (`crates/core/src/sync/ancestry.rs:64` has no limit). Probe: 17 levels digits only, 18 levels provider shown. No real sub-agent is that deep.

## The eight answers

1. **The model's steps.** One for one: `Reads` = `keeping.rs:158-187`, `Makes`/`Decision` = 201-233, `Lands` = 326-347, `Removal` = 257-263. The forward pass that finds the last page is a refinement of "begin with the last page", and its comments are thrown away. The limit of five listings is the one addition, and the model names it as needed. Which test carries which promise, with the breaks that I made:

| Promise | Test | Goes red without the rule |
|---|---|---|
| OneCommentInTheEnd | `one_comment_in_the_end` | yes (others never deleted) |
| ACommentIsThere | `a_comment_is_there` | yes (a run keeps the one that it created; alone) |
| TheLastRunWins | `the_last_run_wins` | yes (list of commits not compared; the only property test) |
| ANewerTextIsLeft | `a_newer_text_is_left` and at every write | yes (number not compared) |
| UnchangedSendsNothing | `unchanged_sends_nothing` and at every write | not for R3 at 4,000 cases; the implementer's break (an equal text is sent) I did not repeat |
| ARunCreatesOnce | `a_run_creates_once` | not broken by me; the implementer reports red |
| OnlyOursIsReplaced | `only_ours_is_replaced` and at every write | yes (first line not compared) |
| EveryRunEnds | `every_run_ends` | not broken by me; the implementer reports red |

   The small forge has everything that the model has, and more clones and ledgers. Two limits: all its ledgers are parts of one history (the model's full configuration also has diverged ones), and a lagging list never makes a page shorter (finding 2).

2. **Privacy.** Every string that enters `crates/render/src/comment.rs`: 12 digits of a commit ID (101); the provider, `[a-z0-9-]` (146); the model, at most 64 of `[A-Za-z0-9._:@+-]` (154), other characters became `-` at capture; 12 digits of a session ID (157); link kind, time and state, all words of ours. Each foreign one stands in a code span. Commit messages give only session keys, and of these only provider and digits are shown. My probe put markers into prompt, answer, commit subject, author, address, remote URL with password, native session ID and the program's standard error, for `gh` and `glab`: none in the text, `--dry-run`, `--json` or the errors. A private session, its child, its grandchild and one that a message names show digits only. The body does not depend on the level (`ledger` or other), as §5.11 wants. A path as a model name comes out as `mod-el-…`, so its words can be seen, as in the shared ledger. Quick actions, mentions, links: outside code spans there was no `@`, `#`, `!1`, `/` or `://`, and no line begins with `/`. The one gap is finding 1.

3. **Writes.** A refusal in words with status 0, an empty answer, 200 without a body, 403, 404 on a create, another `id` on a replace: status 2, one write, nothing repeated. A 404 on a deletion goes on and is not counted: right by the model (`Performed`, `Lands`) and not against §5.11. No path creates twice. A replace is sent again only after a 404 and a new listing, as §5.11 says. Another account's comment with our lines, one without an author, a quoted copy and a GitLab system note stayed in every probe. The exceptions are findings 2 and 5.

4. **The four decisions.** All within the text.
   - `records`: monotone. Each part of the count is over a set that only grows with the ledger, for one list of commits (`mark.rs:70-97`). Probe: 0 at the start, 0 after a capture without a link, then 2 (link), 3 (unlink), 4 (link again), 5 (unlink). The effect of finding 4 comes with it.
   - Last line of a cut comment: fine; the count comes after the list and the sentence about hand edits stays last.
   - `pulls/{n}`: fine, part of "asks for the commits". By reading only: a force-push to *fewer* commits between the two questions makes the comment say "lists only a part" until the next run.
   - The 404: as in answer 3.

5. **`forge sync`.** Compared with a build of `HEAD~1`, ten calls and one real write: the same but for three refusals. `forge sync` without a range: status 2 as before, now "'forge sync' needs the range of the commits. Run 'gitregister help forge'." (better than before), the same in `--json`; an unknown word names both commands. Lost from the help: the three statements that the report names, and a fourth that it does not: that the setting of the repository itself comes last, after a `none` in your own configuration (the refusal for `none` still says how). That a dry run handles waiting events first is now in no help; `docs/guide` does not exist yet, so these four belong on its list. The help says what `sync` sends and gives no such list for `comment` (provider, model, digits, times, the count): REQ-PRIV-001 wants every operation listed with its fields, so that belongs in the guide too.

6. **The lock test.** The product is not at fault. `RealHost::unlock` closes the file (`crates/host/src/real.rs:544`), and a program that another test starts at that moment can hold the open file until it runs, so the lock is still busy for some milliseconds; the test helper says so itself (`crates/cli/tests/cli/disturbed.rs:248`). Other tests use `free()`, which waits. This one sets `contends = true` (`forge.rs:30`) and hears the true answer, while its `pause` takes no time, so 200 tries are over at once. The product pauses 50 ms each time, ten seconds in all.
   Shown: with the lock kept busy for 30 ms after the release the test failed 5 of 5, with "another gitregister command is running; try again." That this was the cause in the gate is likely and **not proven**: it passed 98 runs beside 12 threads that start programs, 20 runs alone, and three runs beside 69 other tests, at a load of 85 to 160. It explains why 240 runs of the test by itself showed nothing.
   Suggested: after `other.unlock`, let the test's pause wait until the lock is free, as `is_free` can tell.

7. **The two observations.** `--remote` in a pipeline: finding 3; not against the text, worth closing. The private mark: probe `created, replaced, replaced, …` at each change of the mark. §5.11 names the exception, so it is not against it. An edit is sent each time; the worse effect is that a clone without the mark puts provider, model and time back, so `private` here does not protect a comment that another clone also writes. PRODUCT says that the marks speak for one clone; the guide should say this case.

8. **Scope and rules.** No command, flag, key or JSON member beyond §5.11 and FORMATS §8. No new `allow`, no `unsafe`, no dependency; `deps`, `forbidden`, `perimeter`, `req-trace`, clippy with `-D warnings` and the format check pass in the copy. One changed expectation, the usage line in `crates/cli/tests/cli/table.rs`, needed because the second argument became optional. All files are on the widened list. `comment/private.rs` and `sync/there.rs:65-89` read the marks alike, line for line, but for the error type; what follows differs only in depth (finding 8).

## Out of scope

Nothing was added that the packet does not ask for.

## Questions

- Finding 1: is a session of mixed scope to be treated as private in the comment?
- Finding 2: does the real GitLab give short pages before the last?
- Finding 3: may the pipeline's number be used for another project?

## What I ran, and what I did not

Run in a copy (`.work/_scratch/audit-m510a/copy`): core `forge_comment_properties` 10, `forge_comment` and `forge` 28; render `comment` 7; cli filter `forge` 1; host filter `forge` 12; e2e `forge_comment` 13, `forge` 28; all passed. Eleven breaks by hand in `keeping.rs` and `mark.rs`, restored, checksums compared. Six probe scripts with the built binary, stand-ins and made-up data under `mktemp`.

Not run: `scripts/gate fast` as a whole, the rest of the test suite, `gate full`, `cargo mutants`, `nix build`, the TLA+ models, a SHA-256 repository or the old Git with `forge comment`, `curl` in my own probes (the e2e tests have it), real forges. What I say of the real GitHub and GitLab is from memory. `git register purge` does not exist yet, so tombstones are covered by the unit test only.

One loop of tests was too slow on this machine; I stopped it by its two process IDs, both mine. Nothing of mine still runs, and my trial repositories are deleted. The copies stay under `.work/_scratch/audit-m510a`.
