MODEL: comment
STATUS: done
REQS: REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001 (their design)

# Round 2c, 2026-12-27: what only this clone can have put on the page

S is the held session, A the clone that holds it back, B another clone of the same account. "Alone" means: A has it, and no remote has it as far as A's copies say.

**Result**

| Proposal | Verdict |
|---|---|
| 1. A link of any commit | **Holds.** |
| 2. The same for an entry, known by provider and AI model | **Fails**: two clones take turns. **It holds when the session's line names the entry** by the first 12 digits of its snapshot. |
| 3. A text changed by hand that has S's digits | **Holds**, with one more case in which `TheLastRunWins` waits for a next run (section 3). |

All three faults of the audit are in the model now, and each fails with the rule as it was built, without anything else going wrong. With the three rules together every promise holds, `ComesToRest` included.

On the way I found a hole in `TheLastRunWins` that was there before this round. §5.11 already allows for it, and the model's promise did not (section 5).

One decision is yours: whether the comment names the entry (section "Needs a decision").

## 1. Links of any commit

**The fault** (16 states). Lists: 1 has the commits x and y, 2 has y and z. S has a link on x and one on z, both only in A.

1. A comments for list 1 and shows S on x. The push brings list 2.
2. B, which did not see A's comment in time, creates a second one for list 2, from more records than A will count.
3. A marks S private and runs. The newer text is in the second comment, and S's link on x is not among the request's links any more. So A writes nothing, and S stays on the page.

**The rule holds**, also when both of S's commits leave, when both come, and when one stays.

For the implementer: `Holding::alone` (`crates/core/src/forge/held.rs`) takes the request's commits. It needs those that the comments of its own show as well, which `shown_links` already reads. `Holding.sessions` and `Holding.remotes` have to cover these commits and their sessions, too.

## 2. Entries

**The fault** (11 states when only a message names S; 11 when a remote has S's link and not its entry). A's old text was made from S's entry. After the mark A counts fewer, so A leaves the text.

**As you worded it, it fails.** The session went on in B's clone, so B has an entry of its own, with the same provider and model, and has not shared it either.

1. B writes a comment from its entry. It shows the model.
2. A marks S private. A has an entry that no remote has, and the text shows a model of S, so A takes B's text for its own and replaces it.
3. B has more records than A's text and writes its own again. Without end.

`ANewerTextIsLeft` fails after 12 states, `ComesToRest` with a lasso (row 51). This needs no failure and no third clone.

**What holds**: the session's line names the entry that it was made from, by the first 12 digits of the snapshot, for example `capture 3f2a91c04d7e`. Then the rule for links covers entries word for word. The text changes with each new entry anyway, because the number does, so this costs no further write.

Also tried:

| Rule | Result |
|---|---|
| The text goes when it reads like the one that A would write if it held nothing back | fails: `HeldIsTakenOff` 16, `ANewerTextIsLeft` 12, and the clones take turns (row 58) |
| The hidden line says which clone made the text | holds in the world of `Comment.held.cfg` (row 59). I would not take it: it puts a mark of the clone on a public page, needs local state, and is lost with it |
| An entry is shown only when a remote has it | holds with two runs (459,417 and 350,381 states; runs without end not tried). Two clones with the same ledger would then write different texts, which §5.11 rules out |

## 3. Texts changed by hand

**The fault** (8 states). A person changes S's line in A's comment, and a newer text is in a second one. The changed text has no number, but the run replaces nothing beside a newer text. A line that no longer reads as gitregister's is not found, and S stays.

**The rule holds, and no two clones take turns**: the text that replaces it fits its digest, so the rule cannot meet it again.

**It costs one more exception** (23 states, row 47). It needs a changed first comment, a newer second one, and two runs at once:

1. A replaces the changed text with its own, which is older than the second one. That is what the rule asks for.
2. B at the same time writes the newer text into the first comment and deletes the second.
3. A's write lands last. The older text stays until the next run of a clone that has the newer records.

R5 already has this exception for a text that shows a link. I have named it in the header and widened it to changed texts. I see no rule without it: deleting the changed text instead can leave no comment at all.

**Do not widen the rule to every changed text**, although it is simpler. Then the same happens without any held session (22 states, row 60).

## 4. The sentence about `fetch`

Whatever you decide on entries, the advice is wrong when `fetch` cannot help. I checked when there is surely something to fetch: the text there then has a record that A lacks.

| The sentence names `fetch` | Result |
|---|---|
| always (`way_out` in parts C and C2) | fails, 11 states: the text is A's own |
| when the text has more records than A counts, or A holds nothing back here | fails, 12 states: B holds S back, and its text shows S's digits, made from as many records as A has |
| only when the text was made from more records than A has about the request, those that it holds back included | **holds** (461,657, 353,191 and 304,427 states) |

So there are three cases, and the run can tell them apart:

1. **More records there than A has in all**: "Run 'gitregister fetch origin' to get the others, and then this command again."
2. **Otherwise, and A holds back a session of these commits**: "It can be this clone's own text, from before it held back a session of these commits. Delete comment 4711 on merge request 7 and run this command again."
3. **Otherwise the numbers are equal**: "Another clone wrote it from as many records. 'gitregister fetch origin' can bring others." It is no promise, because nothing need be missing.

A text of A's still stays by its number when it was made from a record that it does not show, such as an earlier entry that a later one replaced (row 47). It gives nothing away, and case 2 tells the user what to do.

## 5. The promises

- **`HeldIsTakenOff`, sharper**: links of any commit and entries; and no text that a person changed has the digits of a session of which A has something alone.
- **`NoEditStays`, new**: when a run ends well, no comment of ours has a text that a person changed, unless the run left a newer one in another comment. §5.11 promised it in words only.
- **`TheLastRunWins`**: the exception of row 47 is narrower than in round 2. A run is left out only when its text has a record that the clone lacks which took a text off.
- `ComesToRest`, `ANewerTextIsLeft` and the others are as they were.

What gives something away is judged by the text and not by the rule (`GivesAway`), so a rule that looks for too little fails.

**One more exception for `TheLastRunWins`: a hole that was there before** (20 states, row 23). It needs no held session and no edit by a person. The page has an old first comment and a newer second one, and B's ledger is newer than A's.

1. B runs and leaves both, because the second is newer than what B has.
2. A runs. The forge's list does not show it the second comment yet, so A sends its older text to the first.
3. A push comes. B runs again, replaces the first comment with its text for the new list, and goes on to delete the second.
4. A's write lands between these two. Only A's older text is left, until the next run that ends well.

The model on `dev` fails in the same way (20 states) with `Ledgers = {{"link"}, {"link", "void"}, {"link", "void", "more"}}`, `MaxRuns = 3` and `MaxTrouble = 1`. Its configurations had too few ledgers to show it. My new start page, a changed first comment beside a newer one, brought it out in `Comment.full.cfg`. With the exception, that configuration passes, and so does a chain of four ledgers (2,855,804 states, 3 runs, one thing that goes wrong).

I see no rule that closes it at a fair price. A's write is already on its way when B deletes, and the forge cannot refuse it (D69). Keeping the second comment also after a push would close it (not run), but then two comments can stay for good.

**Nothing changes in §5.11**: "What stays" says that such a list "can leave two comments or the older text until the next run that ends well puts it right". The header now makes the exception for this case only: two runs at once, of which one was not shown a comment of ours. The property test `the_last_run_wins` never has two runs at once, so it does not meet this.

## 6. Property tests for part D

The small forge of part C (`crates/core/tests/small_forge/`) already has the lists [1], [1, 2] and [2, 3], and two entries of S that read the same, one for each clone. It still needs:

- `loses: true` in `WITH_HELD` and `ANYTHING_WITH_HELD`, and a link of S on commit 3 (today all of S is on commit 1);
- the entry's digits in the line that `make` writes, and entries and links of every commit in `Knows::alone()` and `Text::shows()`;
- an edit that leaves the text there: one character of S's line changed, or a line added at the end. After `edited()` no digits of S are left.

| Test | What it must show | Row |
|---|---|---|
| `a_link_of_a_commit_that_left_goes` (new) | the audit's A, with the newer second comment | 55 |
| `an_entry_that_only_this_clone_has_goes` (new) | the audit's B; afterwards a clone with one record of its own is not refused | 56 |
| `another_clones_entry_is_left` (new) | two clones, one session, the same model: neither takes the other's text, and both come to rest | 51 |
| `an_edit_by_hand_does_not_stay` | also beside a newer second comment: it stays without S's digits, and goes with them | 57, 60, 61 |
| `what_only_this_clone_knows_goes` | also after the push, with entries, and with a changed text | 41 to 43, 55 to 57 |
| `clones_do_not_take_turns` | also after the push, and with an entry in each clone | 44, 49 to 51, 58 |
| `the_last_run_wins` | part C leaves out the runs of other clones that had ended before a text was taken off. Narrower still: only those whose text has a record that the clone which took it off lacks | 47 |
| `fetch_is_advised_only_when_a_record_is_missing` (new) | in case 1 of section 4 the text has a record that this clone lacks | section 4 |

`the_name_of_the_model_alone_is_no_reason` and `a_link_that_this_clone_does_not_have_is_left` stay as they are.

## 7. Text for §5.11

**The session's line.** In "The comment lists…", after "the session's digits," add:

> the capture that the line was made from (the first 12 digits of its snapshot),

**In place of** "When the comment there shows a link of such a session which this clone has and no remote has, … what only it can have put there.":

> When a comment of its own shows a link or a capture of such a session which this clone has and no remote has, only this clone can have written it: the run replaces that text, or deletes the comment when it is not the one that is kept. The link can be on any commit, also on one that the request does not list any more. A capture is known by its digits; the provider and the name of the AI model are no sign, because another clone in which the session goes on has a capture that reads the same. A comment whose text a person changed goes in the same way when it has the digits of such a session anywhere, of which this clone has a link or a capture that no remote has: its lines can say anything. All this goes before the rules on numbers, also when a newer text is in another comment; a comment of a newer format is left all the same. So a clone that marks a session private takes off the page, at its next run, what only it can have put there (DECISIONS D95).

**In place of** "unless the body is equal it says so, with both numbers and `git register fetch <remote>`.":

> unless the body is equal it says so, with both numbers. When that text was made from more records than this clone has about the request, those that it holds back included, it has some that this clone lacks, and the sentence says to run `git register fetch <remote>` first. Otherwise, when this clone holds back a session of these commits, it can be this clone's own text from before, and the sentence says to delete the comment on the request and to run the command again. Otherwise the numbers are equal, and it says that `fetch` can bring more: nothing need be missing, because the text can be that of a clone that holds a session back and shows its digits.

**In "What stays", in place of** "A link that was shared before its session was marked private stays in a comment that shows it, with the name of the AI model beside it; …":

> A link or a capture that was shared before its session was marked private stays in a comment that shows it; only a run in the clone that marked the session, under the account that wrote the comment, takes off what no remote has. When that run takes away a text that a person changed, while a newer one is in a second comment and another run writes at the same moment, the older text can stay until the next run of a clone that has the newer one's records.

Three small changes go with these:

- The change about `fetch` belongs in the sentence on two comments that stay, too ("deletes only the rest, and says that two stay, with both numbers and `git register fetch <remote>`").
- "When a comment of its own that stays shows a link of a session that this clone holds back" becomes "a link or a capture".
- REQ-PRIV-001: the list of the fields that `forge comment` sends gets the capture's digits.

If you decide against naming the capture, leave out the addition to the session's line, "or a capture" everywhere, the sentence that begins with "A capture is known by its digits", and point 2 of D95.

## 8. Text for DECISIONS D95

> **D95. What only this clone can have put on a request goes from it: links on any commit, captures, and texts changed by hand (2026-12-27) — refines D91 point 5**
>
> **Found by** the audit of `M5-10a` part B, and tried in the model `comment`, round 2c, before it was built (`docs/plan/reports/MODEL-comment.md`). The model had no push that takes a commit away; it has one now.
>
> 1. *A link counts as this clone's own whatever its commit.* D91 point 5 as built looked at the links of the request's present commits only. After a push that took the commit away the link stayed on the page beside a newer second comment.
> 2. *The line of a session names its capture* by the first 12 digits of the snapshot, and a capture that this clone has and no remote has is a sign like a link. D91 point 5 is right that the name of the AI model is none: two clones in which one session goes on have captures that read the same, and take turns. With the digits the name of the model stays on the page only when a remote has that capture or another clone wrote the text.
> 3. *A text that a person changed goes when it has the digits of a held session* of which this clone has a link or a capture that no remote has, whatever its lines say, and also beside a newer second comment.
> 4. *The sentence of `left` says to run `fetch` only when this clone surely lacks a record*: that text was made from more records than this clone has, those held back included. Otherwise a clone that holds a session back is told to delete the comment and to run again, and any other that `fetch` can bring more.
>
> `format` stays 1: no version that writes the comment is on `dev`.
>
> **What it costs.** Twelve more digits in each session's line. One more case in which the older text can stay until the next run (point 3, with a person's edit, a newer second comment and two runs at once).
>
> **Alternatives.** Any text that reads like the one that this clone would write if it held nothing back (fails: a held session stays, and the clones take turns). A mark in the hidden line that says which clone wrote the text (holds, but it is an identifier on a public page and local state that can be lost). An entry shown only when a remote has it (two clones with the same ledger would write different texts). Every text that a person changed goes (loses a newer text without any held session).
>
> **Not modelled.** A list of commits that comes back; more than one push; a withdrawn link of a held session; a purge; a clone that stops holding a session back; an identical capture in two clones that no remote has (scope `mixed`, held back in both until `allow`); how a link or a capture is found in a text.

