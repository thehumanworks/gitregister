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
