PACKET: M3-12-found-session-is-news
STATUS: done
REQS: REQ-LINK-001, REQ-LINK-008, REQ-LINEAGE-001, REQ-CAPTURE-008, REQ-STORE-007, REQ-NFR-004

A new snapshot of a session now gets every commit that waits for that session decided, whatever caused the capture. A squash of waiting commits ends with exactly the real commits as origins.

## What changed

### A found session is news

- `crates/core/src/drain/round/news.rs` (new): at the end of a round, a waiting commit is left to the next round when a snapshot that the store did not have before is of a session that the commit names, or that is open in its worktree. A commit whose decision already used the session is left alone, and each snapshot counts once in a drain.
- `round/{mod,commits,candidates,finish}.rs`, `queue.rs`: the round remembers which sessions each decision used, and the drain which snapshots it has told.
- **A kill in between.** `tried` stops calling these commits decided before `captured/` says that the session is unchanged. So the next drain either decides them or finds the same snapshot again. No format changed.
- **An amend by an agent needed one more rule.** Git calls `post-commit` before `post-rewrite`. The drain of the first hook captures the session, and with the news rule alone it then dropped the old commit, because nothing reached it and no event named it yet. Such a commit, looked at only because of this news, now stays for the next drain.

### The squash rule

- `crates/core/src/drain/chains.rs`: `Replacements` holds what the rewrites of the queue replaced, and `temporary()` finds the temporary commits as you worded the rule. The step that sorts the commits uses it.
- **How the walk is bounded.** It is a loop over a list of open commits, without recursion. It starts at the commits that the `rebase` pairs made and goes back along the `amend` pairs, looking up each step in a map by new commit. A commit is added only when it was not found before, so it is on the list at most twice (once as a start, once as found) and each pair is followed at most twice. A circle ends for the same reason.
- `crates/cli/src/drain/{queue,round}.rs`: only the type that carries the replaced commits.