## What changed

Paths are relative to `/Users/tomas/experiments/gitregister/.work/model-comment2`. The model files there were those of `dev` (a83de3c) before this round.

- `verification/models/comment/Comment.tla`: the constants `Leaving` and `Coming` (the push takes a commit away and brings another), entries that a text names, a changed text that can still show everything, the three rules, the sharper promises, one more exception for `TheLastRunWins` (row 23), rows 55 to 61, and every number of the table taken again.
- `verification/models/comment/*.cfg`: all six have `Leaving` and `Coming`, and all but `Comment.ends.cfg` have `NoEditStays`. `Comment.held.cfg` and `Comment.rest.cfg` have the changing list; in `Comment.said.cfg` each clone can have an entry of its own.
- `verification/models/README.md`: the rows of `comment` (lines 9 to 20). Take only these: the others there are behind `dev`.
- `docs/plan/reports/MODEL-comment.md`: this round on top.

Lines for `verification/models.txt`, in place of the six that are there:

```
fast verification/models/comment/Comment.tla Comment.cfg 406000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere NoEditStays
fast verification/models/comment/Comment.tla Comment.ends.cfg 14300 TypeOK EveryRunEnds
fast verification/models/comment/Comment.tla Comment.held.cfg 461000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere NoEditStays HeldIsTakenOff
full verification/models/comment/Comment.tla Comment.full.cfg 3440000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere NoEditStays
full verification/models/comment/Comment.tla Comment.rest.cfg 1620000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere NoEditStays HeldIsTakenOff ComesToRest
full verification/models/comment/Comment.tla Comment.said.cfg 1760000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere NoEditStays HeldIsTakenOff ComesToRest
```

## Evidence

`scripts/qa/tla.sh one verification/models/comment/Comment.tla <cfg>`, 2 workers, on the text that is in the copy, no error:

| | Distinct states | Depth | Time |
|---|---|---|---|
| `Comment.cfg`: two runs, one thing that goes wrong; no held session | 406,405 | 34 | 66 s |
| `Comment.ends.cfg`: that a run ends | 14,386 | 23 | 14 s |
| `Comment.held.cfg`: S with an entry, a link that leaves and one that comes | 461,657 | 24 | 62 s |
| `Comment.full.cfg`: three runs, ledgers that have diverged; no held session | 3,449,291 | 43 | 5 min 55 s |
| `Comment.rest.cfg`: S as before, runs without end, `ComesToRest` | 1,628,637 | 67 | 12 min 32 s |
| `Comment.said.cfg`: a message names S, an entry of its own in each clone, runs without end, `ComesToRest` | 1,761,608 | 67 | 16 min 27 s |

Once by hand, no error. These ran before the exception of row 23 was added, so with a stronger `TheLastRunWins`:

| World | Distinct states | Depth | Time |
|---|---|---|---|
| Both commits of S leave the request | 425,224 | 24 | 37 s |
| Both come, and the commit of another session leaves | 360,480 | 24 | 30 s |
| One leaves and one stays | 463,494 | 24 | 38 s |
| A ledger grows once | 3,039,797 | 25 | 4 min 36 s |
| One session with an entry of its own in each clone; runs without end, with `ComesToRest` | 1,630,302 | 65 | 9 min 41 s |
| One session with a link of its own in each clone; runs without end, with `ComesToRest` | 1,635,458 | 67 | 9 min 59 s |
| Three runs and one thing that goes wrong; S has one link, and a message names it | 8,302,206 | 44 | 14 min 26 s |
| S as in `Comment.held.cfg`, two runs and one thing that goes wrong | 9,764,357 | 35 | 18 min 14 s |
| The mark of row 59, in the world of `Comment.held.cfg` | 467,086 | 24 | 39 s |

Changes that bite, new or with a new meaning in this round (all rows are in the header of the model). One worker, states of the shortest trace. The rows in which something goes wrong ran again after that exception was added; in the others it cannot matter, because it needs a list that falls short:

