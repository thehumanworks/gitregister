PACKET: M5-10a-forge-comment
STATUS: ready to land (2026-12-28). Points 1 to 10 and 12 to 39 are built; point 11 waits for `purge`.
REQS: REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, REQ-PRIV-004, REQ-SYNC-001, REQ-NFR-004, REQ-NFR-008

# Hand-over by the lead of piece A

Branch `claude/project-thread-fsqt7z`: the paused work, joined with `main` up to `6a66a39`. This section is what counts where an older section below says something else.

## The passes (D98)

Three were allowed and two were made.

1. **The work up to the pause** (parts A to D, below). On Linux its gate and end-to-end package ran here for the first time: no test of `forge comment` or `sync` failed.
2. **A fresh agent on that checkpoint** ("Second pass", below). It corrected two small faults of the command, one in the count of tombstones and one in the text of `--dry-run`, and added two tests that were missing. The rules of the decision did not change. I read its whole diff and ran its tests again.

After it I made one change of one sentence, which the architect decided. I made no third pass: the second found nothing in the rules, and the change after it is small and has its own tests.

## Changed after the second pass

**The advice where nothing need be missing** (`way_past` in `crates/cli/src/forge/comment/page.rs`). After `private` and then `allow`, the comment has as many records as the clone, so it was left with "`fetch` can bring more", and `fetch` never helped. It now ends with "Delete comment 4712 on pull request 7 and run this command again to put this clone's text there now."
- It is left out when the sentence about what the comment shows asks for the same deletion already.
- `--json` did not change: `left`, `found.id` and the equal `records` say it.
- Tests: `after_allow_the_comment_can_be_made_again` (both forges; the advice is followed and the lines of the session come back), `a_deletion_is_asked_for_once` (red with the condition taken out), and `clones_with_as_many_records_do_not_take_turns`, which has the new sentence.

**One test outside the packet's files.** `a_lineage_is_shown_and_repaired_at_every_step` (`tests/e2e/tests/reading.rs`) failed here every time. On a fast machine the pick fell in the second of the original and gave the same commit, with its link. It waits for the next second now. This is on `main` already (`31bf49c`).

## Evidence, all on Linux, on commit `1c1282c`

| Check | Result |
|---|---|
| `scripts/gate fast` | `RESULT: PASS` (06:21 to 06:33 UTC, no edit before or during it) |
| `cargo build --workspace && cargo test -p e2e --no-fail-fast`, without root's way past file modes | 480 passed, none failed; `forge_comment` 43, `forge` 28 |
| `nix build` | **fails** in the four tests of the cli target that packet M7-4b names, and in no other: 1,032 of 1,036 passed there, and every end-to-end target before it |
| `a_tombstone_counts_whatever_else_is_read`, `a_dry_run_writes_nothing` and the new tests of the core | pass in the runs above |

- The four are `held::a_test_that_panics_leaves_no_program_behind`, `hook::message::the_message_file_keeps_its_mode`, `install::by_hand::init_takes_its_lines_away_beside_a_call_that_was_added_by_hand` and `install::somebody::a_hook_keeps_its_arguments_and_its_input`. **The first still fails with `procps` in the package's check inputs** (`6a66a39` is in this branch), so M7-4b has to look at it again.
- The same gate at 05:49 was red, by my own doing: I had stopped a run in the middle of a compilation, and the half-written incremental files did not link. With `target/debug/incremental` deleted it passed.

**By hand**, with the built binary, two clones, a real bare repository behind a stand-in for `ssh`, and a stand-in for `gh` on `github.test`:
- A dry run wrote nothing. The first run created the comment and the second found it unchanged.
- The second clone shared, fetched, added a session and replaced the text.
- The first clone then had fewer records and was told to fetch. After `fetch` and another run the text was its own. The second pass had not tried this.
- With the session private a new comment showed only its digits. After `allow` the new sentence came. The comment was deleted, and the next run put the lines back.
- The prompt's text was in nothing that the stand-in received.

## Not verified

- A real GitHub or GitLab. The live trial on the owner's scratch project is still owed and needs the owner's Mac.
- macOS, since the pause. The full gate, `cargo-mutants` and TLC on the configurations of the full gate.

## Known gaps, for STATUS.md

- Until M4-7, `sync` does not send the withdrawal of a private session, so the number of records can be one higher than what the remote has.
- `forge comment` asks no remote. When the remote for commits does not answer, it can count a withdrawal that `sync` then cannot send.
- A forge that sends a full page with a `Link` header that names no page counts as having no further page.
- `include` in a pipeline was never tried on a live GitLab.
- A run that created its comment and then cannot list the comments again ends with status 2 and does not say that it created one. The next run finds it.
- `crates/host/src/forge.rs` has 669 lines and could be split.
- Point 11 waits for `purge`.

## For the architect

**ARCHITECTURE §5.11**, in place of "Otherwise the numbers are equal, and it says that `fetch` can bring more: nothing need be missing, because the text can be that of a clone that holds a session back and shows its digits (DECISIONS D95).":

> Otherwise the numbers are equal, and it says that `fetch` can bring more, and that deleting the comment on the request and running the command again puts this clone's text there: nothing need be missing, because the text can be that of a clone that holds a session back and shows its digits, or this clone's own from before `allow` (DECISIONS D95).

**DECISIONS D95 point 4**, at its end:

> Where nothing surely lacks, the sentence also names the deletion of the comment as the way to this clone's text, because after `private` and `allow` no `fetch` brings a record more. Two clones with as many records can each be told so; a person has to do it, so nothing loops by itself (2026-12-28).

**FORMATS §8**: a plain `created` has `createdId`. I read "there when this run created a comment that stays and that `found` does not describe" so, and it needs no change. One case is not in the text. For after "and is its ID as the forge gives it":

> (also when the forge does not list the comment yet, or somebody deleted it at once)

**`verification/models.txt`, `required.txt`, `mutants-accepted.txt`:** nothing.

---

# Second pass

2026-12-28, a fresh agent on the checkpoint `b8bc138`, on Linux. I read parts A to D against §5.11, FORMATS §8, D91, D95 and the model, broke the rules one at a time, and used the program by hand. I found two faults and two missing tests, and I fixed them. The rules of the decision (`crates/core/src/forge`) did not change.

## What I found and changed

**1. The number of records depended on how much of the ledger the run had read.** `sync` sends a tombstone of a held session to a remote that has any record of that session, about whatever commit (§5.5). The comment read of the remote's copy only what the request is about, unless a comment on the page made it read everything.
- **To see it before the fix:** the remote has a link of session S to a commit outside the request. A message of the request names S, S is private and has a tombstone here. `forge comment 7 --dry-run --json` says `records` 1. With a comment on the page that a person changed, it says 2.
- **What it does to a person** (from reading, not tried): a run writes its text with the larger number, the next run counts one fewer and leaves that text, with advice to delete it. No clones take turns, because a larger number is left.
- **Fix:** `known.rs` reads the whole copy of each remote when a session that is held back has a tombstone. Nothing else is read more often. The known gap about this in part D is closed.
- **Test:** `a_tombstone_counts_whatever_else_is_read` (end to end, red before).
- No command makes tombstones yet; `purge` will.

**2. `--dry-run` promised a write that would not come.** Where the comment has the text already, or is left, it said "Nothing was written. The same command without --dry-run writes." It says "Nothing was written." there now. The second sentence stays when a comment would be created, replaced or deleted. `page.rs`; test: `a_dry_run_writes_nothing` (wider, red before).

**3. A rule without a test.** "New comments are learnt on the way back alone" could be taken out of `keeping.rs` and all 66 tests of the core passed. Without it a run says `unchanged` about a comment that somebody deleted between the two readings, and no comment is there. The code was right. New: `a_comment_that_goes_between_the_two_readings_is_not_there` (core).

**4. The advice, followed to the letter.** `the_advice_to_delete_works` (new property) does in the small forge what the end of a run says. After the named comments are deleted and the command has run again, no unchanged text shows anything of a session that the clone holds back, and the text of the clone is there or a text for which other advice is given.

## What I tried and found right