New files that Git does not track yet: `crates/core/src/drain/{chains.rs,round/news.rs}`, `crates/core/tests/drain/{chains,news}.rs`, `crates/cli/tests/cli/install/{news,squashed}.rs`, and this report. `chains.rs` (both) began in M3-7a round 2.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast` on the final tree, at a load of 47 to 73, most of it from other work)
- e2e: `cargo test -p e2e`: 221 passed, 0 failed, after `cargo build --workspace`. One core test was added after it, and no product code.
- **The two tests of the packet**, without the rule and with it:
  - core `news::a_session_that_a_commit_captured_is_news_for_the_commits_before`: events 11 and 12 were left; now none. The neighbour (the start hook ran) had the same defect and is a row of the test.
  - cli `install::news`, two tests with real Git and the hooks of `init`: `left: 2, right: 0` at news.rs:36, `0 passed; 2 failed`; now both pass.
- **A kill at each write**: core `news::a_drain_that_ends_after_the_capture_leaves_the_news_to_the_next_one`, cli `drain::killed::a_drain_that_has_news_for_other_commits_and_ends_anywhere_is_completed_by_the_next_one`.
- **Property**: `news::nothing_would_change_if_every_commit_were_decided_again`, 3,000 queues with kills. The older property tests of the drain pass unchanged in what they claim.
- **1,000 waiting commits**, `drain::counted::a_thousand_commits_that_wait_cost_what_one_costs`. "Before" is this code without the call of the new rule:

| Drain | Before: Git commands, files read beside the events | After |
|---|---|---|
| Nothing is new | 0, 1 | 0, 1 |
| A session that works elsewhere has stopped | 7, 6 | 7, 6 |

  One waiting commit gives the same numbers as 1,000. The transcript of the waiting session is not read.
- **Squashes**: cli `install::squashed`: two to five waiting commits, by an agent and by a person; a commit that a person amended into the first one of a squash; an agent's amend with no rebase. `git_reports_a_squash_as_the_rule_expects` states what Git reports for two to five commits, with the Git of the dev shell and with `GITREGISTER_OLD_GIT`. Core has the same shapes in memory, also split over two rounds, and a circle.
- **e2e scenario** `attribution::three_commits_in_a_row_wait_for_one_transcript`: passes with the rule and fails without it, each with a binary built just before.
- **Hold removed**: `install/rewritten.rs::with_commits` held the queue only because of this defect. The four tests that use it now run without. The holds in `drained.rs` wait for running drains to end, or test the lock, and stay.
- mutation check: `cargo mutants` on `chains.rs`, `queue.rs` and `round/{news,commits,finish,candidates}.rs`, whole files: 164 mutants, 115 caught, 43 unviable, 5 timed out, 1 missed.
  - The missed one (`||` to `&&` at `news.rs:49`) is caught by a test that I added for it, `news::a_sub_session_is_news_also_when_its_main_session_works_elsewhere`. I checked that by hand and did not run the whole tool again.
  - Of the timeouts, one makes the walk endless (`chains.rs:75`). The other four, in `finish.rs`, only ran out of time under the load: run by hand, each fails at least one test.
- By hand: without the line `self.tell_commits(&mut round, unwritten);` in `round/finish.rs`, five core tests, both tests of `install::news`, the kill test of the cli and the e2e scenario fail. With `temporary()` finding nothing, `a_squash_of_waiting_commits_has_their_links_and_no_others` fails with one origin too many.
- **Order of work.** The tests of the news rule came first. The rule for the amend was found by a cli test that failed. The cli tests of the squash came after its code; the hand break shows that they need it.

## The window between `post-commit` and `post-rewrite`

(Corrected in round 2.) A little wider, in one case. The news rule alone would have made it much wider, as described above. With the added rule a commit that is looked at only because of the news stays for the next drain. The first version of the rule had a hole: when the session told something more in the middle of the same drain, the second round dropped the commit after all, also when no event said so and only the file had grown. Round 2 closes it: no round of the drain drops such a commit. What is left: the old commit then no longer counts as decided, so a second drain that also falls between the two hooks (a query at that moment, say) drops it. Before the packet that commit would have waited.

Closing it would mean that a drain keeps every unreached commit that no event names for one more drain, or for some seconds. The cost is one event that stays longer after each abandoned rebase or amend, one more question to Git about it, and a rule for when it goes at last. I did not close it.

## Not done / known gaps

- (Corrected in round 2.) **One shape could not be told apart by the pairs.** Somebody makes a commit at an `edit` stop, and it is amended there. That is all it takes: no later `fixup` is needed, because the rebase names the amended commit as what the picked one became. The commit was then not decided and its link was lost. Round 2 closes this.
- A commit that is settled in the same round in which the search for another commit finds a session in its worktree is decided without that session. The rule is about commits that wait.

## Needs a decision

none

## Out-of-scope observations

- `tool-commit` still counts by the words of the command for every commit of the same second, although the output names another one. That is packet M3-10. My e2e scenario stays clear of it.
- `cargo test -p e2e` does not build the program; it takes the one that is there. After a change of the product, run `cargo build -p gitregister` first, or it tests the old one. This misled me once; the results above are from after that.
- `import` of a grown transcript, of a session that has a state and tells nothing, gives no news to a waiting commit.

## Round 2

STATUS: done

### What changed

**A temporary commit is one that Git's rebase wrote** (ARCHITECTURE 5.4).

- `crates/core/src/drain/reflog.rs` (new): the test on a message. The text before the first `: ` decides. It ends with ` (pick)`, ` (fixup)`, ` (squash)`, ` (reword)`, ` (edit)` or ` (merge)`: Git's rebase wrote the commit. It is `commit` or begins with `commit (`: somebody did, and this is looked at first. Anything else, also a message without `: `, says nothing.
- **Which entry decides** (changed in round 3: every entry has to be a step). All entries of the commit among those read. One that says that somebody committed it makes it real, wherever it stands. Without that, one of a step of a rebase is needed.
- `crates/core/src/drain/chains.rs`, `round/commits.rs`: the walk asks for each commit whether a branch or a `HEAD` reaches it, and whether the reflog of the worktree of its amend gives it to the rebase. Where the answer is no the chain ends, so the commits before a real one are decided. This is small point 1 as well.
- **How the walk is bounded.** A loop over a list of open commits, no recursion. Each commit is opened once and each pair followed once. It runs three times in a round that decides commits: which commits to ask Git about, which reflogs to read, and the decision.
- `crates/cli/src/drain/reflog.rs` (new), `round.rs`, `standing.rs`: the read. One `git log -g` for each worktree with such a commit, at most 10,000 entries, the newest first. The name is `main-worktree/HEAD` or `worktrees/<id>/HEAD`, which mean the same from every worktree. Whether a branch reaches the commits on the way is asked in the question that the drain asks anyway. A read that fails gives no entries and no line in the log.
- `crates/host/src/code_commands.rs`: the one form of `log`. Only the number and the `HEAD` are free: `HEAD`, `main-worktree/HEAD`, `worktrees/<id>/HEAD`.
- It reads the reflog only when a commit that is being decided can be temporary. A worktree whose only such commit has no event to decide is not read, because nobody would use the answer.

**Small points**

1. "Nothing reaches" holds for each commit of the chain, see above.
2. A commit that is looked at again only because of news is not dropped by any round of the drain.
3. The auditor was right, and it was worse than an extra snapshot: with a named secret every `stop` had the waiting commits decided again, two questions to Git for each. A snapshot is news now only when `captured/` named another one, or none, before (`Looked::Read` says which). A kill still leaves the news to the next drain, because `captured/` is written after `tried`.
4. `git_reports_a_squash_as_the_rule_expects` has squashes onto another base (n - 1 temporary commits), with both Gits.
5. The sub-session test fails now without the news rule, the circle has a `rebase` pair and enters the walk, and one session being news for 1 and for 1,000 commits is measured.
6. The two sentences of round 1 above are corrected.

### What the links are

| Case | Links of the result |
|---|---|
| Somebody commits at an `edit` stop, and it is amended there | A link from that commit, `rewrite:amend` |
| A commit was amended, and then a branch became empty when it was rebased onto it (2.34.8 only) | A link from the commit that was amended |
| A conflict in a squash ended with `git commit`, by an agent | The old commits, and the agent's commit |
| The same by a person | The old commits only. The person's commit is decided and has no link |
| The conflict ended by `rebase --continue` | The old commits, and the commit of `--continue`, for an agent and for a person whose files the session edited |
| `--reset-author-date` | The old commits only. With the rule on the author line this had one origin too many |
| No reflog (`core.logAllRefUpdates` false) | The old commits, and the last temporary commit. No link is lost |

### Cost

| Drain | Git commands | Files read beside the events |
|---|---|---|
| 1 or 1,000 commits wait, nothing is new | 0 | 1 |
| The same, and a session elsewhere has stopped | 7 | 6 |
| A commit that was amended is decided, no squash | 6 | |
| The same with the pairs of a squash | 7: one `log -g` more, for each worktree | |
| One session becomes news for 1 commit, and for 1,000 | 26, and 26 | the transcript once |

The first two rows are those of round 1. News for 1,000 commits took 3.6 s with real Git at a load of about 60 (0.7 s for one commit).

### Evidence

- e2e: `cargo test -p e2e` after `cargo build --workspace`: 221 passed, 0 failed.
- mutation check: `cargo mutants` on `chains.rs`, `reflog.rs`, `look.rs` and `round/{commits,news}.rs`, whole files: 135 mutants, 104 caught, 31 unviable, none missed, none timed out. One comment in `queue.rs` changed after it.
- **Seen failing first**, on the code of round 1: the tests of `install::temporary` for a commit at a stop, for an amend at a stop, for both ends of a conflict and for no reflog; in core the test of point 3. Not first: the test with the old Git had a mistake of its own in that run, and the code of point 2 came before its test. The first and the third hand break below show that these two need the code.
- **By hand**, each break undone afterwards:
  - every commit counts as the rebase's: six of the nine tests of `install::temporary` fail, with the old Git's one among them;
  - the reflog is always that of the main worktree: the test with a linked worktree fails;
  - news makes the drain forget which commits it recalled: `news::a_commit_that_was_just_amended_stays_for_the_next_drain` fails;
  - the shell does not say which snapshot was known: `counted::a_transcript_that_is_read_again_asks_nothing_of_git_for_commits` fails.
- Real Git and the hooks of `init` (`install::temporary`, `install::squashed`): every case of the table above, squashes of 2 to 5 in place and of 2, 3 and 5 onto another base, by an agent and by a person, a reftable repository, a linked worktree.
- The table of `rewrites.rs` states each part of the rule. The row that said "not decided" for the pair list of an amended commit and another branch now has both answers, by what the reflog says. The property test of the rewrites (1,500 queues) has amends and random reflogs now.
- Host: `log` in its form is accepted, and about 130 changes of it are refused: a word left out, doubled or moved, one word more at every place, other options, formats, numbers and names. With a hostile configuration nothing runs and nothing changes; the same test shows that this configuration does run a program when the format asks for a signature.
- gate: `RESULT: PASS` (`scripts/gate fast`, load 60 to 95, most of it from other work)

### Known gaps

- **A missing log of `HEAD`.** When only that file is gone, Git reads the log of the branch instead. The commits that a rebase makes on the way are in no log of a branch, because `HEAD` is detached then. So they are not temporary, and each can be one origin more.
- `i18n.logOutputEncoding` set to UTF-16 makes Git print the IDs in UTF-16 too. Nothing can be read then and nothing is temporary. Encodings that contain ASCII do no harm (tried: ISO-8859-1, Shift-JIS).
- A commit with an empty message has an entry without the `: ` at its end, so it is never temporary. An origin too many, no link lost.
- With named secrets, a transcript that grew by an `import` was decided again at the next `stop`, by accident. That is gone with point 3, and it now behaves like every other `import` of a grown transcript, which M7-5 takes up.
- When the store has the capture as a replaced one, or a longer one of which `captured/` says nothing, every look is still news, as before.
- A bare repository is tested at the level of the command (no entries, status 0) and with a linked worktree of a bare one in memory, not with a whole drain.

### What Git reports (the check before the build)

Scripts and output: `.work/m35c-mut/m312-r2-premise/`, for Git 2.56.1 and 2.34.8 with real hooks. The checks that ran while the machine could not start programs reliably ran again afterwards, with the same result.

- The author line does not carry the rule: `commit --amend` keeps it.
- `rev-list -g` prints no messages, in the files and the reftable format. `log -g` does.

| Kind | Messages |
|---|---|
| Git's rebase wrote it | `rebase (pick)`, `(fixup)`, `(squash)`, `(reword)`, `(edit)`, `(merge)`; after a stop with 2.34.8 `rebase (continue) (fixup)`; `pull <arguments> (pick)` |
| Git wrote what somebody staged at a stop | `rebase (continue)` |
| Somebody committed it | `commit`, `commit (amend)`, `commit (merge)`, `commit (cherry-pick)` |
| Somebody committed it in an `exec` line, 2.34.8 | `rebase`, or `rebase (continue)` after a stop (2.56.1 writes `commit`) |
| `GIT_REFLOG_ACTION` is set | `<its value> (fixup)` for Git's steps, `<its value>` for somebody's commit |

In no output does the ending alone call a person's commit temporary. That includes commits in an `exec` line after each kind of step, going straight on and after a stop (`exec.txt`). Only somebody who sets `GIT_REFLOG_ACTION` to a text that itself ends in ` (fixup)` would do it.

## Round 3

STATUS: done

### What changed

1. **A commit that the rebase names with itself is real** (Major 1). `crates/core/src/drain/chains.rs`: `Replacements::add` takes the old commit of every `rebase` pair as given to the rebase, also when the new one is the same. Such a pair still says of no commit that something took its place.
2. **No round drops a commit that an event brought back** (Major 2). `round/commits.rs`: a commit that waited, and that a round looks at again because of news, counts as recalled whatever the news is: a `stop`, an end, or a snapshot of this drain. It stays for the next drain. A commit whose day is over is decided without news as well, so it is not kept.
3. **A commit is the rebase's own only when every entry for it is a step** (Major 3, from small point 4). `reflog.rs`: any other entry makes it real, wherever it stands. The test for the six steps is the same. `commit (merge)` ends like a step and is still excluded by its beginning, because `git commit` writes it for a merge that somebody ended.
4. **The allowed form of `log`**: `--no-mailmap` after `--no-show-signature`, and a number of at most 10,000. `crates/host/src/code_commands.rs`, `crates/cli/src/drain/reflog.rs`.
5. **The condition `!temporary.contains(...)` stays**, and a test needs it now. Without it a temporary commit that news brought back stays for one more drain, and the links of the squash with it. Since Major 2 the table in `rewrites.rs` goes through that arm, and its row of a plain squash fails without the condition.
6. **Both Gits.** The tests of `install::temporary` and `install::squashed` whose outcome depends on the reflog run with both. The reftable test runs with the new one only, because Git 2.34.8 cannot read that format. A missing `GITREGISTER_OLD_GIT` fails the tests in the dev shell, see "Needs a decision".

One older test changed what it expects: `rewrites::a_commit_that_nothing_replaced_is_dropped`. There a `stop` is the news, so the lost commit goes with the second drain and no longer with the first. 5.1 asks for that. A commit that Git does not have still goes at once.

### What Git writes in the reflog

`.work/m35c-mut/m312-rd3-premise/steps.sh` and `steps.txt`: 28 rebase flows with each Git. For each commit that has the pairs of a temporary one it prints the text before the first `: ` of every entry.

| Flow | Entries of the temporary commits, both Gits |
|---|---|
| Squash in place, onto another base, `squash`, `fixup -C`, `reword`, `edit`, `--root`, `-r`, autostash, `--reset-author-date`, a pull | One entry each, a step |
| `exec` or `break` between the steps, an `exec` that fails, `--autosquash -x` | One entry each, a step. After a stop Git 2.34.8 writes `rebase (continue) (fixup)` |
| A rebase that was aborted and done again | Steps only. The same commit can have two |
| `git status`, `git add`, `git stash` and `pop`, `git reset --hard` at a stop | Steps only: a `reset` to the commit where `HEAD` is writes nothing |
| **A conflict at a `fixup`, then `rebase --continue`** | The temporary commit before the stop has one entry, `rebase (pick)` or `rebase (fixup)`. The stop adds none. The commit that `--continue` makes has `rebase (continue)` and is real, as in round 2 |
| The same, ended by `git commit` | That commit has `commit` and is real, as in round 2 |
| The same, skipped | Steps only |

**A pick that is only a fast-forward** has the entry `rebase` (`rebase: fast-forward`) with both Gits, which is no step. When Git skips such picks at the start, the last one has `rebase (start)`. So the unchanged commit is real by the reflog as well. One case needs this: with `pick A`, `break`, `fixup B` the rebase names A in no pair.

**No temporary commit counts as real that did not in round 2.** The auditor's scenarios of `install-audit.rs` (without its two that count commands) ran four times, with the rule of round 2 and this one and with each Git. The links are the same in all four. Output: `audit-old*-round2*.txt` in the same directory.

The rule reads nothing more: one `log -g` for each worktree with a commit that can be temporary, at most 10,000 entries.

### Evidence

- **Seen failing first**, with real Git and the hooks of `init`:
  - Major 1: `install::temporary::a_commit_that_the_rebase_left_as_it_was_keeps_its_session` (`exec true` and `break`, both Gits). It stopped at the first case, where the new commit had one origin of two. A row in the table of `rewrites.rs` failed too.
  - Major 2: `install::news::a_commit_that_is_amended_when_the_session_stops_keeps_its_session`. The hook of the user waits until the drain has ended, so exactly one drain with the `stop` runs in the window. In core `news::a_commit_that_was_just_amended_stays_when_an_event_is_the_news` (told or not, marker or not, stop or end, first or later round, with a pair or not).
  - Major 3: `install::temporary::a_picked_commit_that_was_amended_before_a_branch_came_onto_it_keeps_its_session`. With 2.34.8 and the rule of round 2 no commit had a link. The table of messages in `reflog.rs` and a new row in `rewrites.rs` failed as well.
- With the rule of Major 3 the reflog alone would save the real-Git case of Major 1 too. The row in `rewrites.rs` is what tests the pair rule by itself.
- **`mailmap.file` is a pipe**: `git::no_configuration_changes_what_log_does`, with a bound of 60 s. Without the option it fails with "git waited for the pipe". By hand with both Gits: status 0 with the option, stopped after 10 s without it. 10,001 and a number too large for any type are refused.
- gate: `RESULT: PASS` (`scripts/gate fast`, load 56 to 74, most of it from other work). After the last change of a host test it was red once, only in `install::drained::repair_does_not_bring_the_register_back_when_it_asks_again` (594 others passed), one of the four that you named. The run after that is `RESULT: PASS` (load 20 to 55).
- e2e: 221 passed, 0 failed, after `cargo build --workspace`.
- mutation check:
  - `cargo mutants` on `chains.rs`, `reflog.rs` and `round/commits.rs`, whole files: 90 mutants, 70 caught, 20 unviable, none missed or timed out.
  - `reads_reflog` and `is_head` in `code_commands.rs`, against the `git::` tests of the host: 14 mutants, 14 caught. The first run had two timeouts, a fault of my new test: it could wait for ever at the pipe when Git failed for another reason. That is fixed. A run against all host tests did not start, because `partial::a_push_from_another_clone_has_no_lock` failed under load.
- By hand, undone afterwards: news of an event recalls nothing, and both new core tests of `news.rs` fail; the rule of round 2 for the reflog, and the real-Git test of Major 3 fails; no `!temporary.contains(...)`, and the table of `rewrites.rs` fails.

### Small point 5: what the table of Git commands counts

The table in "Cost" of round 2 counts the commands that the drain runs through `Host::git`, as the machine of the tests records them. It does not count what the program asks before a drain: the version of Git and where the repository is. The auditor's stand-in for Git counts these 2 more, also when nothing is new.

### Known gaps

- **Two drains before Git names the pair** (for M7-5, item 17). What each does with the event of the amended commit C:
  1. The first drain has the `stop` as news and finds that nothing reaches C. It keeps the event (`Fate::Kept`). `state/tried` names only events that wait, so C is no longer in it.
  2. The second drain finds C not decided, so it is due without any news. It asks Git again: nothing reaches C, and no rewrite in the queue names it. C is not recalled in this drain, because only a commit that `tried` calls decided can be. So the event is deleted (`Fate::Settled`, in `Sorted::answer`).
  3. When the pair comes, C has no event and no link in the ledger, so the new commit gets nothing.

  The auditor's `audit2_first_round` runs two drains and ends without a link for this reason.
- The same loss for a commit whose day is over when somebody amends it: it is due without news, so one drain in that window drops it. 5.1 keeps only a commit that is looked at because of news. Read in the code, not run.
- An entry that is older than the newest 10,000 is not seen, so it cannot make a commit real.

### Needs a decision

- **A missing `GITREGISTER_OLD_GIT`.** None of the other tests of both Gits fails without its variable; they run with one Git. `nix build` and the sandboxed gate of `nix flake check` run these tests and set no old Git, so a plain failure would break both. The tests of this packet fail when the variable is missing and `IN_NIX_SHELL` is set, as in the dev shell and its gate. Setting the variable in the flake for the two builds would allow the plain rule.

### Out-of-scope observations

- 5.4 lists ` (merge)` as the end of a step and `commit (amend)` "and the like" as real. `commit (merge)` is both by the letter. The code takes it as real; a word in 5.4 would settle it.

## Round 4

STATUS: done

### What changed

1. **Calling a commit temporary takes no session from another commit** (Major 1). A temporary commit is weighed like any other, after all others of the round. A session of it is recorded only when a commit that is not temporary would lack the session without it: no pair, no link and no event of a real commit brings it. Then the temporary commit gets its link, and the new commit one with it as origin. Of several temporary commits on one way only the last is recorded. `needed` in `crates/core/src/drain/rewrites.rs`, `Round::needed` in `round/rewrites.rs`, `Weighed::answer` in `round/decision.rs`.
2. **It is recorded as well when a pair leads on from it that this round cannot follow.** The pair is held, has no place in the round, is known only by its old commit, or was set aside in this drain. Nobody decides the commit again, so a session left out here would be lost when that pair is handled. The same holds for a new commit that nothing reaches: Git can still tell what became of it.
3. **The pairs of a squash stay in the queue together** while the event of one of its commits stays. Otherwise the pair of the rebase was done first, and a temporary commit that was decided later looked real. What the pairs say is copied at once, and those that wait cost no question to Git. `Ways::with_squashes` in `chains.rs`, used by `resting` and by `hold_rewrites`.
4. **A real commit behind a temporary one is an origin** (Minor 2). `copy_links` has one parameter more: the commits that can be temporary by the pairs. Where such a commit has no link itself, the links go to the commits that led to it. It is an origin itself only when none of these is known. `through_gone` is gone; the rule for other commits that are not there is as before.
5. **Minor 3**: no code. **Minor 4**: one row in the table of `rewrites.rs` with `rebase (reset): 'x'`, which is what both Gits write.

Your reading holds: when an agent squashes its own commits, the pairs of the real ones bring the session, and no temporary commit is recorded. No earlier round had to give way.

### The property

`bound::a_temporary_commit_changes_no_session` in `crates/core/tests/drain/bound.rs`. A random queue of amends, rebases, commit events with and without markers, links and voids runs in two worlds: in one the reflog calls every commit a step of a rebase, in the other there is no reflog. The transcripts grow, sessions stop and end, Git fails or is busy, a round has room for one transcript, and time passes. After each of four drains, and once more after Git works again and two days have passed, every commit that something reaches has the same sessions in both.

- On round 3 it fails at seed 25.
- While I built, 300,000 to 500,000 cases found two gaps that 6,000 did not: a pair that was set aside in an earlier round of the drain (point 2), and a session that was not captured because its link was left out. It is captured now as if the link were recorded.
- The final code passes 300,000 cases. The committed test runs 10,000. That is 13 s of processor time, and all other drain tests together need 16 s. If this is too much for the fast gate, the number in `check(10000, ...)` is the place. The table tests now catch every break listed under "By hand" but three, which only the property catches.
- The queue is whole before the first drain. When a new pair leads on from a temporary commit long after it was decided, its session is not known any more. No amend is needed for a loss: `git reset --hard` to such a commit after the drain is enough (fourth audit, now a limit in 5.4).

### The 28 flows, before and after

`flows*.rs`, `flows-*.txt` and `abort-*.txt` in `.work/m35c-mut/m312-rd4-flows` of the main tree (`before312` is round 3, `tree312` round 4). The product with real hooks, four commits of one session (f1 to f4) that wait, both Gits, the rebase by an agent and by a person: 112 runs with round 3 and with round 4. The outcome is the same with both Gits and for both people unless a row says otherwise.

| Flow | Origins, round 3 | Origins, round 4 |
|---|---|---|
| `exec` between the steps; `break` between the steps | f4 | f1 to f4 |
| An `exec` that fails; `git status`, `git stash` or `git reset --hard` at a stop | f3, f4 | f1 to f4 |
| In place: `pick f1`, `exec`, `pick f2`, `exec`, `fixup f3`, `fixup f4` | f3, f4 | f2, f3, f4 (f1 is still there) |
| In place: `pick f1`, `break`, then three `fixup` | f2, f3, f4 | f1 to f4 |
| A conflict at the second commit, then `rebase --continue` | f1 to f4 | f1 to f4, and the commit that `--continue` made |
| Aborted and done again at once | f1 to f4 | f1 to f4; in 2 of 4 runs one more |
| The other 18 | | as in round 3 |

- The commit of `--continue` is real by 5.4 and leads to the new one through a temporary commit, so it is an origin like any other. With the conflict at the third commit round 3 named it already.
- **Aborted and done again** gives one origin too many when both rebases write the pick within one second, so that it is the same commit. The first rebase amended it into a commit that is gone, and Git could still tell what became of that one (point 2). I checked it: with the same commit time for both rebases the extra origin is there in 4 of 4 runs, with a pause of 2 s in none of 4, and round 3 has it in none of the 8. No link is lost. One event stays waiting in this flow, as in round 3; with equal times round 3 left none.

### Evidence

- **Seen failing first on round 3**, with the hooks of `init`, in `install/detached.rs`:
  - Flow A, `a_squash_onto_a_detached_rebase_keeps_the_session`: `exec true` and `break`, both Gits, with and without a drain before the squash. No link at all in the first case.
  - Flow B, `a_commit_of_a_detached_rebase_that_was_amended_keeps_its_session`: both Gits, with and without a drain before. Only the old Git has the pairs of a squash.
  - Minor 2, `what_led_to_a_temporary_commit_is_an_origin`: five lists (`exec`, `break`, `label`, two with three commits), both Gits, by an agent and by a person. One origin of two in the first case.
- gate: `RESULT: PASS` (`scripts/gate fast`, once, load 65 to 70, most of it from other work). It took 21 minutes under that load.
- e2e: 232 passed, 0 failed, after `cargo build --workspace`.
- mutation check: `cargo mutants` on the lines of this round, against the drain tests: 51 mutants, 40 caught, 2 timed out (loops that no longer end), 7 unviable, 2 missed. The two missed ones are `||` to `&&` in `copy_links` and a deleted `!` in `Round::copy`. I wrote tests for them while the run went on, made both changes again by hand, and each fails one. I did not repeat the whole run.
- By hand, each undone afterwards, and each fails a core test: nothing counts as elsewhere; pairs that are done, held, left for another round, given by their old commit, or set aside do not count; the pairs of a squash do not wait together, or do not rest together; all temporary commits are recorded, or none; the walk goes on behind a recorded one; a left-out session is not captured; no commit is taken as unseen. Five of these passed at first, and I added or changed tests to catch them.

### Older tests that changed

- `rewrites::a_replaced_commit_is_left_out_only_in_a_squash`: a commit that alone has the session is decided now whatever the rule calls it. So each row runs twice: when `b` has the session too the rule decides as before, and when it has not `a` is decided. In the row of the circle a branch holds N now, because otherwise nothing that somebody can see lacks the session. One row is new (Minor 4).
- `chains::a_rewrite_rests_until_there_is_news`: one new row, for a pair that waits with another one to the same commit.
- The calls of `copy_links` in `rewrites.rs` have the new parameter.
- `install/temporary.rs`: six helpers are `pub`.

### Known gaps

- **Cost**: one command tells for all commits together what they changed. A temporary commit whose files a session edited costs two processes more (`rev-list` and `diff-tree`, `crates/cli/src/drain/history.rs`), because it is on no other commit's line of first parents. It costs four when the file was not changed in the 100 commits before that touched one of the files and there are more. The fourth audit counted 115 processes for a squash of 50 such commits, and 114 on `dev`. (Corrected in round 5: this said one question for each.)
- A round that has no room for a transcript, or that cannot handle the event of a real commit, does not know yet what that commit brings. Then a temporary commit can be recorded that would not have been needed. It is one origin too many, never a lost link.

### Needs a decision

- Nothing that blocks. 5.4 could name the extra origin of "aborted and done again within a second" among its known limits.

### Out-of-scope observations

- `copy_links` has a new parameter. A later packet that calls it, such as `scan`, has to pass it.
- Two test files are new and not known to Git yet: `crates/core/tests/drain/bound.rs` and `crates/cli/tests/cli/install/detached.rs`.

## Round 5

STATUS: done, but one of the four tests cannot exist (point 1, first break). Tests, comments and this report only.

### The four breaks

| Break | Test that fails with it | What the break does |
|---|---|---|
| `origins` walks on through a withdrawn temporary commit | A case more in `rewrites::what_led_to_an_unseen_commit_is_the_origin` | An origin from before the withdrawal instead of the temporary commit |
| `copy` takes a commit on a branch as unseen | `rewrites::a_commit_before_one_that_a_branch_holds_is_an_origin` (new) | The commit on the branch gets another origin, from before the one that it replaced |
| `needed` ignores what earlier rounds passed on | `rewrites::what_an_earlier_round_passed_on_is_not_missing` (new) | A temporary commit is recorded without need, and is named as origin instead of the commit that passed the session on |
| `needed` without the check for a withdrawn session | None is possible | Nothing |

**I agree with the auditor on the first three**: a wrong or an extra origin, never a lost session. The first two only choose among commits that bring the session anyway. In the third `needed` can only ask for more.

**The first break of the packet changes nothing.** The walk in `needed` starts at commits that have the session only with the temporary commits. A withdrawn session is not spread to a commit or from it, unless a record or an earlier round gave it, and then the commits after it have it without the temporary ones. So the walk never opens a withdrawn commit. I put a `panic!` in place of the `continue`: all drain tests pass, and so do 100,000 cases of the property, which makes voids. With the check in `spread` removed as well, the drain tests still pass, because `to_add` writes no link that a void answers. The check can go in a round that changes code.

### The comment of `bound.rs`

It says now what the generator makes and what it does not, and the comment of the test says "a queue that is whole before the first drain". I added no shape. I tried one, failures of the temporary commits too, and took it out again, because it led to the case below.

### One more loss, found while trying that

A session is lost when all of this happens:

1. A temporary commit waits, and a pair leads from it to M. Git cannot say for three drains how M stands, so the pair is set aside.
2. A later drain decides the temporary commit. Another pair leads from it to the squash, and that has the session from another commit. So the temporary commit is not recorded.
3. `repair` puts the first pair back. M gets no link. On `dev` (9addce4) it does.

Round 4 handles this only when both happen in one drain. The names of set-aside events are not known to a later one. I ran it as a small test in core on this code and on `dev`: `aside.rs` in `.work/m35c-mut/m312-rd5` of the main tree. The committed property does not have it in its 10,000 cases, although its generator can make it: it was in none of the 300,000 of round 4, and the changed generator found it at seed 19304. It needs a commit with two successors and a lasting failure for one of them.

### Evidence

- Each of the three tests was seen failing with its break, one break at a time, against all drain tests: `breaks5.py` and `breaks5.txt` in the same directory. No other test failed.
- gate: `RESULT: PASS` (`scripts/gate fast`, load 31 to 48, most of it from other work). The run of the hook at the first handover was red: three tests in `repair.rs` failed because the disk was full ("No space left on device", 618 others passed). About 15 GB of what filled it was build output of my own scratch copies, which I deleted. The run after that is `RESULT: PASS` (load 43 to 114). Between the runs nothing changed but this report.
- No product file changed, so the end-to-end tests did not run. `git diff --stat 97fe44e`:

```
 crates/core/tests/drain/bound.rs                 | 19 +++++++--
 crates/core/tests/drain/rewrites.rs              | 44 ++++++++++++++++++++
 docs/plan/reports/M3-12-found-session-is-news.md | 53 +++++++++++++++++++++++-
 3 files changed, 111 insertions(+), 5 deletions(-)
```

### Needs a decision

- The loss above: I recommend one more sentence among the limits of 5.4, with `scan`, `resolve` and `link` as the ways back. It is a cousin of the limit that you added.
- The check in `needed` that nothing reaches: I recommend to remove it with M3-15.