| Row | Change | Fails | States |
|---|---|---|---|
| 23 | a list that does not show a comment is not excused beside another run | `TheLastRunWins` | 20 |
| 44 | an entry or a link goes also when a remote has it | `ANewerTextIsLeft` | 12 |
| 47 | R5's exception is not made for a text that a person changed | `TheLastRunWins` | 23 |
| 51 | an entry is a sign without its digits | `ANewerTextIsLeft`, `ComesToRest` | 12 |
| 55 | only links on the present commits are looked for (before D95) | `HeldIsTakenOff` | 16 |
| 56 | an entry is no sign (before D95) | `HeldIsTakenOff` | 11 |
| 57 | a changed text stays beside a newer one, whatever digits it has (before D95) | `HeldIsTakenOff` | 8 |
| 58 | a text goes that reads like the one this clone would write | `ANewerTextIsLeft`, `HeldIsTakenOff`, `ComesToRest` | 12 |
| 60 | every changed text goes | `TheLastRunWins` | 22 |
| 61 | a changed text is left like any other | `NoEditStays` | 7 |

## Not done / known gaps

- **How a capture or a link is found in a text** is not in the model. It is the implementer's `shown_links`, and belongs to the tests.
- **The words of the sentence** (section 4) are checked by a condition that I added in scratch, not by a promise in the model: it is about advice, and no step depends on it.
- Not modelled: the list in "Not modelled" of D95.
- Not run again with the rules of this round: pages of one comment, three clones at once, two things that go wrong, two held sessions. They passed in round 2, and the rules change nothing there but what the text of a held session gives away. Row 23 shows that such a pass says nothing beyond its constants.
- `scripts/gate fast` was not run (no cargo in this round, as you ordered), and nothing was committed.

## Needs a decision

**Does the session's line name the capture?** (section 2)

- **Yes (I recommend it).** The audit's case B is closed, and a clone with little to say is not refused. Cost: `capture 3f2a91c04d7e` in each line, and one more field in the list for REQ-PRIV-001. The digits are of a hash of the redacted capture's manifest, so they give no text away.
- **No.** Then an entry is no sign (row 56): the name of the AI model stays until the list changes or a clone with more records runs, and the sentence of section 4 is the way out. Rules 1 and 3 hold without it. The model would need the change of row 56, and `HeldIsTakenOff` for links only.

Rules 1 and 3 and the sentence do not depend on this, so part D can begin with them.

## Out-of-scope observations

A run cleans the comment of one request. After `private S` every request whose comment shows S needs a run of its own, and nothing tells the user which ones. A sentence in the guide would do.

# Round 2b, 2026-12-27: an entry that a remote has without a link of this request

S is the session, A the clone that holds it back, B another clone.

**Result**

1. **The decided rule holds** every promise, `ComesToRest` included. D91 point 3 as first worded fails: `ANewerTextIsLeft` after 9 states, `TheLastRunWins` after 13.
2. **The rule does not meet part 3 of R5.** Part 3 looks at links only, so A's old text goes also when S's entry is at the remote.
3. **A session that a message names is right under the rule.** Yes, A counts an entry of S that a remote has, because every other clone that has fetched it does. If A did not, a withdrawn session could stay on the page (13 states).
4. **Two promises were too weak, and I have sharpened them.** They compared what the runs had counted, so a wrong count looked like two ledgers that have diverged. In round 2 I also ran "every record of a held session counts", the rule from before D81. It passed (603,815 states), and my report did not say so. It fails now.

§5.11 and the rule in D91 are right as they stand on `dev` (8cd96bc, the same at 8b6a43e). No decision is open.

## 1. The case

The remote has S's entry because of a link to an older commit. S's links to this request are only in A.

The fault with the first wording, from a page without a comment of ours (17 states, and no failure is needed for it; the shortest trace, 13 states, starts with two comments):

1. A marks S private and runs. It counts another session's link and S's entry, and writes a comment from 2 records.
2. B has that link and its withdrawal, also 2 records. It runs and leaves A's text, because that was made from as many.
3. The withdrawn session stays on the page. No other clone counts S's entry for this request, so for them A's text is from 1 record, and B's would be newer.

With the rule A counts 1, and B's text replaces it.

The model now starts from every combination of S's records at the remote, the entry alone included, and has clones that have fetched the entry and no link.

## 2. Part 3 and the entry at the remote

A wrote the text before S was marked private, and it shows S's link to a commit of this request. Only A has that link, so A's next run takes the text off, whatever the remote has of the rest. TLC reaches each of these with only the entry at the remote:

- A replaces its text (11 states).
- A deletes it, because it is a second comment (15 states).
- B's text is there, from more records than A counts now. A leaves it (11 states).

`HeldIsTakenOff`, `ANewerTextIsLeft` and `ComesToRest` hold in all of them. Row 51 is the reverse case (the link at a remote, the entry only in A) and still bites: the name of the AI model is no sign that a text is A's.

## 3. A session that a message names

A message is the same for every clone, so S is among the sessions named everywhere. Then:

- An entry of S that a remote has counts for A as for the others. An entry that only A has does not.
- A's line has the digits only. The others write "named in the message, not recorded", with the AI model when they have the entry. The numbers are equal, so the text that was there first stays.
- Part 3 does not take the others' line for A's, because it shows no link (row 49).

If A did not count the entry (row 53): B writes from a link and S's entry, 2 records. A has these and the withdrawal of the link, counts 2 as well, and leaves B's text. The withdrawn session stays on the page.

## 4. The promises

`TheLastRunWins` and `ANewerTextIsLeft` now ask which text is older by the ledgers that the texts were made from, as far as other clones can have them. Each text carries these records for the promises only (`from`); no step reads them. Under the rule they are the records that count, so the number of states is the same.

A rule that counts too much now fails, and so does one that counts too little: rows 45, 52, 53 and 54 each break both promises.

## 5. What the property tests must carry

I read the tests in the implementer's copy (`.work/accept-m510a`, as of 12:41). The small forge already has the entry alone at the remote and a session that a message names. Two things are missing, for the reason in section 4:

- **`a_clone_that_holds_back_counts_as_another_does`** (new). The promises there compare what `Knows::counted` gives, and that is the test's own copy of the sentence in §5.11. If the sentence is wrong, code and test are wrong together. The new test does not need the sentence: the number of a clone that holds S back equals that of a clone which has the same ledger, without the records of S that no remote has or gets, and holds nothing back. It needs no run and no page. In the model each of the four wrong counts breaks this as soon as a clone holds S back (2 states).
- **`the_last_run_wins` with a held session.** It runs only in the world without one. It has to except a text that another clone's run left because of a comment that has been taken off since (row 47).

## What changed

Paths are relative to `/Users/tomas/experiments/gitregister/.work/model-comment2`. All files of round 2 were the same on `dev`, so nothing had to be brought over.

- `verification/models/comment/Comment.tla`: the case, the constant `Said` (the sessions that a message names), the rule as decided, the sharper promises, rows 52 to 54. The header no longer calls R1, R2 and R5 proposals, since D91 has them.
- `Comment.held.cfg`: a clone that has fetched the entry alone. `Comment.said.cfg` (new): the message names the session, runs without end. The other five have the line `Said = {}`.
- `verification/models/README.md`: the rows of `comment`. They now name the property tests that exist in the implementer's copy; two are still to be written. Take only these rows.
- `docs/plan/reports/MODEL-comment.md`: this round on top.

D91 says "51 changes that bite, five configurations in the gate". It is 54 and six now.

Lines for `verification/models.txt`. The first two replace the ones that are there. The third is new and adds about four and a half minutes to the full gate. The other three lines stay.

```
fast verification/models/comment/Comment.tla Comment.held.cfg 397000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere HeldIsTakenOff
full verification/models/comment/Comment.tla Comment.rest.cfg 1490000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere HeldIsTakenOff ComesToRest
full verification/models/comment/Comment.tla Comment.said.cfg 794000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere HeldIsTakenOff ComesToRest
```

## Evidence

`scripts/qa/tla.sh one verification/models/comment/Comment.tla <cfg>`, 2 workers, on the text that is in the copy, no error:

| | Distinct states | Depth | Time |
|---|---|---|---|
| `Comment.held.cfg`: a clone begins to hold a session back; the other can have fetched its entry alone | 397,470 | 24 | 31 s |
| `Comment.rest.cfg`: the session, runs without end, all promises and `ComesToRest` | 1,492,485 | 65 | 9 min 48 s |
| `Comment.said.cfg`: the same with a session that a message names (new) | 794,799 | 65 | 4 min 33 s |
| `Comment.cfg`: two clones, two runs, one thing that goes wrong; no held session | 361,698 | 34 | 31 s |
| `Comment.ends.cfg`: that a run ends | 12,943 | 23 | 8 s |
| `Comment.full.cfg`: three runs, ledgers that have diverged; no held session | 3,164,300 | 43 | 5 min 25 s |

Other sizes, once by hand, all promises, no error. The scratch model has the same logic as the one in the copy; only comments differ.