- **The two ways of reading the ledger.** I made a program that always reads everything, and compared its whole `--json` with the built one on 400 random states (4 sessions, 5 commits, links, withdrawals, entries, tombstones of both kinds, a newer format, a remote with a part of it, a changed list of commits, changed texts, one or two sessions held back): no difference. The checkpoint differs in 2 of the 400, both the fault above. The end-to-end tests of `forge comment` also pass when the clone's own ledger is always read whole.
- **What `shown.rs` reads out of a text:** words that look like a line inside the model's name, other line ends, a line cut short. A cut text ends at a commit, and white space at a line's end cannot change what is read, because no line ends with a link.
- **Which capture:** the one that `session_facts` shows, which only the ledger decides. By reading, a purged, scrubbed or never captured session, or one with an entry of a newer format only, has none.
- **The digits of a held session:** nothing beyond them in the body, the sentences or `--json`. The errors name no session.
- **`createdId`, `isOfThisRun`, `found`, `showingHeld`, `deleted`** on every path, by reading, with the exception under "Needs a decision", point 2.
- **The code against `Decision`, `Newer`, `Removal`, `After`, `Makes` and `Lands`** of the model: the same steps.
- **By hand**, with the built program and a stand-in for `gh` on `github.test`: created, private, shared and then private, two and three comments, a newer format, a changed text, `allow`, and a SHA-256 repository.
- **Cost, measured with 10,000 sessions** (20,000 records in one pack, the stand-in included):

| Run | Seconds |
|---|---|
| The request's part of the ledger | 0.11 |
| The same with a held session and a remote | 0.11 |
| The whole ledger | 0.76 to 0.81 |
| `sessions`, for comparison | 1.5 |

  I changed nothing for it. The whole copy of a remote, after fault 1, was not timed by itself.

## Evidence

- gate: `scripts/gate fast` with `setpriv`, once, after the last edit of code and tests, on Linux: `RESULT: PASS` (12 minutes; only this report was written after it)
- Filtered, all without root's way past file modes (`setpriv`), so the rows of `shared_with.rs` for unreadable files checked what they name: core `forge_comment` 42 (41 before) and properties 26 (25), render `comment` 8, cli `forge::`, `sync::`, `table::` and help 123, e2e `forge_comment` 41 (40) and `forge` 28. Clippy over the workspace, the format check and the four `scripts/qa` checks pass.
- The new property with 200,000 cases for each of its three starts: passed (217 s). The others did not run again so, because no rule changed.
- **Mutations: 55 by hand in a copy, 50 killed.** One of the 50 lived until the new test (finding 3). Of the other five, three only read more and change no output (the whole ledger always, all of a remote for any tombstone, sharing asked with nothing held back), and two were bad mutations of mine (an arm that is never reached, and one that did not compile).
- The changed lines, each broken: the tombstone rule in `known.rs`, and the three cases of the dry run in `page.rs`; each turned its test red.

## Not verified

- The whole end-to-end package on this tree, a real forge, `cargo-mutants`, the full gate, TLC, macOS.
- `fetch` followed by hand: the stand-in has no Git remote behind it.
- Loose objects in the cost trial.

## Known gaps

Those of part D stay, but for the tombstone and the cost, which was measured. One more: a run that created its comment and then cannot list again ends with status 2 and does not say that the comment was created. The next run finds it.

## For the architect

**Needs a decision**

1. **After `private` and then `allow`, the advice leads nowhere.** S is at a remote, the comment was made while S was held back (digits only), then `allow S`. The clone has as many records as the text, so the comment is left with "'gitregister fetch origin' can bring more, and then this command replaces the text". Nothing is missing, and the lines of S come back only with a new record. D95 lists "a clone that stops holding a session back" as not modelled. I would name the way out in the third case. For §5.11, in place of "it says that `fetch` can bring more":

   > it says that `fetch` can bring more, and that deleting the comment on the request and running the command again puts this clone's text there

   The cost: two clones could be told to delete each other's text. Nothing loops by itself.
2. **`createdId` of a comment that the forge does not list.** The text says "but GitHub does not list it"; the document has `createdId` as for any other. FORMATS §8 says "a comment that stays". I left it, because the list can be late. If it is to stay, for FORMATS §8 after "and is its ID as the forge gives it":

   > (also when the forge does not list the comment yet, or somebody deleted it at once)

**For `docs/plan/STATUS.md`:** nothing beyond the usual line for the packet.

---

STATUS at the pause: paused by the owner. Part D (points 33 to 39) is written and passes the filtered tests on macOS; the Linux gate and the end-to-end package have not passed. Point 11 waits for `purge`.
REQS: REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, REQ-PRIV-004, REQ-SYNC-001, REQ-NFR-004, REQ-NFR-008

# State at the pause (2026-12-28)

**Finished and checked on macOS, after the last edit:** the code and tests of points 33 to 39.
- Filtered tests of core, render, cli and e2e, clippy over the workspace, the format check, and `scripts/qa/{deps,forbidden,perimeter,req-trace}.sh`. The numbers are under "Evidence" of part D.
- The 200,000 cases of every property, the mutations by hand, and a trial with the built binary against a stand-in. The trial and the 16 mutations of render and cli ran before the last edit, which changed only the core's tests (`small_forge`).

**Changed and not yet checked:** nothing of part D has a result on Linux. The rest of the workspace's tests did not run after part D, on either system.

**Half done:** no file. Only the two Linux runs and the hand-over are missing.

**Running when I stopped:** `scripts/remote -- scripts/gate fast`, asked for at 01:24. It waited for its turn until some time between 02:02 and 02:12 and had printed no result of any step at 02:42. I stopped its local process (66145); `scripts/remote` then said "the command on the build machine was stopped too". I did not look at the build machine. Nothing else of mine runs.

**Where things are:** the copy is `.work/accept-m510a`, base commit `2e296b5`. Parts A to C2 are staged there and part D is not, so `git diff` shows part D, without its three new files, which Git does not track yet:
- `crates/core/src/forge/shown.rs`
- `crates/core/src/forge/way.rs`
- `crates/cli/src/forge/comment/known.rs`

**A patch of the copy must include these three**, or it does not build. My scripts are in `.work/_scratch/m510a/`: `mut5.py` (mutations; it changes files and puts them back) and `d-hand.py` (the trial).

**The next three steps:**
1. From inside the copy, with no edit in between: `scripts/remote -- scripts/gate fast`. The cli test `install::rewritten::commits_that_wait_for_a_transcript_pass_the_session_on` failed once under load in part C2.
2. Then `scripts/remote -- nix develop -c sh -c 'cargo build --workspace && cargo test -p e2e --no-fail-fast'`. The build has to come first, because `cargo test -p e2e` does not build the binary.
3. Put both results under "Evidence", correct the STATUS line, and hand part D over for its audit. The specification for it is that of the main tree (D95, §5.11, FORMATS §8); the copy's is older.

---

# Part D

## What changed

**33, a link of any commit.** `Holding::alone(ledger)` takes no list of commits. It gives every link and capture of a held session in the ledger that it gets which no remote has.
- The command asks first what the comments of its own name (`Making::named`). When that is more than the request has (a commit or a session that is not among its own, or a text that a person changed), it reads the whole ledger once. Otherwise it reads the part for the request, as before.
- The sessions of those comments are judged held or not like those of the request, and the remotes are asked about their commits too. This is in the new `crates/cli/src/forge/comment/known.rs`.

**34, the capture.** A line now reads `` `my-agent`, `some-model-5`, session `b965fd6db9ae`, capture `15a492cb6ec9`, agent link of ... ``.
- A session that is only named in the message has it too, when this clone has a capture. A purged, scrubbed or never captured one has none.
- `shown_links` is now `shown_in` in the new `crates/core/src/forge/shown.rs` and gives links and captures. **It does not give provider and model**, as the packet has it: they are no sign, so nothing would read them.
- The help page lists the capture among what `comment` sends (`table.rs`).

**35, a changed text** goes when the first 12 digits of a held session stand anywhere in it and this clone alone has a link or a capture of that session. A changed text without them is treated as before.

**36, the advice.** `End::way_past` in the new `crates/core/src/forge/way.rs` tells the three cases apart, and `End::newest_left` says which comment they are about. The words:
1. "Run 'gitregister fetch origin' to get the others, and then this command again." (as before)
2. "It can be this clone's own text, from before it held back a session of these commits. Delete comment 4711 on merge request 7 and run this command again."
3. "That need not mean that this clone lacks one. 'gitregister fetch origin' can bring more, and then this command replaces the text."

In case 2 the second sentence is left out when the sentence about what the comment shows names the same comment, because that one asks for the same deletion.

**37, the small forge.** As the packet says. Besides:
- What a text shows is now read from its words and not from the records it was made from.
- **Each clone has a withdrawal of its own now.** Both had the same one, and that made `the_last_run_wins` fail in the 200,000 cases (seed 10237): the clone that took its text off seemed to have the withdrawal of the other clone. Two clones cannot make the same record without a remote, so the fault was in the test's world and not in the rule.
- That showed a second mistake in the test's own count (`Knows::counted`): it let a withdrawal go to a remote that has only another withdrawal. §5.5 asks for a link there, and so does the code.