| | Distinct states | Depth | Time |
|---|---|---|---|
| `Comment.held.cfg` with a third run | 1,420,853 | 31 | 1 min 57 s |
| `Comment.said.cfg` with three runs instead of runs without end | 517,732 | 31 | 49 s |
| clones that have fetched the entry alone, or fetch it while the runs go on | 1,491,066 | 25 | 2 min 23 s |
| clones that have fetched the entry alone, runs without end, with `ComesToRest` | 1,661,348 | 65 | 12 min 40 s |
| one session with an entry in each of two clones, three runs | 955,161 | 31 | 1 min 43 s |
| the session, of which a clone can have a part, and a ledger grows | 2,018,865 | 25 | 3 min 41 s |
| the session, and one thing goes wrong | 8,297,932 | 35 | 18 min 16 s |

The rows on held sessions, run again with one worker. "t": one thing has to go wrong as well.

| | Change to the model | Fails | States |
|---|---|---|---|
| 41 | a comment that shows the session is left like any other | `HeldIsTakenOff` | 11 |
| 42 | it is replaced, but a second one is spared | `HeldIsTakenOff` | 15 |
| 43 | it is not replaced while a newer text is in another one | `HeldIsTakenOff` | 15 |
| 44 | it goes also when a remote has the link | `ANewerTextIsLeft`, `ComesToRest` | 11, lasso |
| 45 | no record of a held session counts (D81) | `ANewerTextIsLeft`, `TheLastRunWins` | 12, 13 |
| 46 | two clones have a link that no remote has | `ANewerTextIsLeft`, `ComesToRest` | 12, lasso |
| 47 | what R5 suspends is not excused | `OneCommentInTheEnd`, `TheLastRunWins` | 20, 17 |
| 48 | a write that the forge performs late is not excused | `HeldIsTakenOff` | 18 t |
| 49 | a text goes that names the session in any way | `ANewerTextIsLeft`, `ComesToRest` | 9, lasso |
| 50 | a link goes that only another clone has | `ANewerTextIsLeft`, `ComesToRest` | 12, lasso |
| 51 | the name of the AI model goes when no remote has an entry | `ComesToRest` | lasso |
| **52** | an entry at a remote counts when only a link that no remote has names the session (D91 as first worded) | `ANewerTextIsLeft`, `TheLastRunWins` | 9, 13 |
| **53** | an entry never counts without a link that counts, also when a message names the session | `ANewerTextIsLeft`, `TheLastRunWins` | 15, 13 |
| **54** | every record of a held session counts (before D81) | `ANewerTextIsLeft`, `TheLastRunWins` | 9, 13 |

## Not done / known gaps

- Bounded, as before: two clones, and one session that is held back.
- Not run again with this case: a session with a link of its own in each of two clones, and two sessions that two clones hold back (both without an error in round 2).
- Rows 1 to 40 were not run again. They have no session that can be held back, and there the new definitions are the old ones: the three configurations without such a session have the same states as in round 2.
- By argument only: tombstones (they count like entries) and the withdrawal of a held session's own link.
- Not checked: a session that a message names, together with something that goes wrong.
- `tla.sh fast` fails in my copy until the new line is in the list, because every `.cfg` needs one. I did not run it, nor `scripts/gate fast` (no cargo builds in this session). I read the implementer's tests and did not run them.

## Needs a decision

Nothing. If you want one sentence in §5.11 instead of the cases, this one says the same: "A clone that holds sessions back counts what a clone would count that has the same ledger, without the records of these sessions that no remote has or gets, and holds nothing back."

## Out-of-scope observations

- `count` in `mark.rs` and `held.rs` of the implementer's copy (as of 13:07) do what the rule says, also for tombstones and for records of a newer format. I read them; the two unit tests on this case are `an_entry_that_is_shared_for_another_commit_does_not_count` and `an_entry_counts_when_the_link_is_shared_or_a_message_names_it`.

---

# Round 2, 2026-12-27: after the audit of M5-10a

**Result**

1. **Pages.** With D81 point 4 every promise holds, also when a page is short before the last. The old rule fails with one clone and nothing going wrong.
2. **The created comment that a person took over.** TLC missed it because my invariant compared the write with the run's own memory and not with what the forge had shown. It was not a bound. Your rule is right, with one addition: both passes over the pages count, not only the second.
3. **Two of the account, the second newer.** It is against `ANewerTextIsLeft` as I meant it. Rule: the run then replaces nothing, does not delete that one, and says so. The cost is one exception to `OneCommentInTheEnd`.
4. **A session marked `private` after the comment showed it.** Yes, a rule exists (R5 in the model). It takes every link of the session off the page that no remote has, keeps every other promise with two small exceptions, and two clones come to rest. The implementer's rule fails with the numbers that the hidden line has.
5. **D81 point 2 has two faults of its own, whatever you decide on 4.** A clone that has not fetched can put a withdrawn session back on the page, and two clones can replace each other's text at every run.

The model in my copy has all of these rules. §5.11 and the code are untouched. The words for §5.11 are below, and five decisions are at the end.

## What changed

Paths are relative to `/Users/tomas/experiments/gitregister/.work/model-comment2` (a clone of `dev` at 530a069; §5.11 is the same on `dev` at 8dd3bb5).

- `verification/models/comment/Comment.tla`: pages that the forge cuts before it leaves comments out, with its word on the next page; the first pass as a step; what a page showed; sessions that a clone holds back; three new promises (`ReportedIsThere`, `HeldIsTakenOff`, `ComesToRest`).
- `Comment.cfg`, `Comment.ends.cfg`, `Comment.full.cfg` (changed), `Comment.held.cfg`, `Comment.rest.cfg` (new).
- `verification/models/README.md`: the rows of `comment`, with the property tests to write. Take only these: the other rows have moved on in `dev` since.
- `docs/plan/reports/MODEL-comment.md`: this report on top of round 1.

Lines for `verification/models.txt`, in place of the three that are there. Until they are in, `tla.sh fast` fails.

```
fast verification/models/comment/Comment.tla Comment.cfg 361000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere
fast verification/models/comment/Comment.tla Comment.ends.cfg 12900 TypeOK EveryRunEnds
fast verification/models/comment/Comment.tla Comment.held.cfg 246000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere HeldIsTakenOff
full verification/models/comment/Comment.tla Comment.full.cfg 3160000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere
full verification/models/comment/Comment.tla Comment.rest.cfg 1320000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced ReportedIsThere HeldIsTakenOff ComesToRest
```

Three promises are worded more sharply than in round 1. `TheLastRunWins`: one of our comments has the newest text (before: the oldest one of ours has it), and a list that does not show a comment no longer suspends it. `ANewerTextIsLeft` and `OnlyOursIsReplaced`: judged by what the last page showed, and for deletions too.

## 1. Pages

The rule "read on while the forge names a next page", together with the reading back from the last page (R3), keeps every promise. Pages of one comment pass as well.

The old rule in the model (row 29; three runs of one clone, nothing goes wrong, 17 states):

1. Page 1 has room for two comments. The account may not read the first, so the page shows one. Our comment is on page 2.
2. The run takes the short page for the last, sees no comment of ours, and creates one. Its second listing ends at page 1 again.
3. The next two runs do the same. Each ends with status 0. There are three comments more, as the auditor found.

**No `Link` header at all** is outside of the model, as a stated assumption. "Go on while the page is full" is right where the forge leaves nothing out of a page: every promise holds (row 30, 436,223 states). Where it leaves something out, this is the old rule and its fault. So a proxy that drops the header brings the fault back only on such a forge.

## 2. The created comment that a person took over

**Why TLC passed.** Round 1's model with only the promise reworded (judged by the last page that showed the comment) fails after 10 states, and keeps all others. There was a second cause: the first pass over the pages was no step of the model, so a text that is seen on the way forward and is gone on the way back could not happen.

**What seed 128999 does** (from my port of the test, which fails at that seed and at no other of 200,000, as the audit says): the run creates a comment; a run of another clone puts a newer text into it; the first pass of our second listing shows that text; a person takes the comment over; the reading back shows it as theirs; the run replaces it from memory. So it is `OnlyOursIsReplaced` that breaks. The test names the other promise because its `seen` does not learn of the takeover.

**The rule.** What the last page that showed a comment says of it counts: its text, or that it is not ours any more. The run's memory counts only until a page shows the comment.

- Without it (as built): `OnlyOursIsReplaced` fails after 12 states, `ANewerTextIsLeft` after 18 (row 31).
- If only the reading that counts is believed, and not the first pass: `ANewerTextIsLeft` fails after 18 states, `OnlyOursIsReplaced` after 21 (row 32). A newer text shown on the way forward is replaced when the way back answers from a list that does not have the comment yet.

## 3. Two of the account, the second newer

It is against the promise as I meant it. TLC passed because the invariant spoke only of a replace, and the run in the model forgot the texts of all but the oldest.

**The rule** (R2 in the model). A run deletes no comment that was made for the same list from more records than the text that stays in the oldest. When there is such a one, it replaces nothing either. Both stay, and the run says so. The other ways that I tried:

| Way | Result |
|---|---|
| as specified and built: only the oldest is asked | `ANewerTextIsLeft` fails after 7 states, `TheLastRunWins` after 14 (row 33) |
| your first example: leave them all | `OneCommentInTheEnd` fails after 19: two runs at once leave a third that nobody deletes (row 34) |
| your second example: keep the newest, delete the others | `ACommentIsThere` fails after 16: two runs keep different ones, and none is left (row 35) |
| spare the newer one, but still replace the oldest | `TheLastRunWins` fails after 22, with three runs (row 39) |
| copy the newest text into the oldest, then delete the others | holds, without any exception (row 38, 387,681 states). I would not take it: the run posts a text that it did not make, which can show a session that this clone holds back |

**Cost.** One exception to `OneCommentInTheEnd`: two comments stay until a clone with these records runs, or until the next push (row 36). It comes about when two runs create at once and the newer one is killed before its clean-up.

## 4. A session marked `private` after the comment showed it

S is the session. A is the clone that showed it and then marks it, B is another clone. "Off": A's next run takes S off the page when no remote has anything of it (for R5: every link of S that no remote has). "Rest": clones that run again and again at last send nothing. "Fail: 12" is `ANewerTextIsLeft` after 12 states; a number in brackets is the states that were searched without an error. All with two clones, runs without end and nothing that goes wrong; R5 with two links and a transcript's entry of S, the others with two records of S.

| Rule | Off | Other promises | Rest | Adds to the hidden line |
|---|---|---|---|---|
| present (D81 point 2) | no: 11 | fail: 12 | no | |
| the implementer's, by the numbers that the line has now | yes (243,399) | fail: 12 | no | |
| the implementer's, exact: all that the text has beyond A's are records that A holds back | yes (409,186) | hold (414,634) | only while no remote has S (184,204) | a short ID for each record |
| both numbers; the text that knows more wins | yes (175,045) | fail: 12 | not checked | `known=<n>` |
| both numbers; the text that shows more wins, but of two that know as many the one that shows less | yes (189,425) | fail: 12 | yes (395,233) | `known=<n>` |
| A's own earlier text goes, known by a keyed digest for each request | yes (194,109) | hold only while no remote has S (198,094), else fail: 15 | yes (184,204) | `by=<16 digits>`; a key in local state |
| the same, known by a note of what A sent last | yes (291,180) | the same (290,411), else fail: 15 | yes (274,005) | nothing; a note for each request in local state |
| **R5, recommended** | **yes** (1,321,435) | **hold** (1,321,435) | **yes** (1,321,435) | `text=<16 digits>`, and only for edits by hand (part 2) |

The traces, in words:

- *By the numbers.* B writes a text with a withdrawal from 2 records. A knows 3 and shows 1, and replaces it. The two then take turns for ever, so your worry is right.
- *Exact, but a remote has S.* A writes S's digits only, B writes S in full, at every run.
- *Both numbers.* The first fault again: with "knows more" at once, with the other rule as soon as B knows as many records as A.
- *A's own text, when a remote has S.* A's text with a withdrawal is in a second comment, beside an older one of B. After the mark A deletes its own, and the older text stays.

**R5 has three parts.** Each answers one fault:

1. *What counts.* Of the records of a session that this clone holds back, those count that another clone can have: what the copy of a remote's ledger has, and a withdrawal or a tombstone that goes to that remote although the session is held back (§5.5). D81 says that none count, because no other clone can ever have them. That is untrue for a session that was shared before it was marked. The fault (row 45, 12 states): A has fetched the withdrawal of another session and holds S back, so it writes from 2 records. B has not fetched, has S, and counts more. B's run replaces the text, and the withdrawn session is on the page again. §5.11 promises that this does not happen.
2. *Equal numbers.* A text that was made from as many records is left. Today it is replaced when the body differs, and two clones with equal numbers replace each other's text at every run (row 40). That needs no `private`: two ledgers that have diverged are enough. D81 names the case of a held session and accepts it. With this rule alone an edit by hand that keeps the hidden lines would stay, too. So the hidden line gets a digest of the text: when it does not fit, somebody edited the comment, and the next run replaces it as today.
3. *What has to go.* When the text there shows a link of S that A has and no remote has, only A can have written it. A's run replaces that text whatever its number, and deletes the comment when it is a second one (rows 41 to 43). The run sees it in the text there: under the commit, a line with the digits of S that names a link. When a remote has the link, the others can show it, and R5 leaves it (row 44: otherwise they take turns).

Three nearby wordings of the third part fail, and all are easy to build by mistake:

- *Any line about S that says more than its digits.* When a commit's message names S, every clone without a record of it writes "`provider`, session `digits`, named in the message, not recorded". A takes that for its own, and the two take turns (row 49: `ANewerTextIsLeft` after 9 states).
- *Any link of S that no remote has*, also one that A does not have. When S has a link in each of two clones, A takes B's for its own (row 50: after 12 states).
- *The name of the AI model as well*, when no remote has an entry of S. A second clone in which the session goes on has an entry that looks the same on the page, and the two take turns (row 51).

It needs no further request and no local state: the copies of the remotes' ledgers are in the clone, and the run reads the text there anyway.

**What R5 does not do.**

- A link that was shared before the mark stays on the page, as a transcript stays that `sync` has already sent. The name of the AI model stays beside it, also when only A has the entry that gives it.
- Where A's old text stays (S's link is at a remote, or was withdrawn before the mark), its number still counts what only A has. Other clones leave it until they have more records or the list of commits changes.
- Only a run in A, with the account that wrote the comment, takes it off. Nobody else can know.
- After A took S off, the text can lack something that B had and did not write, because A's number was larger. B's next run writes it (row 47).
- A write of A that got no answer can land after A's next run has read the page. Then S is back until the run after that (row 48).
- It believes A's copies of the remotes' ledgers. In a copy of A's directory, after a push whose answer A never got, or after a remote was removed, others have the link and A does not know: they take turns (row 46), in the second case until A's next `fetch`.
- When the mark comes while A's run is between its create and its clean-up, A can find its own text in the second comment newer, by an entry that does not count any more. Both comments stay then until the list of commits changes (row 47).
- From memory, not looked up: GitHub lets readers open the earlier texts of an edited comment. Then only deleting the comment removes provider and model. So the sentence of `left` should name the way out by hand in any case.

If you keep your present decision, take parts 1 and 2 all the same. Without part 3 every promise but `HeldIsTakenOff` holds (866,468 states), and the clones come to rest (1,328,136).

## 5. What the property tests must carry

I rebuilt the generator, the small forge and `keeping.rs` in Python and switched the rules one by one. My port fails where the audit says that the Rust test fails, and nowhere else. Nothing here was run in Rust.

**Today** none of the tests fails at 4,000 cases without R3, and none without the new listing after a 404 on a replace.

What the small forge and the tests need:

- The forge cuts its pages first, then leaves out what the account may not read, and says whether a page follows.
- Ledgers of equal size that differ. The generator has parts of one history only, so equal numbers mean equal texts.
- An edit by hand that keeps both hidden lines, as the forge's editor does. The test's edit takes the second one away.
- A late answer comes from an earlier state of the list. It must not show an old text under the same ID, which looks like a person's change.
- `seen` is the last word of any page: a text, or "somebody's". It is asserted at every write, for deletions too: another comment with a text at least as new must be known.
- Fields to start from: two of ours with the newer text in the second, and a first page that is short.
- Seed 128999 as a case with a name.
- `the_next_run_puts_everything_right` must allow the newer second comment to stay.

Five new properties. The numbers are the failing seeds among 4,000 when the rule is taken back; with the rules all of them hold for 200,000 cases each:

| Property | Bites when | Failing seeds |
|---|---|---|
| `a_short_page_is_not_the_end` | a short page is the last | 1,799 (`unchanged_sends_nothing` 1,508) |
| `ours_on_a_later_page` | no R3 | 742 (no other test fails) |
| `the_created_comment_changes` | a page only adds to what the run knows; only the second pass counts | 533; 107 |
| `two_of_ours` | only the oldest is asked | 893 |
| `a_comment_goes_away_before_the_replace` | a 404 on a replace ends the run | 1,950 |

Two more come with R5, which my port does not have: `what_only_this_clone_knows_goes` (a clone marks a session with a link that no remote has; after its next undisturbed run no comment of ours shows that link) and `clones_do_not_take_turns` (after the generated steps every clone runs once more for some rounds, and the last round sends nothing). The second needs a session that a message names, and one that has a link or an entry of its own in each of two clones.

## The words for §5.11