**38.** The sentence says "a remote has it, or another clone wrote the text from a record that this clone does not have". The case of `c2.py`, part g, is one of three in `a_link_of_a_commit_that_left_goes`: the text goes, so the sentence is not printed.

**39.** (a) The three tests. (b) `createdId`. **I read FORMATS §8 by its words, so a plain `created` has it too**: that comment stays, and there is no `found`. D95 point 5 speaks only of one that stays beside another. (c) See the known gaps.

## Evidence

- gate: **no result.** `scripts/gate fast` on Linux was stopped at the pause before it printed a RESULT line
- **The whole end-to-end package on Linux was not started**
- macOS, filtered: core `forge_comment` 41 (36 before) and properties 25 (21 before), render `comment` 8, cli `forge::`, `sync::`, table and help 127, e2e `forge_comment` 40 (35 before) and `forge` 28; clippy over the workspace without a warning
- **200,000 cases of every property**, on the final rules and tests: passed (17 minutes). The first run was red, see point 37.
- By hand, with the built binary and the auditor's stand-in for `gh` (`.work/_scratch/m510a/d-hand.py`, hosts under `.test`): cases A and B and the edited text of the part B audit, part g of `c2.py`, the three ways of the advice, `--json`. Each did what §5.11 says.

**Tests first.** Red before the code: the core tests of the capture and of the changed text, and the renderer's. **Not red first:** the end-to-end and cli tests, and the property tests, which I ran only after the core rules were in. The mutations below stand in for that.

**New tests by name:** `a_link_of_a_commit_that_left_goes`, `an_entry_that_only_this_clone_has_goes` and `another_clones_entry_is_left` (each in the small forge and end to end), `an_edit_by_hand_does_not_stay` (wider, and end to end), `fetch_is_advised_only_when_a_record_is_missing`, `what_a_remote_has_of_a_commit_that_left_stays`, `the_document_names_the_comment_that_the_run_created`, `state_files_that_cannot_be_read_are_a_no`, and unit tests in core.

**Mutations by hand: 38, of which 37 killed.** The 22 of the core ran again after the last edit, in a scratch copy. The 16 of render and cli ran before the change of the withdrawals in the small forge, which their tests do not use.

| Part | Mutations | Killed by |
|---|---|---|
| 33 | links of the first commit alone; a second comment is spared; the whole ledger never read; sessions of the comments not judged; remotes not asked about the other commits, or the other sessions | core, properties, e2e |
| 34 | captures no sign; known by the session alone; also when a remote has it; of any session; no entries; a line with only a capture shows nothing; no capture in the line; wrong digits | core, properties, render |
| 35 | changed is no sign; every changed text goes; an unchanged text too | core, properties |
| 36 | as many counts as more; the comment's number instead of all records; never case 2; holding any session; the oldest text; the deletion said twice | core, properties, e2e |
| when to read the whole ledger | commits, sessions, changed texts not looked at; only whole runs of digits; a newer format read | `what_the_comments_name` |
| 39 | `createdId` never, always, only beside, only alone; the first that stays is named; `state/remotes` a yes; the remote for commits must allow a push; what cannot be read a yes | cli, the table |

- The one that survived turns the order in which "This run created" looks for its comment, which changes nothing. The one that names the first comment that stays is killed.
- One survived at first: a comment of a newer format counts as changed. It is left before that is asked, so no behaviour changed; `Mark::is_changed` has assertions of its own now.

## Not done, known gaps

- **`sync` learns these only when it asks a remote, and `forge comment` asks none**, so the comment counts a withdrawal that `sync` then cannot send: the remote for commits does not answer or is no repository; the remote itself does not answer; its ledger is gone there; `protocol.file.allow=never`.
- **Until M4-7 `sync` does not send the withdrawal of a private session**, so the number can be one higher than what the remote has.
- **The whole ledger is read** after a push that took a commit away, while another clone's text shows a session that this clone does not know at the request, and while a changed text stays. I did not measure it on a large ledger.
- **The tombstone of a held session** that a remote knows only through a commit outside the request counts only when the whole ledger was read. The number is then one lower in the other runs. This was so before; no command makes tombstones yet.
- A changed text is searched for the digits as gitregister writes them, in small letters.
- If a user may read every file (root), the rows and the new test with a closed file or directory check the open state.
- Not run: `cargo-mutants`, the full gate, a real forge, TLC.

## Needs a decision

None. If a plain `created` should not have `createdId`, it is one condition in `page.rs` and two tests.

## Out-of-scope observations

- After case 2's advice a clone can delete the newer text of another clone: with a held session of its own it cannot tell whose text it is. The other clone's next run puts it back. The specification accepts this ("it can be"); the guide could say it.

---

STATUS: done (part C2: points 27 to 32). Part D (findings 1, 2 and 6a of the part B audit) is not built. Point 11 waits for `purge`.
REQS: REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, REQ-SYNC-001, REQ-NFR-004

# Part C2

## What changed

**27 and 28, one function.** `would_send(machine, layout, remote) -> bool` in `crates/cli/src/sync/gate.rs`. `forge comment` calls it, and `crates/cli/src/forge/comment/shared.rs` is gone.
- It is the gate of `sync` itself (`Run::gate`), and after that the three things that stop `sync` later, before it reaches a remote: the state files (another name, a link), a `trusted` file that cannot be read, and a remote for commits that the configuration does not let anybody use.
- The gate could not take these three in without changing `sync`: `sync` meets them after the gate, in its own order and with its own words. So `would_send` calls the functions that `sync` uses for them, `may_use_files` and `last_known` in `receive.rs`, and `Transport::remote` for the remote for commits.
- `sync` changed in one place only: the first lines of `Run::receive` are now the function `may_use_files`, which `receive` calls first. `gate` is a public module. **No test of `sync` was changed, and all of them pass.**
- What cannot be read is a no, and `forge comment` goes on. That also holds when the sharing states cannot be read, because `sync` sends nothing then.
- Test: `the_comment_and_sync_agree_on_who_is_shared_with` in the new `crates/cli/tests/cli/sync/shared_with.rs`. It has 28 of the auditor's 30 states as a table, each with the answer of `sync up --dry-run` and the number of records in the comment (red before, at the unreadable consent file).
- The other two states have tests of their own: `a_remote_for_commits_that_does_not_answer_is_not_noticed` (the one difference that is allowed) and `neither_uses_state_files_behind_a_link` (`state/remotes` itself is a link, and both commands refuse).

**29, the missing tests.** An invalid level, an invalid `commits`, links in the state directory and two push URLs are rows of that table. The form for two comments is in `the_comments_that_show_a_link_of_a_held_session_are_named` (end to end, both forges).

**30, which comment.** `End.showing_held` has the IDs in rising order in place of the count. The sentence says "Delete comment 4711 on pull request 7 ..." or "Delete comments 4711 and 4720 on ...", and the counts before it stay. IDs are printed without commas, as the forge shows them. `--json` always has `showingHeld`. `the_comment_lists_every_commit` compares the members of the document whole, so it got the new one.

**31, a comment of a newer format.** "This version cannot read it, so it cannot say whether it shows a link of a session that this clone holds back." Beside others it names the comment: "cannot read comment 4720, so it cannot say whether that one shows ...", or "comments 4720 and 4721 ... whether they show ...".
- It is said also when this clone holds nothing back at the commits of the request, because the comment can show a session of another commit.
- With several comments it stands on the last line about them, after the other sentences.

**32, a comment that this run created and then left.** "The comment on pull request 7 of ..., which this run created, was left as it is: ...", and `found.isOfThisRun` is true. When the run is about another, newer comment, and its own stays beside that, the text ends with "This run created comment 8." `found` is the other comment then and has no `isOfThisRun`. That second sentence is mine: the packet does not name this case.

The help pages did not change.

## Evidence

- gate: `scripts/gate fast` on Linux, started 21:50 after the last edit of code and tests: `RESULT: PASS`
- **The gate before it, started 20:05 on the same tree, was red.** One test of 1,034 of the cli failed: `install::rewritten::commits_that_wait_for_a_transcript_pass_the_session_on` (`rewritten.rs:125`, 4 events waiting after `drain`, 0 expected). Alone it then passed 5 times on Linux and 3 times on macOS, and in the second gate. The drain, the hooks and `show` use nothing of `sync` or `forge`. Four gates shared the machine and the cli tests took 85 minutes, so I take it for load; I did not find the cause.
- The whole end-to-end package on Linux after it, from the same tree: 472 passed, none failed (471 before, and one new one)
- macOS, filtered: core `forge_comment` 36 and its properties 21, render `comment` 8, cli `sync::` 99 (all of `sync`, the three new ones among them), cli `forge::` 4, e2e `forge_comment` 35 and `forge` 28, clippy over the workspace without a warning.
- Red before the code: 4 end-to-end tests, 2 cli tests of `forge comment`, and the table. `neither_uses_state_files_behind_a_link` and `a_remote_for_commits_that_does_not_answer_is_not_noticed` hold what was so already. The first of them failed once, by a mistake in the test.
- **Not run:** the 200,000 cases (the rules of the decision did not change, only what is reported of it), `cargo-mutants`, the full gate, a real forge.