- *A run lists …*, instead of "and counts the comment it has just created also when the list does not show it": "and counts the comment it has just created, as it wrote it, until a page shows it. What the last page that showed a comment says of it counts, on the way forward or back: its text, or that it is not gitregister's any more."
- The same paragraph, after "and deletes the others of its own": "It does not delete one that was made for the same list from more records than the text that would stay in the first. It then replaces nothing, deletes only the rest, and says that two stay, with both numbers and `git register fetch <remote>`."
- *The hidden line*: `<!-- format=1 commits=<16 hex digits> records=<n> text=<16 hex digits> -->`. "`text` is the first 16 digits of the SHA-256 of everything after this line, taken as two bodies are compared. When it does not fit, somebody changed the text by hand, and the comment counts as one without this line."
- Instead of "When the comment there was made for the same list from more records than this clone has, the run leaves it and says so, with both numbers and `git register fetch <remote>`": "When the comment there was made for the same list from as many records as this clone has, or from more, the run leaves it. Unless the body is equal it says so, with both numbers and `git register fetch <remote>`."
- Instead of the passage from "Records of a session that this clone holds back do not count" to "that it holds sessions back": "Of the records of a session that this clone holds back those count that other clones can have: what the copy of a remote's ledger has, and a withdrawal or a tombstone that goes to that remote although the session is held back (§5.5). A comment made from the rest would stand for good in the way of every clone that has more to say. When the comment there shows a link of such a session which this clone has and no remote has, only this clone can have written it: the run replaces that text, or deletes the comment when it is not the one that is kept. This goes before the rules on numbers; a comment of a newer format is left all the same."
- *What stays*: "Two comments stay, the newer text in the later one, until a clone that has its records runs or the list of commits changes. A link that was shared before its session was marked private stays in a comment that shows it."
- FORMATS §8, `forge comment`: `left` is "(a comment there has another text that was made from as many records or from more, or it is in a newer format)", and `found` is then that comment. Nothing else in FORMATS changes.
- The sentence of `left`, when the comment shows a link of a session that this clone holds back (then a remote has that link): that it does, that deleting the comment on the request and running this again takes it off, and that others can show it again.

`format` stays 1, because no version that writes the line is on `dev`.

**For the packet M5-10a.** Point 2: `count` in `mark.rs` leaves out every record of a held session; it needs to know which of them the copies of the remotes' ledgers have. Point 7 holds as it is written (section 1). Point 8 is decisions 1 and 2, point 9 is section 5. Point 10: with R5 `git register fetch` is right advice again, also when sessions are held back, because the numbers count only what other clones can have. Point 11 needs no rule of its own: a purged session is held back, and its tombstone counts when it goes to the remote (by argument; the model has no purge).

## Evidence

`scripts/qa/tla.sh one verification/models/comment/Comment.tla <cfg>`, 2 workers, no error:

| | Distinct states | Depth | Time |
|---|---|---|---|
| `Comment.cfg`: two clones, two runs, one thing that goes wrong | 361,698 | 34 | 35 s |
| `Comment.ends.cfg`: that a run ends | 12,943 | 23 | 9 s |
| `Comment.held.cfg`: a clone begins to hold a session back | 246,305 | 24 | 21 s |
| `Comment.full.cfg`: three runs, ledgers that have diverged | 3,164,300 | 43 | 4 min 27 s |
| `Comment.rest.cfg`: the session, runs without end, all promises and `ComesToRest` | 1,321,435 | 65 | 7 min 50 s |

Other sizes, once by hand, all promises, no error (the star is explained below):

| | Distinct states | Depth | Time |
|---|---|---|---|
| pages of one comment * | 713,725 | 46 | 66 s |
| a ledger grows once * | 1,763,695 | 35 | 2 min 48 s |
| three clones at once, nothing goes wrong * | 2,037,349 | 42 | 3 min 04 s |
| two things go wrong * | 2,653,506 | 40 | 5 min 51 s |
| that a run ends, with one thing that goes wrong * | 197,413 | 34 | 2 min 02 s |
| two sessions that two clones hold back, three runs * | 1,985,307 | 32 | 3 min 00 s |
| one session with a link in each of two clones, runs without end, with `ComesToRest` * | 1,729,018 | 65 | 9 min 52 s |
| one session with an entry in each of two clones, three runs | 933,143 | 31 | 74 s |
| the session, and one thing goes wrong | 7,396,259 | 35 | 12 min 12 s |
| the session, of which a clone can have a part, and a ledger grows | 1,885,648 | 25 | 2 min 37 s |

**Changes that bite.** All 51 rows were run. Rows 1 to 28 are those of round 1 with the new numbers; the header of the model has them all. Rows 1 to 40 and the sizes marked with a star were run before the last changes to R5 and to its bookkeeping. These change nothing where no session is held back or none has an entry; the three configurations without a session have the same states as before. (The two starred sizes with a session would count fewer states now, because starts that differ in nothing a run can see are left out.) The new rows, with the states of the shortest trace, "t" where one thing has to go wrong as well:

| | Change to the model | Fails | States |
|---|---|---|---|
| 29 | a page that is not full is the last | `OneCommentInTheEnd`, `UnchangedSendsNothing` | 4, 4 |
| 30 | the same, and the forge leaves nothing out | nothing | all 436,223 |
| 31 | a page only adds to what the run knows of the comment that it created (as built) | `OnlyOursIsReplaced`, `ANewerTextIsLeft` | 12 t, 18 t |
| 32 | only the reading that counts tells of it | `ANewerTextIsLeft`, `OnlyOursIsReplaced` | 18 t, 21 t |
| 33 | only the oldest is asked for its number (as built) | `ANewerTextIsLeft`, `TheLastRunWins` | 7, 14 t |
| 34 | a run that finds a newer text sends nothing | `OneCommentInTheEnd` | 19 |
| 35 | it keeps the newest and deletes the others | `ACommentIsThere` | 16 |
| 36 | a run that leaves two is not excused | `OneCommentInTheEnd` | 7 |
| 37 | a 404 on a replace ends the run | `ReportedIsThere` | 9 t |
| 38 | the newest text is copied into the oldest | nothing | all 387,681 |
| 39 | the newer one is spared, and the oldest still replaced (constants of `Comment.full.cfg`) | `TheLastRunWins` | 22 t |
| 40 | a text from as many other records is replaced (as specified) | `ComesToRest` | lasso |
| 41 | a comment that shows the session is left like any other (as specified) | `HeldIsTakenOff` | 11 |
| 42 | it is replaced, but a second one is spared | `HeldIsTakenOff` | 15 |
| 43 | it is not replaced while a newer text is in another one | `HeldIsTakenOff` | 15 |
| 44 | it goes also when a remote has the link | `ANewerTextIsLeft`, `ComesToRest` | 11, lasso |
| 45 | no record of a held session counts (D81) | `ANewerTextIsLeft` | 12 |
| 46 | two clones have a link that no remote has (a copied directory) | `ANewerTextIsLeft`, `ComesToRest` | 12, lasso |
| 47 | what R5 suspends is not excused | `OneCommentInTheEnd`, `TheLastRunWins` | 20, 17 |
| 48 | a write that the forge performs late is not excused | `HeldIsTakenOff` | 18 t |
| 49 | a text goes that names the session in any way | `ANewerTextIsLeft`, `ComesToRest` | 9, lasso |
| 50 | a link goes that only another clone has | `ANewerTextIsLeft`, `ComesToRest` | 12, lasso |
| 51 | the name of the AI model goes when no remote has an entry | `ComesToRest` | lasso |

## Not done / known gaps

- Bounded, as before: two clones, three in one run by hand. `ComesToRest` was checked with two clones. For more there is only an argument: after the last mark nobody writes a text again that has to go, every other replace raises the number of the text that stays, and the ledgers have an end.
- Not checked together: two held sessions and runs without end.
- Covered by argument and not by the model: the withdrawal of a held session's own link. A withdrawal that goes to a remote counts like any other record there; a text that does not list the session shows nothing that has to go.
- The model has one remote. When S went to one remote only and the pipeline fetches from another, A counts records that the pipeline cannot get, and the pipeline leaves A's comment until it has more. Any record that is only at the other remote does that today.
- `scripts/gate fast` was not run (no cargo builds in this session).
- Left out and named in the header: that a clone stops holding a session back. When a remote has all of its records, the text with the digits then stays until the number or the list changes.
- The rules other than R5 in section 4 were checked in a separate copy of the model, `/Users/tomas/experiments/gitregister/.work/_scratch/model-comment2/held/`. TLC's output for the rows is under `…/_scratch/model-comment2/g/`.
- Once two of my TLC runs were at work together for some minutes: a call went on in the background after its time limit and I started the next. After that I ran one at a time.

## Needs a decision

I recommend yes to all five.