**Mutations by hand: 18, all killed at the end.** One survived at first.

| Point | Mutation | Killed by |
|---|---|---|
| 27 | what cannot be read is a yes | the table |
| 28 | taken out, one at a time: the state files, `trusted`, the remote for commits, the gate's answer, two push URLs in the gate | the table, each |
| 28 | `receive` does not look at the state files | the table |
| 30 | the IDs are not sorted | survived; `every_comment_that_stays_is_looked_at` has three comments now, and kills it |
| 30 | the IDs of all that stay; none in `--json`; "it" for several | core, cli and end-to-end tests |
| 31 | nothing said; not for the comment that the run is about; the form for one used for two | `a_comment_of_a_newer_format_is_left`, `the_comments_that_show_...` |
| 32 | not in the text; true for a comment of another run; the one beside is not told; `created` is lost | the two cli tests of `forge comment` |

## Not done, known gaps

- **A remote for commits that does not answer** cannot be noticed without the network: the comment counts the withdrawal, and `sync` says `unreachable`.
- **Until M4-7, `sync` does not send the withdrawal of a private session**, so the number of records in the comment can be one higher than what the remote has (finding 4). In the table "`sync` would send" therefore means that it says `nothing to send`, and not that it lists the withdrawal.
- **Finding 5** goes with part D: "a remote has it, or another clone wrote it" can still be untrue when this clone wrote the line.
- If a user is allowed to read every file (root), the two rows with a closed file or directory check the open state.

## Needs a decision

None.

## Out-of-scope observations

- `install::rewritten::commits_that_wait_for_a_transcript_pass_the_session_on` can fail on a machine under load (see "Evidence"). It expects an empty queue right after one `drain`.

---

STATUS: done (part C: points 21 to 26). Findings 1, 2 and the edited text of finding 6 are not built; they wait for part D. Point 11 waits for `purge`.
REQS: REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, REQ-PRIV-004, REQ-SYNC-001

# Round 2, part C

## What changed

**21, the sentence for every comment that stays.** `Decision` and `End` have `show_held: usize` in place of `shows_held: bool`: how many of the comments that keep their text show a link of a held session. The first one counts unless this run replaces it, and so does every second one that stays. The sentence is printed once, at the end of the last line about the comments.
- Beside a second comment "It shows" would not say which, so there it is "One of them shows a link ... Delete that comment on pull request 7 ...", or "2 of them show ... those comments ... them". These two forms are mine; with one comment the words are those of the packet.
- Tests: `every_comment_that_stays_is_looked_at` (core), `the_first_of_two_that_stay_shows_a_link_of_a_held_session` (end to end, both forges, red before; it also walks the way out).

**22, the true words.** As in the packet; `<request>` is "pull request 7" or "merge request 7". Tests: `a_private_session_that_was_shared_stays_on_the_page` (its expected sentence changed; red) and `the_link_that_another_clone_shows_need_not_be_at_a_remote` (the auditor's case D; red).

**23, the line about two comments after `created`.** `two_stay_after_the_run_created_one` in `crates/cli/tests/cli/forge.rs`: when the run creates its comment, the session is marked private and a newer second comment appears. The line was there already, so the test was green at once; the mutation "no such line after `created`" turns it red.
- Beside it, `the_comment_that_the_run_created_shows_a_link_of_a_held_session`: the same with the link at a remote. It was green at once too.

**24, a withdrawal or a tombstone counts only when it goes.** `Holding.remotes` has a `RemoteCopy {ledger, is_shared_with}` for each remote. What a remote has counts as before, shared with or not. A `Void` or a tombstone that no remote has counts only for one that is shared with.
- The new `crates/cli/src/forge/comment/shared.rs` asks what the gate of `sync` asks: level, consent, URLs, the remote for commits, a link in the state directory, and whether anything may be pushed there. Nothing goes over the network, and it is asked only when a session is held back.
- Tests: `a_withdrawal_counts_only_when_it_goes` (core), `a_withdrawal_counts_when_the_remote_is_shared_with` (end to end, red: 2 for 1; case J, then a tombstone, a changed push URL, a mirror, and `share origin none`).
- `a_clone_that_holds_back_counts_as_another_does` now also draws whether the remote is shared with.

**25, a head over 64 KiB.** `ForgeError::HeadTooLarge`: "the headers of an answer of <host> are larger than 64 KiB, so it was not read. ..." `headers_have_a_limit` expected `TooLarge` for a head and expects this now, for the forge's own program and for `curl`. A body over 16 MiB stays `TooLarge`.

**26, the excuse of row 47.** `Field.taken_off` is kept by clone, and `has_the_last_word` excuses only runs of other clones of that account that had ended before the take-off. Without any excuse the test still fails.

**Prepared for part D: a list of commits that changes.** The small forge has three lists: one commit; a second one comes; the first leaves and a third comes. An ordinary link belongs to the third commit, so two texts of the last list can differ in number. `World.loses` switches it.
- It is on in all worlds without a held session, and they pass.
- It is off in the two worlds with one, because the rule of today is known to be wrong there (finding 1). Switched on, the 4,000 random cases still pass, so **part D needs a start of its own**. A trial start (the comment with the held link is there, the list has changed, a second comment of the new list has a newer text) fails at seed 0 with today's rule. I did not leave it in the tree.

## What `alone` and `shown_links` would need for an entry's words

- `shown_links` cuts a line at ``, session ` `` and drops what stands before it. It would have to give the provider and the model of each line too, as the renderer writes them, that is with the characters that it replaces.
- `alone` would need the entries of held sessions that this clone has and no remote has, and the words that the renderer makes of their provider and model. They have to come from the function that writes the line, as `write_link` does for links, or a model name with a replaced character would not be recognised.
- The provider alone says nothing, since it is part of the session key. Only the model comes from the entry.
- The existing test `the_name_of_the_model_alone_is_no_reason` says the opposite of finding 2 for one case: a model of an entry that this clone does not have. It should stay true.
- For finding 1, `alone` would need the links of held sessions for any commit. The command reads only the part of the ledger about the commits of the request, so it would have to read the links of the held sessions as well.

## Correction to the report of part B

It says that a text edited by hand is "replaced, or deleted as a second one, whatever its lines show". That is untrue beside a newer second comment: then nothing is replaced and the edited first one stays (the auditor's finding 6). Part D changes it.

## Evidence

- gate: `scripts/gate fast` on Linux, started 17:51 after the last edit: `RESULT: PASS`
- The whole end-to-end package on Linux after it, from the same tree: 471 passed, none failed (468 before, and three new ones)
- macOS, filtered: `forge_comment` of the core 36, properties 21, `comment` of the renderer 8, `forge::` of the host 15, `forge::` of the cli 3, `forge_comment` end to end 34, clippy over the workspace without a warning. `forge` end to end 28 passed before the last edits, which were in the printed page, a doc comment and tests.
- **200,000 cases** after point 26: the 21 properties pass in 463 seconds, and `a_clone_that_holds_back_counts_as_another_does` in 6. The rules did not change after that run.

**Mutations by hand: 19 different ones, all killed at the end.** One survived at first.

| Point | Mutation | Killed by |
|---|---|---|
| 21 | only second comments are counted, not the first | 2 core tests |
| 21 | the first one counts also when it is replaced | `every_comment_that_stays_is_looked_at` |
| 21 | the newest second one is not counted | the same |
| 21 | the sentence is not printed | `the_first_of_two_...` |
| 21 | the sentence stands on the first line | survived; the test now pins the place, and kills it |
| 22 | "a remote has it" alone | 2 end-to-end tests |
| 23 | no line about two after `created` | `two_stay_after_the_run_created_one` |
| 24 | a withdrawal counts for any remote; the same for a tombstone | 2 core tests each |
| 24 | what is at a remote counts only when it is shared with | 3 core tests |
| 24 | a link is "alone" when only a remote that is not shared with has it | `which_links_only_this_clone_has` |
| 24 | in the shell: always shared with; a changed consent is enough; a mirror is not looked at; never asked | `a_withdrawal_counts_when_the_remote_is_shared_with`, each |
| 25 | `TooLarge` for a head, own program; the same for `curl`; the wrong number | `headers_have_a_limit`, each |
| 26 | no excuse at all | `the_last_run_wins` |

`cargo-mutants` was not run.

## Not done, known gaps

- Three conditions in `shared.rs` have no test: a level or a `commits` setting that is not valid, a symbolic link in the state directory, and two push URLs. The code is there because `sync` refuses the same.
- `shared.rs` repeats conditions of `crates/cli/src/sync/gate.rs`, which I may not edit. If the gate gets a new condition, this file does not follow. A shared function would be better.

## Needs a decision

None for part C.

## Out-of-scope observations

- A run that creates its comment and finds in its second look that the comment stays as it is reports `left`, not `created` (built so in part A). The reader is not told that this run created it.

---

STATUS: done (part B: points 7, 8, 9, 10 as changed, 16 to 20). Point 11 waits for `purge`.
REQS: REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, REQ-PRIV-004, REQ-LINEAGE-004

# Round 2, part B

The three auto-merged files (`crates/cli/src/lib.rs`, `crates/cli/src/table.rs`, `crates/cli/tests/cli/table.rs`) differ from my part A only by the added `why`. Nothing of mine is lost.

## What was built, and its tests

"Red" is the first run of the end-to-end tests against the binary of part A: 10 of 30 failed. A 31st, `a_record_of_a_newer_format_counts_when_a_remote_has_it`, was written after the code; the mutation "read only for held sessions" turns it red. The tests in the pure crates were written with new types, so they could not compile before the code; what shows that they bite is the table of rules taken back.

**7, where a list ends.** `register_core::forge::question::goes_on` is the one rule: what the answer says of a next page, and without any `Link` header whether the page is full. `forge comment` uses it for the comments (`keeping.rs`), and `Questions::list` in `crates/cli/src/forge/ask.rs` for every other list: the commits of a request, and both lists of `forge sync` (the requests of a commit, the commits of a request).
- The host gives `has_next: Option<bool>`. The address in the header is dropped where it is read. `curl` is asked for the head (`include`), and its output without a head, or with a last head whose status is not the one of `write-out`, is "an answer that gitregister does not understand".
- Heads together have a limit of 64 KiB beside the 16 MiB of a body, so an answer is at most 16 MiB and 64 KiB. An existing test asks for the full 16 MiB of body whatever the headers are, and it stays as it was. Over the limit it is refused like an answer that is too large.
- Host tests: `a_link_header_says_whether_a_page_follows`, `the_head_before_the_real_one_is_left_out`, `headers_have_a_limit`.
- End to end: `a_page_that_is_not_full_is_not_the_last` (red; both forges, own program and `curl`), `a_forge_that_says_nothing_of_pages` (green at once, it holds the old rule).
- `forge sync`: `sync_reads_on_after_a_page_that_is_not_full` (red) holds the rule for its two lists. It stands in `tests/e2e/tests/forge_comment.rs`, because `tests/e2e/tests/forge.rs` is not in the file list. The case without a `Link` header is held by two tests that were there: the history test (a list that is asked for up to its hundredth page) and `a_commit_with_too_many_requests_is_refused`.

**8, what a page says counts, and a newer second comment stays.** The rules are in `keeping.rs` (`Reading::learn`) and in the new `decision.rs`. Tests: `a_newer_second_comment_stays` in the core and end to end (red), `the_created_comment_changes`, `seed_128999_the_created_comment_is_taken_over`.

**9, the property tests**: 21 over sequences of runs and one over ledgers (point 19), at 4,000 cases each, over a new small forge (`crates/core/tests/small_forge/`). Numbers below.

**16, what counts of a held session.** `Holding::counts` in the new `held.rs`, and `Stamp::count`. Your two tests by name are `an_entry_that_is_shared_for_another_commit_does_not_count` and `an_entry_counts_when_the_link_is_shared_or_a_message_names_it` in the core; end to end both are in `an_entry_that_a_remote_has_for_another_commit_does_not_count` (red), with the second clone that replaces the comment. **A tombstone follows the same branch as an entry**: one loop over the two classes, for the sessions that are named.

**17, equal numbers and `text=`.** Tests: `clones_with_as_many_records_do_not_take_turns`, `a_text_that_was_changed_by_hand_is_replaced` (both red).

**18, a link that only this clone has goes.** Tests: `the_comment_lists_every_commit` (red), `a_second_comment_with_a_link_of_this_clone_alone_is_deleted`, `a_newer_second_comment_stays_beside_one_that_is_replaced` (red). The three rules nearby are `a_line_that_only_names_the_session_is_not_taken_for_ours`, `a_link_that_this_clone_does_not_have_is_left` and `the_name_of_the_model_alone_is_no_reason`.

How a line "shows a link of the session":
- A line that begins with ``- ` `` and a word opens a commit.
- Under it, a line that begins with two spaces and `- ` and has ``, session `<digits>` `` belongs to that session. What follows is read up to ``: ` `` or `; ` and split at `, `. Each piece that is a kind of link, with or without its time, is one link.
- It has to go when commit, digits and words together are those of a link that this clone has for a session it holds back, and that no copy of a remote's ledger has.
- `named in the message, not recorded` is no such piece, and a line with digits only has none.

A text that somebody edited by hand has a `text=` that does not fit, so it is replaced, or deleted as a second one, whatever its lines show. The recognition decides only for texts that fit. One exception: a comment of a newer format is left as it is, also when edited.

**19, `a_clone_that_holds_back_counts_as_another_does`** (`crates/core/tests/forge_comment.rs`). It draws a ledger of up to 16 records of two sessions (links to two commits of the request and to an older one, withdrawals, entries, tombstones), any part of it at the remote, one or both sessions held back, and a message that names one or none. It compares the number of that clone with the number of a clone that holds nothing back and lacks what no remote has or gets. What a remote gets is written in the test from §5.5, and not taken from `Knows::counted`. I wanted to ask the selection of `sync` for it, which would be the better judge, but could not: see "Out-of-scope observations".

**20, `the_last_run_wins` with a held session.** It runs in three starts: as before; with ledgers that have grown apart and a session that can be held back; and with a text on the page whose clone holds the session back since. A text that was taken off suspends the promise for the runs that had ended by then, as in the model. The third start is there because the exception was never needed in the 4,000 cases of the second: without it nobody would have seen an exception that is too wide.

**10, the sentences.** `fetch <remote>` is the advice whenever a comment is left for its number. When that comment shows a link of a session that this clone holds back, the sentence goes on: "It shows a link of a session that this clone holds back, which a remote has. Delete the comment on GitHub and run this command again to take it off; others can show it again." Test: `a_private_session_that_was_shared_stays_on_the_page` (red), which walks that way out.

The help of `forge` says "unless it was made from as many records as are here, or more", and names the digest of the text among what is sent. The page has 38 lines, none over 79 columns.

## Evidence

- gate: `scripts/gate fast` on Linux, started at 14:35 after the last edit of code, tests and stand-ins: `RESULT: PASS`
- The whole end-to-end package on Linux, right after it: 468 passed, none failed. The workspace was built first, from the same tree.
- On macOS, filtered: `forge_comment` of the core 34 passed, the properties 21, `comment` of the renderer 8, `forge::` of the host 15, `forge_comment` end to end 31, `forge` end to end 28, clippy over the workspace without a warning.

### The run of 200,000 cases

It passes: 21 properties in 259 seconds, and that of point 19 in 4. **The first such run failed**, in three properties, at seeds 50869 and 36384, which 4,000 cases do not reach. The fault was in my test, not in the product:

- A run creates a comment, its session is marked private while the run is at work, and another clone posts a newer text. The run then replaces its own comment, because the link has to go, and the newer second one stays. That is what D91 points 2 and 5 say.
- My small forge claimed that two comments can stay only beside `left` or `replaced`. This run reports `created`, since it created that comment.
- The assertion now says the exact condition: two stay only beside `left`, or when the run took off a link that only it has. The trace is a named test, `the_link_goes_from_the_comment_that_the_run_created`.

### Rules taken back, one at a time

Failing seeds of 4,000, for the property that is about the rule. The modeler's number stands beside mine where there is one. They differ because the generator and the small forge are others; no case of the modeler's Python port was run here.

| Rule taken back | Failing seeds here | Modeler |
|---|---|---|
| a short page is the last | `a_short_page_is_not_the_end` 2,039; `a_comment_is_there` 1,776; `unchanged_sends_nothing` 1,699 | 1,799; `unchanged_sends_nothing` 1,508 |
| no reading back (R3) | `ours_on_a_later_page` 1,030 | 742 |
| a page only adds (R1) | `the_created_comment_changes` 937 | 533 |
| only the second pass counts (R1) | `the_created_comment_changes` 73 | 107 |
| only the oldest is asked (R2) | `a_created_comment_that_is_not_shown_yet_counts` 578; `two_of_ours` 384 | 893 |
| a 404 on a replace ends the run | `a_comment_goes_away_before_the_replace` 4,000 | 1,950 |
| a text from as many records is replaced | `a_comment_is_there` 730; `the_last_run_wins` 726; `clones_do_not_take_turns` 725 | |
| a text from more records is replaced | `the_last_run_wins` and `clones_do_not_take_turns` 2,991 | |
| `text=` is not compared | `an_edit_by_hand_does_not_stay` 2,799 | |
| no link has to go | `what_only_this_clone_knows_goes` 1,848 | |
| any link of the session has to go | `clones_do_not_take_turns` 221 | |
| any line that names the session has to go | `clones_do_not_take_turns` 316 | |
| no record of a held session counts (D81, row 45) | `a_clone_that_holds_back_counts_as_another_does` 3,098; `the_last_run_wins` 567; `clones_do_not_take_turns` 567 | |
| all records of a held session count (row 54) | `a_clone_that_holds_back_…` 3,083; `the_last_run_wins` 1,273; `clones_do_not_take_turns` 1,273 | |
| a withdrawal that goes does not count | `a_clone_that_holds_back_…` 560; `the_last_run_wins` 102 | |
| an entry counts though nothing that counts names it (row 52) | `a_clone_that_holds_back_…` 535; `the_last_run_wins` 147 | |
| an entry does not count although a message names the session (row 53) | `a_clone_that_holds_back_…` 214; `the_last_run_wins` 133 | |
| a text that was taken off is not excused (row 47; the test's own rule) | `the_last_run_wins` 140 | |
| what was created does not count until listed | `a_created_comment_that_is_not_shown_yet_counts` 338 | |
| a run creates again | `the_created_comment_changes` 1,631 | |
| the others are not deleted | `an_edit_by_hand_does_not_stay` 4,000; `a_created_comment_…` 3,427 | |

The thinnest is "only the second pass counts", with 73. Seed 128999 is one of the old generator, so its trace is rebuilt by hand; it fails without R3, when a page only adds, and when a run creates again.

### Mutations of the other parts

18 by hand, 17 seen red: the end of a list in `ask.rs` and in `comment.rs`; the remotes' copies not read, or only read for held sessions; `text=` over an empty text; no links of its own, no held sessions; no line about two that stay; and nine in the host (no `include`, several `Link` headers, letter case, both limits of the heads, a body that looks like a head, the first head counts, a comma in an address, only the first relation).

**One survives**: without the line about two that stay when the run `created` the comment, no test of the printed text fails. The core test above holds the report itself. To see the sentence, the stand-in would have to change the ledger in the middle of a run.

## Expectations that changed, and why

- `the_comment_lists_every_commit`: the hidden line has `text=` (point 17). After `private` the action is `replaced` and no longer `left`, since no remote has the link (point 18). The sentence of the old point 10 and the walk through its way out went with it; that walk is now in `a_private_session_that_was_shared_stays_on_the_page`.
- `sessions_that_are_held_back_do_not_stand_in_the_way`: the sentence names `fetch` again and no longer says that sessions are held back, because the comment shows nothing of them (point 10 as changed).
- `records_of_a_held_session_do_not_count` (D81) is replaced by the tests of D91 point 3.
- The host tests of `curl`: the configuration has `include`, and what the stand-in prints has a head. The bodies expected are the same bytes.
- The renderer's tests: `text=` in the line, and `Holding` in the place of the set of held sessions.

## Choices that you may want to look at

- A second comment of a newer format is never deleted, and counts as the newer one. When several are newer, `found` is the one of the newest format, then of the most records.
- When the first comment has to go for its link and a newer second one stays, the action is `replaced` (or `created`, see above), with a line that two stay.
- The remotes' copies are read only when a session is held back or a record has a format that this version does not know. A damaged copy then ends the command with status 2.

## Not done / known gaps

- Until M4-7 lands, a clone that holds a session back can count one withdrawal more than the others can have, because `sync` does not send it yet.
- **Not verified: `include` for `curl` was never tried against a real forge**, nor were the `Link` headers of a real GitHub or GitLab. No forge was contacted. `curl` itself was not run either: the tests use stand-ins.
- A tombstone of a session that only a message names, of which the remote has a link to another commit alone, does not count until the next `sync`: only the part of the copy about these commits and sessions is read.
- Two clones that each have a link of the same session, commit, kind and second, which no remote has, are not told apart by the text.
- `crates/host/src/forge.rs` now has 669 lines, over the usual size, because no new host file was allowed.
- `scripts/gate full`, `cargo mutants` and `nix build` were not run. For `nix build` these new files have to be staged: `crates/core/src/forge/decision.rs`, `crates/core/src/forge/held.rs`, `crates/core/tests/small_forge/`.
- Point 11 waits for `purge`.

## Needs a decision

None.

## Out-of-scope observations

- `may_go` in `crates/core/src/sync/select.rs` holds back every withdrawal of a private session, against D78. That belongs to M4-7, as you told me.
- `cargo test -p e2e` does not build the binary that it tests: after a change the tests run against the old one until `cargo build --workspace`. That gave me the red run of the tests here, and it can as easily give a false green.
- Two earlier Linux gates were stopped before they ended (started about 12:50 and at 14:03), because I had edited after they began. Nothing is claimed from them, and no run was repeated for the file times of the old `scripts/remote`. I first gave you the process ID of another copy's gate; I checked the working directory before I stopped anything, and only my own two runs were stopped.
- `scripts/remote` in this copy's diff is your file.

---

STATUS: done (points 10, 12, 13, 14 and 15). Points 7 to 9 and 11 are not built, as told.
REQS: REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004

# After the re-audit of part A

## What changed

- **10, the sentence of `left`** (`crates/cli/src/forge/comment/page.rs`). With held sessions it now ends: "This clone holds back 1 session of these commits, and its records do not count. The comment may still show it as it was before: delete the comment on GitHub and run this command again to get one with its digits only." `fetch` is named only when no session is held back.
- **12, the marks reader** is `crates/cli/src/marks.rs`, the same bytes as before the move. `crates/cli/src/lib.rs` has the `mod` line. `sync` no longer uses the comment's module.
- **13, the pipeline's number**: one table of 37 cases, `whose_request_the_number_of_a_pipeline_is`. It showed no fault, so the product did not change.
- **14, a state file that cannot be read**: the test of `sync` has two more cases, and the comment has a test of its own. The cases are a file without read rights, and one larger than is read. The second also works for a user who may read everything; for such a user the first is left out.
- **15**: the two long comment lines are wrapped. The help says "In a pipeline of its own project the number is known"; the page has 38 lines, and the test for 80 columns passes.

Changed in the tests besides: the remote in `tests/e2e/tests/forge_comment.rs` no longer has a made-up name and password on a real host. `tests/e2e/src/notes.rs` can delete a comment, so the test walks the way out that the sentence names: delete, run again, digits only.

## Evidence

- gate: `scripts/gate fast`, after the last change of code: `RESULT: PASS`
- `cargo test -p e2e --test forge_comment`: 20 passed. The rest of the e2e package was not run again.
- tests added: `whose_request_the_number_of_a_pipeline_is`, `a_session_whose_state_cannot_be_read_shows_its_digits`
- tests extended: `sync::levels::a_state_that_cannot_be_read_keeps_the_session_here`, `the_comment_lists_every_commit`, `sessions_that_are_held_back_do_not_stand_in_the_way`
- red before the code: the last two, for the sentence. The tests of points 13 and 14 were green at once, because the behaviour was right; the mutations show that they bite.

| Broken, one at a time | Red |
|---|---|
| a state that cannot be read is skipped (the auditor's break 6), comment | `a_session_whose_state_cannot_be_read_shows_its_digits` |
| the same, `sync` | `a_state_that_cannot_be_read_keeps_the_session_here` |
| `fetch` named also with held sessions | `sessions_that_are_held_back_…`, `the_comment_lists_every_commit` |
| the way out named also without them | `a_clone_with_fewer_records_leaves_the_comment` and the two above |
| the end of the project's path is enough | `whose_request_…` and both `the_number_of_a_pipeline_of_…` |
| the port is not looked at | `whose_request_…`, `the_number_of_a_pipeline_of_gitlab` |
| `.git` stays in the remote's path | both `the_number_of_a_pipeline_of_…` and both `the_questions_of_…` |

## Not done / known gaps

- Points 7 to 9 wait for the model, 11 for `purge`.
- When a clone holds sessions back and also lacks records that others have, the sentence names only the way out, not `fetch`, as the packet says. This clone cannot tell the two cases apart.
- `crates/cli/src/marks.rs` is not tracked yet, and the staged `crates/cli/src/forge/comment/marks.rs` is gone: both have to be staged before `nix build`.
- `scripts/gate full`, `cargo mutants` and `nix build` were not run.

## Needs a decision

None.

## Out-of-scope observations

- **The guard hook refused one of my commands.** It was a script that wrote the test sources, and a comment in it had the word "ssh" followed by a space, which the hook takes for a call. Nothing of it ran. I wrote that table with the Edit tool and the other tests with a script that has no such word. No network program was started. The auditor's table was probably refused for the same reason.
- `tests/e2e/tests/forge.rs:153` (M5-9) still has a made-up name and password on `github.com` and `gitlab.com`. It is not in my file list.

---

STATUS: done (round 2, part A: points 1 to 6). Part B (points 7 to 9) is not built, as told.
REQS: REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, REQ-PRIV-004

# Round 2, part A

All six points are built. One effect of D81 point 2 needs your look: a clone that published a comment and then marks its session `private` can no longer take the session's provider and model off the page (see "Needs a decision").

## What changed

| Point | Change | Where |
|---|---|---|
| 1 held sessions | Digits only when `Sharing::is_held()`, by `effective`, for a session of mixed scope too, and at any depth. The ledger is read in parts up to 16 times; for a longer line of sessions the whole ledger is read once, so nothing is cut off | `crates/cli/src/forge/comment/private.rs` |
| 1 one reading of the marks | New file `marks.rs`; `sync` and `comment` both call it | `crates/cli/src/forge/comment/marks.rs`, `crates/cli/src/sync/there.rs` |
| 2 what counts | Links, withdrawals, entries and tombstones of held sessions do not count. The sentence of `left` adds "This clone holds back 2 sessions of these commits, and their records do not count." No new JSON member | `crates/core/src/forge/mark.rs`, `comment/page.rs` |
| 3 whose number | `Project::number_in` compares server and project without case. Another project, or a pipeline that does not say which, ends with status 2 and "Give the number", before any question to the forge | `crates/core/src/forge/comments.rs`, `crates/cli/src/forge/comment.rs` |
| 4 lock test | The pause calls the existing `Fixture::wait_for_lock`, which uses `is_free` | `crates/cli/tests/cli/forge.rs` |
| 5 words | New `Stop::StillListed`; `End` has `not_there` and `is_listed`. They change words only, no step of a run | `crates/core/src/forge/keeping.rs`, `comment.rs`, `page.rs` |
| 6 help | One sentence on what `comment` sends; the page has 38 lines | `crates/cli/src/table.rs` |

The marks reader sits under `forge/comment/` because that was inside my file list. `crates/cli/src/place.rs` would be a more natural home.

### `sync` does what it did

- The body of the moved function is the same text as in the committed `there.rs`, but for white space, `layout` for `self.layout`, and where the error is turned into a `Stop`. A script compared them.
- All `sync::` tests of `crates/cli` and the whole e2e package pass, with no test of `sync` changed.
- Two mutations of the moved reader turn tests of `sync` red (below).

### One expectation of round 1 changed

`the_comment_lists_every_commit` expected `replaced` after `private`. By D81 point 2 and §5.11 it is now `left`, and the test says so. Transcripts in some tests now have a `cwd` inside the repository; without one they are of mixed scope and held.

## Evidence

- `scripts/gate fast`, after the last change of code: `RESULT: PASS`
- `cargo test -q -p e2e --no-fail-fast`: 24 targets, 426 passed, 0 failed.

### Tests added

- `tests/e2e/tests/forge_comment.rs`: `a_session_of_mixed_scope_shows_its_digits_until_it_is_allowed` (the auditor's probe, and a child of that session), `a_private_session_far_above_makes_the_session_private` (18 levels), `sessions_that_are_held_back_do_not_stand_in_the_way`, `the_number_of_a_pipeline_is_for_its_own_project` (with `--remote`, a fork, another server, a pipeline that names no project), `a_comment_that_the_forge_does_not_let_go_of_is_said`, `a_comment_that_goes_at_once_is_not_said_to_be_there`.
- `crates/core/tests/forge_comment.rs`: `records_of_a_held_session_do_not_count`, `the_number_of_a_pipeline_of_github`, `the_number_of_a_pipeline_of_gitlab`, `a_comment_that_is_listed_and_cannot_be_changed`, `a_created_comment_that_is_not_listed`.

The tests were written before the code. I did not record a red run before it; the mutations below are what shows that they bite.

### Mutation check

14 changes, one at a time, each restored. All 14 turned a test red.

| Broken | Red |
|---|---|
| entries of held sessions count; their links count | `records_of_a_held_session_do_not_count` |
| server not compared; project not compared; case counts | both `the_number_of_a_pipeline_of_…` |
| "still listed" always; never | `a_comment_that_is_listed_and_cannot_be_changed` |
| `not_there` not counted | `a_write_that_was_not_answered_ends_the_run` |
| `is_listed` always true | `a_created_comment_that_is_not_listed` |
| only `private` is held, not mixed scope | `a_session_of_mixed_scope_shows_its_digits_until_it_is_allowed` |
| no whole ledger after 16 parts | `a_private_session_far_above_makes_the_session_private` |
| number of held sessions not told | `sessions_that_are_held_back_do_not_stand_in_the_way` |
| marks not read | four tests of `sync::levels` and `sync::sessions` |
| a link in the place of a mark is ignored | `sync::levels::a_state_that_cannot_be_read_keeps_the_session_here` |

For the lock test I let another holder keep the lock for 300 ms after `unlock`: without the new line the test fails, with it it passes. That is the failure that round 1 could not explain.

## Not done / known gaps

- Part B: a short page before the last still ends a list, a created comment that a person took over is still replaced or deleted, and the property tests are as they were.
- The pipeline variables come from the packet and were not tried in a real pipeline.
- `CI_SERVER_HOST` has no port. For a GitLab on another port than 443 the number has to be given.
- `effective` is worked out anew for each session. For a request with very many sessions whose line of parents is longer than 16, that means one pass over the whole ledger for each. I did not measure it.
- `scripts/gate full`, `cargo mutants` and `nix build` were not run. `crates/cli/src/forge/comment/marks.rs` is new and untracked, so it has to be staged before `nix build`.

## Needs a decision

**A session marked `private` after it was in this clone's own comment stays on the page.** D81 point 2 accepts this because "the others have" the provider and model anyway. That does not hold when nothing was ever shared: the comment is then the only place that shows them, and every later run of this clone leaves it. In round 1 the next run replaced it. It is built as §5.11 says, and nothing waits for the answer. The way out today is to delete the comment by hand and run the command again.

- *Keep it, and say the way out* in the sentence of `left`: small, but the user has to act.
- *Replace a comment whose larger number comes only from records that this clone now holds back*: takes the session off the page by itself. It is a new rule for `ANewerTextIsLeft`, so it belongs in the model first.

I would take the second with the model's second round, because a person who runs `private` expects the next run to respect it.

## Corrections to the report of round 1

- The help of `forge` lost a fourth statement about `sync`, which I did not list: that the setting of the repository itself comes last.
- "One unexplained failure": explained by the audit and confirmed above. It was the test, not the product.
- The property tests cover less than that report says. By the audit, six of them fail at seed 128999 when run with 200,000 cases, and none catches the loss of rule R3 (pages read back from the last) at 4,000. That is point 9 of part B.
- "What `records` counts" and the observations about `--remote`, the second copy of the marks reader and the unexplained failure are settled by this round.

---

# Round 1

STATUS: done
REQS: REQ-FORGE-001, REQ-FORGE-002

`git register forge comment [--remote <name>] [--dry-run] [<number>]` works against stand-ins for `gh`, `glab` and `curl`. It was never run against a real GitHub or GitLab. One existing test failed once and I do not know why (see "Not done / known gaps").

## What exists now

- **Decision of a run**: `crates/core/src/forge/keeping.rs`. A run is one of `Read`, `Make`, `Send`, `End` or `Stop`; each state takes only the answer it waits for. No step was needed that the model does not have.
- **Hidden lines, digest, record count, equality of bodies**: `crates/core/src/forge/mark.rs`.
- **Questions and their answers**: `crates/core/src/forge/comments.rs`.
- **Text**: `crates/render/src/comment.rs`, written through the shared `Page` of §7.6.
- **Command**: `crates/cli/src/forge/comment.rs`, with `comment/page.rs` (output) and `comment/private.rs` (private marks).
- **Stand-ins that keep comments between calls**: `tests/e2e/src/notes.rs`, used by `tests/e2e/src/forge.rs`.

### Changed outside the packet's first list, as approved

- `crates/host/src/forge.rs`: `Method::Delete`, with a test for `gh`, `glab` and `curl`.
- `crates/cli/src/lib.rs`: dispatch and the refusal sentence. `forge sync` without a range is now refused there, because the second argument became optional.
- `crates/cli/src/forge.rs`: the `mod` line and the entry function.
- `crates/core/src/forge.rs`: the `pub mod` lines and `Project::url` for `graphql`.
- `crates/render/src/markdown.rs` and `crates/render/src/markdown/page.rs`: visibility only (the module, `Page`, `new`, `ours`, `words`, `span`).

### Existing expectations and texts that changed

- The refusal sentence changed no expectation: "it knows 'sync' and 'comment'" still contains what the test of `forge sync` looks for.
- One expectation in `crates/cli/tests/cli/table.rs` changed for another reason: the usage line is now `forge <what> [<target>] [<options>]`.
- The help of `forge` has to stay under 40 lines, so I shortened the paragraphs about `sync` too. Gone from them: that `--dry-run` asks the same questions, that waiting events are handled first, and the list of what is left out.

## Evidence

`scripts/gate fast`, last run, after the last change of code: `RESULT: PASS`
`cargo test -q -p e2e --no-fail-fast`: 24 targets, 420 passed, 0 failed.

### Acceptance

End-to-end tests are in `tests/e2e/tests/forge_comment.rs`. "All ways" is `gh`, `glab`, and `curl` for each forge; "own programs" is `gh` and `glab`.

| Point | Test | Ways |
|---|---|---|
| 1 create, unchanged, replace, another account's comment left | `one_comment_is_kept` | all |
| 2a two runs, creates held until both have listed | `two_runs_at_once_leave_one_comment` | all |
| 2b two of the account, `deleted` is 1 | `a_second_comment_is_deleted` | all |
| 2c fewer records: `left`, both numbers | `a_clone_with_fewer_records_leaves_the_comment` | own programs |
| 2d format 2: `left` | `a_comment_of_a_newer_format_is_left` | own programs |
| 2e first of page 2, a comment of page 1 deleted between the readings | `a_comment_that_moves_to_another_page_is_found` | all |
| 2f account not known: status 2, no write | `without_an_account_nothing_is_written` | all |
| 2g write answered 403 or not at all: status 2, no second write | `a_write_that_was_not_done_is_not_sent_again` | all |
| 2h carriage returns: `unchanged` | `a_text_with_other_line_ends_is_the_same`; the white space part is in core, `what_a_forge_does_to_a_text_changes_nothing` | all |
| 3 number, `--dry-run` | `the_number_comes_from_the_argument_or_the_pipeline`; `a_dry_run_writes_nothing` | own programs; all |
| 4 whole body, private session | `the_comment_lists_every_commit`, `what_a_private_session_started_is_private` | all; `gh` |
| 5 marker | `what_no_comment_has` in `crates/render/tests/comment.rs`; every end-to-end run also looks for a marker in its output | |
| 5 size | `a_long_comment_is_cut_at_a_commit`, `a_commit_that_is_too_long_is_left_out` in the same file | |
| 6 property tests, gate, e2e | below and above | |
| Design 8, a refusal with status 0 | `a_write_that_was_not_done_is_not_sent_again` (`RefusedInWords`) | all |

### Property tests

`crates/core/tests/forge_comment_properties.rs`, 4,000 generated sequences for each property. The small forge has writes that land late or never, runs that overlap, a person who edits, takes over or deletes, a list that lags, a push and growing ledgers.

| Test | Model line |
|---|---|
| `one_comment_in_the_end` | `Comment.OneCommentInTheEnd` |
| `a_comment_is_there` | `Comment.ACommentIsThere` |
| `the_last_run_wins` | `Comment.TheLastRunWins` |
| `a_newer_text_is_left` | `Comment.ANewerTextIsLeft` |
| `unchanged_sends_nothing` | `Comment.UnchangedSendsNothing` |
| `a_run_creates_once` | `Comment.ARunCreatesOnce` |
| `only_ours_is_replaced` | `Comment.OnlyOursIsReplaced` |
| `every_run_ends` | `Comment.EveryRunEnds` |
| `the_next_run_puts_everything_right` | the first three |

The four promises about a single write are asserted at every write of every sequence, so breaking one rule turns several tests red.

### Mutation check

I broke nine rules of `keeping.rs` one at a time, ran the two core test files each time, and restored the file. All nine turned a test red:

| Rule broken | A test that goes red |
|---|---|
| no second listing after a create | `one_comment_in_the_end` (alone) |
| a run may create again | `a_run_creates_once` |
| a newer text is replaced | `a_newer_text_is_left` |
| the largest ID is kept | `how_a_run_would_end` (no property test catches this one) |
| the author is not compared | `only_ours_is_replaced` |
| a system note counts as own | `only_ours_is_replaced` |
| an equal text is sent | `unchanged_sends_nothing` |
| listings without an end | `every_run_ends` (alone) |
| the created comment counts only when listed | `the_last_run_wins` (alone) |

### Order of work

The property tests were written against a stub of the decision and were red before the decision existed; the host test was red before `Delete`. The tests of the readers, of the text and of the command were written after their code.

## Not done / known gaps

- **One unexplained failure.** `forge::a_commit_that_is_linked_while_the_lock_is_waited_for_is_left_as_it_is` (existing, about `forge sync`) failed in my first gate run, at a load of about 80. The gate's output cuts the message off, so the cause is not known. It then passed 40 times alone, 200 times with 20 copies at once, and in the last gate run. This packet changes the dispatch of `forge sync` and the visibility of helpers it uses, not its steps, but I cannot rule out a real race.
- The first gate run also failed on the length of the `forge` help. That was my fault and is fixed.
- No end-to-end test uses a SHA-256 repository or the old Git with `forge comment`. The reader of commit lists is tested with 64 digits in core.
- `scripts/gate full`, `cargo mutants` and `nix build` were not run. The new files are untracked, so `nix build` does not see them until they are staged.

### Facts about the forges that I assumed and could not confirm (no network)

1. GraphQL `viewer { databaseId }` gives the number that a comment has as `user.id`, also for the token of GitHub Actions.
2. GitHub Enterprise has GraphQL at `/api/graphql`.
3. `GET /user` answers for a GitLab project access token with the account that its notes have as `author.id`.
4. GitHub answers 201, 200 and 204 to a create, a change and a deletion, and 404 for a comment that is gone; its list is in ascending order of ID.
5. `GET pulls/{n}` has the full count in `commits`, while the list of commits ends at 250.
6. Both lists of commits have the whole message (`commit.message`, `message`).
7. `gh api graphql` with `--input -` sends the body as it is.
8. No line of the comment is taken for a quick action by GitLab.
9. A body of 60,000 bytes is accepted by both.

For GitLab, the order of notes, the statuses 201, 200, 204 and 404, `system`, and the lost line feeds come from `docs/plan/reviews/M5-9-real-gitlab-trial.md`.

## Needs a decision

Each is built as described; nothing waits for the answer.

1. **What `records` counts.** §5.11 says "the sessions named". I count the sessions that any link or withdrawal of the commits names, and those the messages name, also when the comment no longer shows them. Otherwise a withdrawal would lower the number, and an older clone could bring the session back.
2. **A deletion answered with 404.** Design point 8 can be read as status 2. I follow the model: the comment is gone, the run goes on, and it does not count in `deleted`.
3. **The last line of a cut comment.** Point 6 and point 1 both ask for a last line. The number of commits not listed stands after the list, and the sentence about hand edits stays last.
4. **GitHub gets one more read.** The count from `pulls/{n}` is asked before the list of commits, to tell that the list was cut. I take it for a part of the model's step "asks for the commits".

## Out-of-scope observations

- With `--remote <other>` in a pipeline and no number, the pipeline's number is used for the other project. §5.11 says nothing about it.
- Two clones with the same ledger, one with a private mark, replace each other's text at every run. §5.11 names the private mark as the exception, not this effect.
- The reading of the private marks now exists twice: `crates/cli/src/sync/there.rs` was not in my list, so `comment/private.rs` has its own copy.
- `verification/models/README.md` still says that these property tests are to be written.
- `scripts/gate` keeps only the end of a failed step's output, which is why the failure above has no cause.