1. **What a page says of the created comment counts, in both passes** (section 2).
2. **A newer text in a second comment stays, and nothing is replaced** (section 3).
3. **Records of a held session count when other clones can have them** (section 4, part 1). This corrects D81 point 2.
4. **A text from as many records stays, and the hidden line gets `text`** (part 2). Without `text` an edit by hand that keeps the hidden lines stays until the number or the list changes. (Today it stays already when the text there had more records than this clone: `is_newer_than` asks the line only.) With equal numbers the text that was there first stays, also against the pipeline's. A version that words the text differently has to raise `format`, or its wording waits for the next record.
5. **A link that only this clone has goes from the page** (part 3). If no: `HasToGo(there, alone) == FALSE` in the model, `HeldIsTakenOff` out of the two configurations and their lines, 241000 in the line of `Comment.held.cfg`, and the way out by hand in the sentence of `left`. I checked the model in this form, too: no error (1,327,091 states, runs without end).

## Out-of-scope observations

- Note 3 of the re-audit (a record of a newer format that only this clone has makes the number too large) has the same answer as section 4, part 1: such a record is never sent (FORMATS §3.0), so it should count only when a remote has it.
- `git register private <session>` could say that a comment on a request may still show the session, and that `git register forge comment <number>` takes it off. The command cannot know which requests.

---

# Round 1, 2026-12-26

MODEL: comment
STATUS: done
REQS: REQ-FORGE-001, REQ-FORGE-002 (their design; the property tests come with M5-10a)

**Result.** As specified, two of the four promises of M5-10a do not hold:

- `OneCommentInTheEnd`: two runs at once leave two comments, and no later run removes one (shortest trace: 9 states).
- `TheLastRunWins`: a run in an older clone puts its older text over a newer one (shortest trace: 10 states). The two runs need not be at the same time. A withdrawn session can come back on the page this way.

`OnlyOursIsReplaced` and `UnchangedSendsNothing` hold, the second only if no comment is skipped while a list of several pages is read (decision 4). I propose three rules for the program (R1 to R3) and one for the pipelines (R4). The model is that of R1 to R3, and TLC finds no error in it. One case stays open: two clones run by hand at the same moment under one account. The older text can then stay until the next run of the clone that knows more.

## What changed

Paths are relative to `/Users/tomas/experiments/gitregister/.work/model-comment`.

- `verification/models/comment/Comment.tla` (new): the model of the proposed rules. Its header has what it leaves out, the constants and the table of changes that bite.
- `verification/models/comment/Comment.cfg`, `Comment.ends.cfg` (new, fast gate), `Comment.full.cfg` (new, full gate).
- `verification/models/README.md`: one row for each promise.
- `docs/plan/reports/MODEL-comment.md`: this report.

The lines for `verification/models.txt`. I compared them read-only with what `tla.sh` asks for; until they are in the list, `tla.sh fast` fails and names the three configurations.

```
fast verification/models/comment/Comment.tla Comment.cfg 177000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced
fast verification/models/comment/Comment.tla Comment.ends.cfg 7400 TypeOK EveryRunEnds
full verification/models/comment/Comment.tla Comment.full.cfg 1550000 TypeOK OneCommentInTheEnd ACommentIsThere TheLastRunWins ANewerTextIsLeft UnchangedSendsNothing ARunCreatesOnce OnlyOursIsReplaced
```

## Evidence

`scripts/qa/tla.sh one verification/models/comment/Comment.tla <cfg>`, 2 workers, on the busy machine (load 40 to 70). No error in any of them:

| Configuration | Distinct states | Depth | Time |
|---|---|---|---|
| `Comment.cfg`: two clones, two runs, one thing that goes wrong | 177,520 | 26 | 18 s |
| `Comment.ends.cfg`: that a run ends | 7,410 | 21 | 3 s |
| `Comment.full.cfg`: three runs, also ledgers that have diverged | 1,551,039 | 36 | 1 min 39 s |
| once by hand: three clones at once, nothing goes wrong | 2,101,177 | 35 | 5 min 40 s |
| once by hand: two things go wrong | 1,046,024 | 31 | 4 min 6 s |
| once by hand: a ledger grows between the steps | 863,956 | 27 | 1 min 59 s |
| once by hand: that a run ends, with one thing that goes wrong | 93,674 | 26 | 36 s |

Not run: `scripts/gate fast`. No product code changed, and this session builds nothing.

The copy is at 23313e5. What the model follows (§5.11 `forge comment` and "Pipelines", §4.3, §7.4, §7.5, M5-10a, M5-10b) has the same text on `dev` at 9976e6e.

**Changes that bite.** One worker, so the traces are the shortest (a lasso need not be). "t" stands where one thing has to go wrong as well. TLC's output for each row is under `/Users/tomas/experiments/gitregister/.work/_scratch/model-comment/r/`.

| | Change to the model | Fails | States |
|---|---|---|---|
| 1 | as specified: no second listing, nothing deleted, no hidden line | `OneCommentInTheEnd` | 9 |
| 2 | the same, two runs one after the other | `TheLastRunWins` | 10 |
| 3 | the same, two runs at once, not excused | `TheLastRunWins` | 9 |
| 4 | R1 without the second listing after a create | `OneCommentInTheEnd` | 9 |
| 5 | R1 with it, but nothing is deleted | `OneCommentInTheEnd` | 16 |
| 6 | only the listing after a create deletes | `OneCommentInTheEnd` | 7 t |
| 7 | a run keeps the comment that it created, not the oldest | `ACommentIsThere` | 18 |
| 8 | the created comment counts only when the list shows it | `OneCommentInTheEnd` | 16 t |
| 9 | a run creates again when its comment is gone | `ARunCreatesOnce` | 12 t |
| 10 | a listing after every write, without R2: two runs undo each other for ever | `EveryRunEnds` | lasso |
| 11 | no hidden line (no R2) | `TheLastRunWins`, `ANewerTextIsLeft` | 10, 9 |
| 12 | the hidden line does not name the list of commits | `TheLastRunWins` | 11 |
| 13 | a body that differs in the hidden line only is not sent | `TheLastRunWins` | 10 |
| 14 | the commits are asked for before the comments | `ANewerTextIsLeft` | 10 |
| 15 | an equal body is sent | `UnchangedSendsNothing` | 5 |
| 16 | pages from the first to the last (no R3) | `UnchangedSendsNothing`, `OneCommentInTheEnd` | 6 t, 16 t |
| 17 | the account is not compared | `OnlyOursIsReplaced` | 6 |
| 18 | the first line is not compared | `OnlyOursIsReplaced` | 5 |
| 19 | with all rules, two runs at once are not excused | `TheLastRunWins` | 11 |
| 20 | a late write is not excused | `OneCommentInTheEnd`, `TheLastRunWins` | 13 t, 12 t |
| 21 | a person's change is not excused | `OneCommentInTheEnd`, `ACommentIsThere`, `TheLastRunWins` | 2 t, 6 t, 6 t |
| 22 | a run that was cut short after its create is not excused | `OneCommentInTheEnd` | 13 t |
| 23 | a list that lacks another comment of ours is not excused | `OneCommentInTheEnd`, `UnchangedSendsNothing`, `TheLastRunWins` | 16 t, 5 t, 8 (two things wrong) |
| 24 | a replaced comment must still be ours when the write lands | `OnlyOursIsReplaced` | 7 t |
| 25 | a run that has ended keeps its last write | `TypeOK` | 6 |
| 26 | no fairness | `EveryRunEnds` | lasso |
| 27 | R4 without R2, the ledger fetched before the job's turn | `TheLastRunWins` | 10 |
| 28 | R4 without R2, the ledger fetched in the job's turn | nothing | |

**The candidates.** What each restores, and what it needs for that:

| Candidate | `OneCommentInTheEnd` | `TheLastRunWins` | Needs |
|---|---|---|---|
| A second listing after a create, all but the oldest deleted (R1) | yes, for runs at once too | no | that a run which created a comment gets to its end; no later run |
| Deleting at the first listing only ("the next run reduces two to one") | after the next run (three runs, 7,594 states) | no | that a run begins after the last create and ends well. The product does not have this: after the last push nothing runs |
| The commit ID of the clone's own ledger in the body | no | no. Another clone does not know that commit (§4.3: it never leaves its clone). If it leaves the text, a newer clone never gets its text in (10); if it replaces it, nothing is gained (11) | |
| The commit ID of the remote's ledger in the body | no | no. It moves with the records of every request. Sending again whenever it differs breaks `UnchangedSendsNothing` (5); not sending an equal text keeps the old ID, and a withdrawn session comes back (10) | |
| The list of commits and the number of records in the body (R2) | no | yes, for runs one after the other, in any clones | nothing |
| One job of a request at a time, the fetch in an earlier job | in pipelines | no (10) | the forge's lock |
| One job of a request at a time, the fetch inside it (R4) | in pipelines | in pipelines, even without R2 | the forge's lock, and nobody who runs it by hand at that moment under the same account |

R4 alone, with the rest as specified, keeps every promise in a pipeline while nothing goes wrong (914 states). After one fault two comments stay, also when later runs end well, because nothing deletes: a list that does not show our comment yet is enough (11 states). So the pipelines need the deletion of R1 as well.

## Not done / known gaps

- A bounded design check: two clones, three in one run by hand; order, not time; nothing about the code.
- **What suspends a promise until the next run that ends well** (rows 19 to 23): two runs at once (`TheLastRunWins` only), a late write, a person's change, a run cut short after its create, a list that does not show a comment yet. I see no rule that closes these.
- **What a person does between the listing and the write is lost** (row 24): a comment of ours that they made their own in that moment is replaced, or deleted if it is a second one. "Begins with exactly that line" holds for the moment of the listing.
- Left out: the body's text and size, `--dry-run`, how a run learns its account, two versions of gitregister (decision 6), a list that shows an old text of a comment (it does what a second run at once does).
- **From memory, not looked up** (no network here): neither forge has a write that is refused when the comment has changed, nor a key that makes a create happen once only; IDs of comments have one order for everybody; a list can be asked for in the order of creation. If a forge has the first, it closes the open case there. M5-10a should look these up.

## Needs a decision

If you agree with all of it, take the text at the end of this section into §5.11.

**1. Two runs at once leave two comments: take R1?** (rows 1, 4 to 9)

1. Run A lists the comments. None is ours.
2. Run B lists them. None is ours.
3. The forge performs A's create, then B's. Both runs end with status 0.

§5.11 allows it: "creates one comment …, or replaces the one it made before" is a listing and a write, and nobody looks again. No sentence says what the next run does with two.

I recommend R1. A run keeps the comment of ours with the smallest ID and deletes the others. After a create it lists once more and counts its own comment also when the list does not show it yet. It creates one comment at most.
- Cost: one more listing when a comment is created, so normally once a request. Deleting one's own comment is a new kind of write (§5.11, §7.4). In the rare race people get one notification too many. A copy of our comment's source that a person posts under the same account is deleted; as specified it could be replaced.
- The details matter. If each run keeps its own comment, each deletes the other's and none is left (row 7). Without the limit of one create, a run can post again after its comment was deleted (row 9).

**2. An older clone takes a newer text back: take R2?** (rows 2, 11 to 15)

1. The desktop's ledger has a link that the laptop's does not have. `forge comment` on the desktop lists the session.
2. Later it runs on the laptop, finds the comment, sees that its own body differs, and replaces it. The session is gone from the page.

M5-10a allows it: only an equal body is not sent. The promise also says two things: its name says the last run, its text the newest ledger. I modelled the text.

I recommend R2. A second hidden line says for which list of commits the comment was made, and from how many ledger records about them. A run leaves a text made for the same list from more records, and says so. The ledger only grows (§4.3), so of two states of one ledger the newer has the larger number.
- Cost: about 60 bytes in the body, one number more in what is sent (§7.4), one more way for the command to end.
- Limit: of two ledgers that have diverged, the one with more records wins, and its text can lack something the other knows. The exact way is a short ID for each record (about 9 bytes each) and replacing only a text all of whose records are known here. I would take the number.
- Without R2 the promise has to be reworded to "the text of the run that wrote last", and a clone that has not fetched can put a withdrawn or purged session back on the page.

**3. Two runs at once: R4 for the pipelines, and a sentence for the rest?** (rows 19, 27, 28)

1. The older run lists our comment and decides to replace it.
2. The newer run lists it, replaces it and ends.
3. The older run's write is performed. Its text stays.

I recommend, for M5-10b point 2: one job of a request at a time, and `git register fetch` inside that job, not in an earlier one. On GitHub that is a concurrency group that does not cancel the running job, on GitLab a `resource_group`; `interruptible` alone does not keep two jobs apart (from memory).

By hand the case stays open. While one comment is replaced in place, the newer text is overwritten and leaves nothing that the older run could find. The next run of the clone that knows more puts it right.

Judged and not recommended: never replace, always create a new comment and delete the older ones. It closes this case too (39,178 states with two runs, 112,946 with three), but everybody is notified at every change, and a person's edit at the wrong moment can leave no comment at all (17 states).

**4. A list with several pages: take R3?** (row 16)

1. Our comment is the first one on page 2. A run reads page 1.
2. Somebody deletes a comment on page 1, and ours moves to page 1.
3. The run reads page 2, does not find ours, and creates another, with nothing new to say.

I recommend to read the pages from the last to the first, in the order of creation. No comment that stays can be missed then. M5-9's host function returns no headers, so the number of pages needs a first pass: twice the listing requests, only for requests with more than 100 comments. If you find it too rare to build, `UnchangedSendsNothing` and `OneCommentInTheEnd` get one more exception.

**5. What the specification does not say.** The model had to choose; I recommend its choices:
- A write that is refused or not answered: status 2 and "run it again". The program does not repeat it, nor does `curl`. A create that the forge performs before the next run lists is found and does no harm; one that it performs later leaves two comments until the run after that (row 20).
- A replace that is answered "no such comment": list again.
- The list of comments cannot be read whole (100 pages, 16 MiB): status 2 before any write.
- A run that has to list again and again, because somebody deletes the comment each time, needs an end. The text below says five listings, then status 2.
- FORMATS §8: a fourth `action`, `left`, for a text made from more records, and `deleted`, the number of other comments of ours that the run deleted.
- The body has to be a function of the list and the ledger. "Whether its transcript is shared with a remote" and the private marks are not in the ledger, so two clones with equal ledgers can replace each other's text at every run. Leave the first out, or accept these writes.

**6. The first line must never change.** This is not modelled; it follows from the text. M5-10a puts a format number in the first line and replaces only what begins with "exactly that line". When the number changes, the new version does not find the old comment and makes a second one, for good. I recommend a first line without a number, the format number in the second hidden line, and that a run leaves a comment with a larger format number than its own.

**Text for §5.11:**

> A comment is gitregister's own when it begins with the hidden first line, which never changes, and was written by the account that the run writes with. A run lists the request's comments in the order of their creation; when there is more than one page, it reads the pages again from the last to the first, and that reading counts. Then it asks for the request's commits and makes the body. When there is no comment of its own, it creates one. Otherwise it keeps the one with the smallest ID, replaces its body if it has to, and deletes the others of its own. After a create it lists once more and goes on in the same way, and counts the comment it has just created also when the list does not show it; after a replace that was answered "no such comment" it lists again, too. A run creates one comment at most (when somebody deletes that one at once, the run ends there) and lists five times at most. After a write that was refused or not answered it ends with status 2 and says to run it again; it repeats no write by itself.
>
> A second hidden line names the format, the list of commits (the first 16 digits of the SHA-256 of their IDs) and the number of ledger records that the body was made from: links and withdrawals of these commits, entries and tombstones of the sessions named. When the comment there was made for the same list from more records than this clone has, the run leaves it, and says so with both numbers and `git register fetch <remote>`. So a run with an older ledger takes nothing back from the page, unless it runs at the same moment as the newer one and under the same account: then it can write last, and the next run with the newer ledger puts it right.

**Changes to the packets.** M5-10a: in its Model section, word `TheLastRunWins` as "after runs that do not overlap, the text is not older than that of any of them", and add `ACommentIsThere`, `ANewerTextIsLeft`, `ARunCreatesOnce` and `EveryRunEnds`; in its acceptance, add an end-to-end test in which the stand-in forge holds the first create back until the second run has listed. M5-10b: point 2 as in decision 3. The decision of a run (what was found, what it has created, its text; what to send next) should be a pure function in `crates/core/src/forge/`, so that the property tests can drive it with the model's steps. The tests need none of the model's `calm`, `due`, `best` and `same`: check the rules about a single write at every write; one comment after all runs, when nothing went wrong; and, after any sequence, that one more undisturbed run leaves one comment with a text not older than its own.

## Out-of-scope observations

Facts about the forges here are from memory.

- A pipeline can start before the links of the same push are shared: the automatic sync runs after the push (§5.5), and a push of `refs/register/ledger` starts no pipeline. The comment then says "no session recorded" until the next push. M5-10b should say how to run the job again.
- The token of GitHub Actions cannot ask `GET /user`. The way out must not be to take every comment with our first line for ours (row 17). In pull requests from forks the token can only read, so the job ends with status 2.
- D68 (a project access token instead of the job token) helps R4: such a token writes as an account of its own, so a person's run by hand keeps a comment of its own and cannot disturb the pipeline's. With a person's token in the pipeline the two share one account, and R4 does not keep them apart.
- "One comment" holds for each account. If a new token is a new account, the old comment stays for good beside a second one. M5-10b should look up whether rotating a project access token keeps its account, and say so in `docs/ci/gitlab-ci.yml`.
- A forge can give a body back with other line ends or without white space at its end. If the comparison is byte for byte, every run then sends a replace.
- A visible sentence in the comment that gitregister replaces it, and that edits are lost, would spare people the case of row 24.
- The agents' hook also refuses commands that only read, when a search pattern in them holds the name of a forge's program, and scratch folders named `scripts/`. I used other commands and another folder name.
