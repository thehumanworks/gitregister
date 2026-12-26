------------------------------ MODULE Comment ------------------------------
(*
The one comment that `git register forge comment` keeps on a merge request or pull request.

WHAT IT MODELS
  ARCHITECTURE 5.11 ("forge comment", "Pipelines"), 7.5 (status 2), 4.3 (the ledger only grows); DECISIONS D53
  point 12; REQ-FORGE-001 and REQ-FORGE-002; the packets M5-10a (points 1 and 2 of its design, its Model section) and
  M5-10b (point 2).

  As these stand (commit 23313e5) two of the four promises of M5-10a, OneCommentInTheEnd and TheLastRunWins, do not
  hold: rows 1 to 3 of the table. The model is that of the rules which docs/plan/reports/MODEL-comment.md proposes.
  ARCHITECTURE does not have them yet:

  R1  Of the comments of ours a run keeps the one with the smallest ID, and deletes the others. After it has created a
      comment it begins again at the listing, and counts that comment as found also when the list does not show it
      yet. After a replace that was answered "no such comment" it begins again, too. It creates one comment at most.
  R2  The comment says in a hidden line for which list of commits it was made, and from how many records of the ledger
      about them. A run leaves a text that was made for the same list from more records than it has itself. It asks for
      the list of commits after it has read the comments.
  R3  The list of comments is asked for in the order of their creation and, when it has more than one page, read from
      the last page to the first.
  R4  In a pipeline one job of a request runs at a time, and `git register fetch` is a part of that job. It is no step
      of this model: rows 27 and 28 show what it gives.

THE WORLD
  One request on a forge that gitregister does not control, with its comments. Clones that each run the command, one
  run at a time: a person's clone, or a pipeline's job. Each has its ledger and writes with one account, the same as
  the others or another. The steps of a run are the calls to the forge: a page of the list, a write. Between any two
  of them another clone can take steps, a person can change the page, a push can change the list of commits, and a
  ledger can grow.

WHAT IS PROMISED, AND WHEN
  OneCommentInTheEnd, ACommentIsThere and TheLastRunWins speak of the moments when no run of the account is at work.
  The forge performs a write also when the comment has changed since it was read, so four things suspend them:
    - a comment of ours was changed by something else than a run at work, that is by a person, or by a write which the
      forge performed after its run had given up on it: all three;
    - a run was cut short after it had created a comment: OneCommentInTheEnd;
    - a list did not show a comment of ours that the run had not created itself: OneCommentInTheEnd, TheLastRunWins;
    - two runs of one account were at work at once: TheLastRunWins, for the texts of these two. What a run that had
      ended before them wrote is not replaced by something older.
  The next run that begins after this and ends well makes them due again. The product does not promise that this run
  comes: status 2 asks a person for it, and a pipeline has one with the next push. Rows 19 to 23 show that none of the
  four can be left out. The other promises have no exception, but for UnchangedSendsNothing and a run whose list did
  not show our comment.

WHAT IT LEAVES OUT, AND WHY THAT IS SAFE
  - What the comment says. A text stands for its list of commits and the records it was made from; it shows the
    sessions whose link is not withdrawn. That the same list and the same records give the same bytes, and the cut at
    60,000 bytes, belong to the tests.
  - What the program cannot use: a list that it cannot read whole, a refusal, no answer in time. The run ends with
    status 2 and sends nothing more, which is IsCutShort and can come at every step. `--dry-run` is a run that is cut
    short before its first write.
  - How a run learns which account it writes with. It knows it, and it is right.
  - A person's edit that keeps the hidden lines. The next run compares the whole body, so it replaces the text unless
    that was made from more records than the run has.
  - A bound on how often one run begins again at the listing. The product needs one, because a person could delete the
    comment each time; a run that gives up there is IsCutShort.
  - Two versions of gitregister. The report says what a format number in the first line would do.
ASSUMED OF THE FORGE (from memory; the implementer looks it up)
  - It has no write that is refused when the comment has changed since it was read, and no key that makes a create
    happen once only. With the first, two runs at once could not undo each other's text.
  - A comment keeps its ID and its author, and every run sees the same order of the IDs.
  - The list can be asked for in the order in which the comments were made, in pages of one size.
  - The list shows the text that a comment has at that moment. An old text would do what a second run at once does.

THE CONSTANTS (Comment.cfg)
  Clones = {1, 2}      Two are enough for every row of the table.
  Ledgers = {{}, {"link"}, {"link", "void"}}
                       Three states of one ledger. The first and the last show the same, because the link is withdrawn
                       in the last, but they were not made from the same number of records.
  MaxRuns = 2          At once, or one after the other.
  MaxTrouble = 1       One thing that goes wrong is enough for every row but one.
  MaxGrowth = 0        Each clone keeps its ledger.
  Comment.ends.cfg checks that a run ends, without trouble. Comment.full.cfg has a third run, "the next one", and a
  fourth ledger that neither contains the others nor is contained in them. Three clones at once, two things that go
  wrong, and a ledger that grows were checked once by hand (the report has the numbers). No configuration has a state
  constraint. A page holds one comment, the size at which a list has the most pages.

CHANGES THAT BITE
  The change to this model, the property that fails, the states of the shortest trace (one worker). The constants are
  those of Comment.cfg, but MaxTrouble is 0 where no "t" stands, to show that nothing else has to go wrong.
    1  as specified: no second listing, nothing deleted, no hidden line      OneCommentInTheEnd        9
    2  the same, two runs one after the other                                TheLastRunWins           10
    3  the same, two runs at once, not excused                               TheLastRunWins            9
   R1
    4  no second listing after a create                                      OneCommentInTheEnd        9
    5  a second listing, but nothing is deleted                              OneCommentInTheEnd       16
    6  only the listing after a create deletes                            t  OneCommentInTheEnd        7
    7  a run keeps the comment that it created, not the oldest               ACommentIsThere          18
    8  the created comment counts only when the list shows it             t  OneCommentInTheEnd       16
    9  a run creates again when its comment is gone                       t  ARunCreatesOnce          12
   10  a listing after every write, and no R2: two runs undo each other      EveryRunEnds          lasso
   R2
   11  no hidden line                                                        TheLastRunWins           10
                                                                             ANewerTextIsLeft          9
   12  the hidden line does not name the list of commits                     TheLastRunWins           11
   13  a body that differs in the hidden line only is not sent               TheLastRunWins           10
   14  the list of commits is asked for before the comments                  ANewerTextIsLeft         10
   15  an equal body is sent                                                 UnchangedSendsNothing     5
   R3
   16  pages from the first to the last                                   t  UnchangedSendsNothing     6
                                                                          t  OneCommentInTheEnd       16
   whose comment it is
   17  the account is not compared                                           OnlyOursIsReplaced        6
   18  the first line is not compared                                        OnlyOursIsReplaced        5
   what suspends a promise
   19  two runs at once are not excused                                      TheLastRunWins           11
   20  a late write is not excused                                        t  OneCommentInTheEnd       13
                                                                          t  TheLastRunWins           12
   21  a person's change is not excused                                   t  OneCommentInTheEnd        2
                                                                          t  ACommentIsThere           6
                                                                          t  TheLastRunWins            6
   22  a run that was cut short after its create is not excused           t  OneCommentInTheEnd       13
   23  a list that does not show another comment of ours is not excused   t  OneCommentInTheEnd       16
                                                             MaxTrouble = 2  TheLastRunWins            8
                                                                          t  UnchangedSendsNothing     5
   24  OnlyOursIsReplaced asks for our first line when the write lands    t  OnlyOursIsReplaced        7
   the frame
   25  a run that has ended keeps its last write                             TypeOK                    6
   26  a run may stop for ever (no fairness)                                 EveryRunEnds          lasso
   R4 without R2
   27  one job at a time, its ledger fetched before its turn                 TheLastRunWins           10
   28  one job at a time, its ledger fetched in its turn                     nothing fails
       (Clones = {1}, MaxRuns = 3, MaxTrouble = 1, MaxGrowth = 2)

WHAT IT DOES NOT SHOW
  It is bounded: two or three clones say nothing certain about five. It checks the design and not the code; the
  property tests do that (verification/models/README.md). It knows the order of events and no times.
*)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Clones,      \* who runs the command, as numbers from 1
  Ledgers,     \* the ledgers that a clone can have: sets of records about the commits and sessions of this request
  MaxRuns,     \* how many runs begin in all
  MaxTrouble,  \* how many things go wrong in all: a run is cut short, a list lacks a comment, a person changes the page
  MaxGrowth    \* how often a ledger grows in all

VARIABLES
  forge,       \* the request's comments, in the order in which they were made. The ID of a comment is its place here
  list,        \* the request's list of commits: 1, and 2 after a push
  account,     \* the account that each clone writes with
  ledger,      \* the ledger of each clone
  run,         \* what each clone's run of the command is doing
  late,        \* writes that their run gave up on and that the forge may still perform
  begun, trouble, grown,    \* how much of MaxRuns, MaxTrouble and MaxGrowth is used
  due, best, calm, same     \* kept for the promises only: no step reads them

vars == <<forge, list, account, ledger, run, late, begun, trouble, grown, due, best, calm, same>>

Accounts == {"me", "other"}

----------------------------------------------------------------------------
(* What a comment says *)

\* "The comment lists the request's commits (as the forge gives them) with, for each, the sessions linked here" (5.11).
Text(l, records) == [list |-> l, records |-> records]

\* What a person leaves of a comment that they edit, or write themselves.
Edited == [list |-> 0, records |-> {}]
Texts  == {Edited} \cup {Text(l, records) : l \in {1, 2}, records \in Ledgers}

\* What a reader sees of the records. "void" withdraws "link" (4.3), and the session is not listed any more.
Shown(t) == IF "void" \in t.records THEN t.records \ {"link", "void"} ELSE t.records

\* R2: the number in the hidden line. Records are only ever added to a ledger (4.3, "Append-only rule"), so of two
\* states of one ledger the newer has the larger number.
Number(t) == Cardinality(t.records)

SaysTheSame(t, u) == t.list = u.list /\ Shown(t) = Shown(u)
IsEqual(t, u)     == SaysTheSame(t, u) /\ Number(t) = Number(u)       \* equal as whole bodies, with the hidden line
HasMore(t, u)     == t.list = u.list /\ Number(t) > Number(u)

\* For the promises. Of two ledgers of which neither contains the other, none is older, and the text of either is right.
IsOlder(t, u) == t.list < u.list \/ (t.list = u.list /\ t.records # u.records /\ t.records \subseteq u.records)

----------------------------------------------------------------------------
(* What the forge offers: a list of comments in pages, and three writes *)

\* The first line of a comment is "ours" (the hidden line that names gitregister and a format number), "none" (any
\* other), or "taken" (it was ours, and a person made the comment theirs by removing that line).
Written(by, line, text) == [by |-> by, line |-> line, text |-> text, there |-> TRUE]
Gone == [by |-> "other", line |-> "none", text |-> Edited, there |-> FALSE]

Listed == SelectSeq([i \in 1..Len(forge) |-> i], LAMBDA i : forge[i].there)

\* "only a comment that begins with exactly that line and was written by the same account as the current one is ever
\* replaced" (M5-10a, point 1).
IsOurs(i, a) == forge[i].there /\ forge[i].line = "ours" /\ forge[i].by = a
Ours(a)      == {i \in 1..Len(forge) : IsOurs(i, a)}
Oldest(ids)  == CHOOSE i \in ids : \A j \in ids : i <= j

Nothing          == [op |-> "nothing", id |-> 0, text |-> Edited]
Create(text)     == [op |-> "create", id |-> 0, text |-> text]
Replace(i, text) == [op |-> "replace", id |-> i, text |-> text]
Remove(i)        == [op |-> "remove", id |-> i, text |-> Edited]

\* The comments after a write. A comment that is not there any more cannot be replaced ("no such comment"), and one
\* that a person changed since it was read is replaced or deleted all the same.
Performed(write, by) ==
  CASE write.op = "create"  -> Append(forge, Written(by, "ours", write.text))
    [] write.op = "replace" -> IF forge[write.id].there
                                 THEN [forge EXCEPT ![write.id] = [@ EXCEPT !.line = "ours", !.text = write.text]]
                                 ELSE forge
    [] write.op = "remove"  -> [forge EXCEPT ![write.id] = Gone]

----------------------------------------------------------------------------
(* The steps of a run *)

\* at: "rest" (no run), "look" (reads the comments), "make" (makes the text and decides), "write" (a write is on its
\* way). own: the comment that this run has created, 0 when it has created none. place: the page that is read next, 0
\* before the first. found: the comments of ours in this listing. read: the text of the oldest of them. made: the
\* text of this run.
Resting == [at |-> "rest", own |-> 0, place |-> 0, found |-> {}, read |-> Edited, made |-> Edited, write |-> Nothing]
Looking == [Resting EXCEPT !.at = "look"]

\* "`git register forge comment [--remote <name>] [--dry-run] [<number>]`", "only when a person or a pipeline runs
\* them" (5.11).
Begins(c) ==
  /\ run[c].at = "rest"
  /\ begun < MaxRuns
  /\ begun' = begun + 1
  /\ run' = [run EXCEPT ![c] = Looking]
  /\ UNCHANGED <<forge, list, account, ledger, late, trouble, grown>>

\* "found by a hidden first line that only it writes" (5.11). One page is one answer of the forge. R3: the last page
\* comes first, so a comment that is there all the time is found, whatever is added or deleted meanwhile.
Page(c) == IF run[c].place = 0 \/ run[c].place > Len(Listed) THEN Len(Listed) ELSE run[c].place

Reads(c, isShown) ==
  /\ run[c].at = "look"
  /\ LET r      == run[c]
         isLast == Page(c) <= 1
         i      == Listed[Page(c)]
         takes  == Page(c) > 0 /\ isShown /\ IsOurs(i, account[c])
         found  == r.found \cup {i}
     IN run' = [run EXCEPT ![c] =
          [r EXCEPT !.at    = IF isLast THEN "make" ELSE "look",
                    !.place = IF isLast THEN 0 ELSE Page(c) - 1,
                    !.found = IF takes THEN found ELSE @,
                    !.read  = IF takes /\ Oldest(found) = i THEN forge[i].text ELSE @]]
  /\ UNCHANGED <<forge, list, account, ledger, late, begun, grown>>

ReadsPage(c) == Reads(c, TRUE) /\ UNCHANGED trouble

\* R1: the next of the others to delete. The specification does not say what a run does when it finds two of ours.
Removal(found) ==
  IF Cardinality(found) < 2 THEN Nothing ELSE Remove(Oldest(found \ {Oldest(found)}))

\* "creates one comment on a pull or merge request, or replaces the one it made before" (5.11). "A body that is equal
\* to the existing one is not sent" (M5-10a, point 1). R2: nor is one that was made from fewer records. R1: a run
\* creates one comment; when that is gone again, the run ends.
Decision(own, found, read, mine) ==
  IF found = {} THEN (IF own = 0 THEN Create(mine) ELSE Nothing)
  ELSE IF IsEqual(read, mine) \/ HasMore(read, mine) THEN Removal(found)
  ELSE Replace(Oldest(found), mine)

\* What was read is forgotten when no replace needs it, to have fewer states.
Sends(r, write) ==
  IF write = Nothing THEN Resting
  ELSE [r EXCEPT !.at = "write", !.write = write, !.read = IF write.op = "replace" THEN @ ELSE Edited]

\* "The request's commits are the forge's list; sessions are this clone's ledger's" (M5-10a, point 2). R2: both are
\* read after the comments.
Makes(c) ==
  /\ run[c].at = "make"
  /\ LET mine == Text(list, ledger[c])
     IN run' = [run EXCEPT ![c] = Sends([@ EXCEPT !.made = mine], Decision(@.own, @.found, @.read, mine))]
  /\ UNCHANGED <<forge, list, account, ledger, late, begun, trouble, grown>>

\* The forge performs a write and answers it. R1: a listing follows a create, and the new comment counts as found in
\* it, also when the list does not show it yet. A listing follows a replace of what is not there any more. Otherwise
\* the others of ours are deleted one by one, and the run ends.
Lands(c) ==
  /\ run[c].at = "write"
  /\ LET r     == run[c]
         write == r.write
         left  == r.found \ (IF write.op = "remove" THEN {write.id} ELSE {})
     IN /\ forge' = Performed(write, account[c])
        /\ run' = [run EXCEPT ![c] =
             CASE write.op = "create" ->
                    [Looking EXCEPT !.own = Len(forge) + 1, !.found = {Len(forge) + 1}, !.read = write.text]
               [] write.op = "replace" /\ ~forge[write.id].there -> [Looking EXCEPT !.own = r.own]
               [] OTHER -> Sends([r EXCEPT !.found = left], Removal(left))]
  /\ UNCHANGED <<list, account, ledger, late, begun, trouble, grown>>

----------------------------------------------------------------------------
(* What can happen beside them *)

\* The program is killed, a pipeline's job is cancelled, or the forge refuses, fails, or does not answer in time (30
\* seconds, M5-9). The run ends with status 2 (7.5) and does not repeat the write. The specification does not say so.
IsCutShort(c) ==
  /\ run[c].at # "rest"
  /\ trouble < MaxTrouble
  /\ trouble' = trouble + 1
  /\ late' = IF run[c].at = "write"
               THEN late \cup {[write |-> run[c].write, by |-> account[c], n |-> trouble]}
               ELSE late
  /\ run' = [run EXCEPT ![c] = Resting]
  /\ UNCHANGED <<forge, list, account, ledger, begun, grown>>

\* The forge's list does not show a comment of ours yet that is there. No specification says that a forge does this,
\* and none says that it does not.
MissesOne(c) ==
  /\ run[c].at = "look" /\ Page(c) > 0
  /\ IsOurs(Listed[Page(c)], account[c])
  /\ trouble < MaxTrouble
  /\ trouble' = trouble + 1
  /\ Reads(c, FALSE)

\* "a forge that answers a write with a failure after doing it" (M5-10a, Model): it does it now, or some time later ...
LandsLate(l) ==
  /\ forge' = Performed(l.write, l.by)
  /\ late' = late \ {l}
  /\ UNCHANGED <<list, account, ledger, run, begun, trouble, grown>>

\* ... or never.
IsLost(l) ==
  /\ late' = late \ {l}
  /\ UNCHANGED <<forge, list, account, ledger, run, begun, trouble, grown>>

\* After the last run nobody would see a change any more, so none is made then.
IsGoingOn == begun < MaxRuns \/ \E c \in Clones : run[c].at # "rest"

\* "a person who edits or deletes the comment" (M5-10a, Model).
SomebodyChanges(page) ==
  /\ IsGoingOn
  /\ trouble < MaxTrouble
  /\ trouble' = trouble + 1
  /\ forge' = page
  /\ UNCHANGED <<list, account, ledger, run, late, begun, grown>>

\* A person changes the text of a comment of ours and leaves the first line.
SomebodyEdits(i) ==
  /\ \E c \in Clones : IsOurs(i, account[c])
  /\ SomebodyChanges([forge EXCEPT ![i] = [@ EXCEPT !.text = Edited]])

\* A person makes a comment of ours their own: the first line goes, too.
SomebodyTakesOver(i) ==
  /\ \E c \in Clones : IsOurs(i, account[c])
  /\ SomebodyChanges([forge EXCEPT ![i] = [@ EXCEPT !.text = Edited, !.line = "taken"]])

\* A person deletes any comment, of ours or not: the pages of the list move.
SomebodyDeletes(i) ==
  /\ forge[i].there
  /\ SomebodyChanges([forge EXCEPT ![i] = Gone])

\* A person writes a comment with our first line, with an account that a clone uses.
SomebodyCopies(a) ==
  SomebodyChanges(Append(forge, Written(a, "ours", Edited)))

\* The branch of the request gets other commits.
SomebodyPushes ==
  /\ IsGoingOn
  /\ list = 1
  /\ list' = 2
  /\ UNCHANGED <<forge, account, ledger, run, late, begun, trouble, grown>>

\* A capture, a link, a withdrawal, a sync or a fetch in a clone, at any moment (4.3, 5.3, 5.5).
LedgerGrows(c) ==
  /\ IsGoingOn
  /\ grown < MaxGrowth
  /\ grown' = grown + 1
  /\ \E more \in Ledgers : /\ ledger[c] \subseteq more /\ ledger[c] # more
                           /\ ledger' = [ledger EXCEPT ![c] = more]
  /\ UNCHANGED <<forge, list, account, run, late, begun, trouble>>

Finished ==
  /\ \A c \in Clones : run[c].at = "rest"
  /\ begun = MaxRuns
  /\ late = {}
  /\ UNCHANGED vars

----------------------------------------------------------------------------
(* When a promise is due (the header, "What is promised, and when") *)

Promises == {"one", "there", "newest"}

\* What this step does to the run of clone c. Only IsCutShort ends a run, and only MissesOne moves it, with trouble.
Began(c)     == run[c].at = "rest" /\ run'[c].at # "rest"
EndedWell(c) == run[c].at # "rest" /\ run'[c].at = "rest" /\ trouble' = trouble
WasCut(c)    == run[c].at # "rest" /\ run'[c].at = "rest" /\ trouble' # trouble
Missed(c)    == run[c].at = "look" /\ run'[c].at # "rest" /\ trouble' # trouble /\ run'[c] # run[c]

AtWork(a) == {c \in Clones : account[c] = a /\ run[c].at # "rest"}

\* After this step two runs of the account are at work.
AreTwo(a) == Cardinality({c \in Clones : account[c] = a /\ run'[c].at # "rest"}) > 1

\* The promises to account a that this step suspends.
Disturbed(a) ==
  LET beside == run' = run            \* a step of nobody at work: of a person, or a late write
  IN (IF \E c \in Clones : account[c] = a /\ WasCut(c) /\ run[c].own # 0
        THEN {"one"} ELSE {})
     \cup (IF \E c \in Clones : account[c] = a /\ Missed(c) /\ Listed[Page(c)] # run[c].own
        THEN {"one", "newest"} ELSE {})
     \cup (IF beside /\ Ours(a)' # Ours(a)
        THEN Promises ELSE {})
     \cup (IF beside /\ \E i \in Ours(a) : forge'[i].text # forge[i].text
        THEN {"newest"} ELSE {})

Newest(texts) == {t \in texts : \A u \in texts : ~IsOlder(t, u)}

\* There is one comment of ours, and it is what this clone would write now.
IsNothingNew(c) ==
  \E i \in Ours(account[c]) : /\ Ours(account[c]) = {i}
                              /\ IsEqual(forge[i].text, Text(list, ledger[c]))

\* calm: the promises that nothing has disturbed since the run began. A run that begins beside a run which was
\*       disturbed does not have them either.
\* same: there was nothing new for the run at any moment since it began.
\* due:  the promises that hold when nobody is at work: what a run that ended well had in calm.
\* best: the newest of the texts of such runs.
Measured ==
  LET disturbed == [a \in Accounts |-> Disturbed(a)] IN
  /\ calm' = [c \in Clones |->
       IF run'[c].at = "rest" THEN {}
       ELSE (IF Began(c) THEN {p \in Promises : \A d \in AtWork(account[c]) : p \in calm[d]} ELSE calm[c])
              \ (disturbed[account[c]] \cup IF AreTwo(account[c]) THEN {"newest"} ELSE {})]
  /\ same' = [c \in Clones |-> run'[c].at # "rest" /\ (Began(c) \/ same[c]) /\ ~Missed(c) /\ IsNothingNew(c)']
  /\ due' = [a \in Accounts |->
       (due[a] \cup UNION {calm[c] : c \in {d \in AtWork(a) : EndedWell(d)}}) \ disturbed[a]]
  /\ best' = [a \in Accounts |->
       IF "newest" \in disturbed[a] THEN {}
       ELSE Newest(best[a] \cup {IF run[c].at = "make" THEN Text(list, ledger[c]) ELSE run[c].made :
                                   c \in {d \in AtWork(a) : EndedWell(d) /\ "newest" \in calm[d]}})]

----------------------------------------------------------------------------
(* The whole *)

\* The page has a comment of the same account that is not ours; or a comment of another account with our first line,
\* and one of ours from an earlier run. Clones of one account are told apart by their ledgers only, so one of each two
\* mirrored cases is enough; clones of two accounts have nothing to do with each other, so equal ledgers are enough.
Init ==
  /\ forge \in { <<Written("me", "none", Edited)>>,
                 <<Written("other", "ours", Edited), Written("me", "ours", Text(1, {}))>> }
  /\ list = 1
  /\ account \in {f \in [Clones -> Accounts] : f[1] = "me"}
  /\ ledger \in {f \in [Clones -> Ledgers] : \A c, d \in Clones : c < d =>
                   IF account[c] = account[d] THEN ~(f[d] \subseteq f[c] /\ f[d] # f[c]) ELSE f[c] = {} /\ f[d] = {}}
  /\ run = [c \in Clones |-> Resting]
  /\ late = {}
  /\ begun = 0 /\ trouble = 0 /\ grown = 0
  /\ due  = [a \in Accounts |-> {"one"}]
  /\ best = [a \in Accounts |-> {}]
  /\ calm = [c \in Clones |-> {}]
  /\ same = [c \in Clones |-> FALSE]

Works(c) == ReadsPage(c) \/ Makes(c) \/ Lands(c)

Happens ==
  \/ \E c \in Clones : Begins(c) \/ Works(c) \/ IsCutShort(c) \/ MissesOne(c) \/ LedgerGrows(c)
  \/ \E l \in late : LandsLate(l) \/ IsLost(l)
  \/ \E i \in 1..Len(forge) : SomebodyEdits(i) \/ SomebodyTakesOver(i) \/ SomebodyDeletes(i)
  \/ \E a \in {account[c] : c \in Clones} : SomebodyCopies(a)
  \/ SomebodyPushes

Next == (Happens /\ Measured) \/ Finished

\* The only fairness: a run that has begun goes on. The product has it, because a program that is not killed goes on,
\* and a request that gets no answer ends after 30 seconds (M5-9). That another run begins is not assumed.
Spec == Init /\ [][Next]_vars /\ \A c \in Clones : WF_vars(Works(c) /\ Measured)

----------------------------------------------------------------------------
(* The promises *)

TypeOK ==
  /\ \A i \in 1..Len(forge) : /\ forge[i].by \in Accounts
                              /\ forge[i].line \in {"ours", "none", "taken"}
                              /\ forge[i].text \in Texts
                              /\ forge[i].there \in BOOLEAN
  /\ list \in {1, 2}
  /\ account \in [Clones -> Accounts]
  /\ ledger \in [Clones -> Ledgers]
  /\ \A c \in Clones : /\ run[c].at \in {"rest", "look", "make", "write"}
                       /\ run[c].own \in 0..Len(forge) /\ run[c].place \in 0..Len(forge)
                       /\ run[c].found \subseteq 1..Len(forge)
                       /\ run[c].read \in Texts /\ run[c].made \in Texts
                       /\ (run[c].write = Nothing) = (run[c].at # "write")
                       /\ calm[c] \subseteq Promises
                       /\ same[c] \in BOOLEAN
  /\ \A l \in late : l.by \in Accounts /\ l.write # Nothing
  /\ begun \in 0..MaxRuns /\ trouble \in 0..MaxTrouble /\ grown \in 0..MaxGrowth
  /\ \A a \in Accounts : due[a] \subseteq Promises /\ best[a] \subseteq Texts

\* "at most one comment of ours per account stays after any two runs have ended" (M5-10a, Model).
OneCommentInTheEnd ==
  \A a \in Accounts : (AtWork(a) = {} /\ "one" \in due[a]) => Cardinality(Ours(a)) <= 1

\* What R1 needs beside it: runs that delete do not delete the last one.
ACommentIsThere ==
  \A a \in Accounts : (AtWork(a) = {} /\ "there" \in due[a]) => Ours(a) # {}

\* "the body after the last run is that of the newest ledger a run saw" (M5-10a, Model).
TheLastRunWins ==
  \A a \in Accounts : AtWork(a) = {} =>
    \A t \in best[a] : /\ Ours(a) # {}
                       /\ LET there == forge[Oldest(Ours(a))].text
                          IN SaysTheSame(there, t) \/ ~IsOlder(there, t)

\* The part of it that holds with runs at once, too: a run never replaces a text of which it saw that it is newer.
ANewerTextIsLeft ==
  \A c \in Clones : run[c].write.op = "replace" => ~IsOlder(run[c].made, run[c].read)

\* "a run with nothing new sends no write" (M5-10a, Model).
UnchangedSendsNothing ==
  \A c \in Clones : run[c].at = "write" => ~same[c]

\* A run sends the people of the request one new comment at most, whatever the forge's list shows.
ARunCreatesOnce ==
  \A c \in Clones : run[c].write.op = "create" => run[c].own = 0

\* "a comment of somebody else is never replaced" (M5-10a, Model), and never deleted. A step of a run, or a late write,
\* changes a comment only when the account of that run wrote it and it had our first line. "It had": a person can
\* remove that line between the listing and the write, and no forge refuses the write then (row 20).
OnlyOursIsReplaced ==
  [][\A i \in 1..Len(forge) :
       (forge'[i] # forge[i] /\ trouble' = trouble) =>
          /\ forge[i].line # "none"
          /\ \/ \E c \in Clones : run[c].write.id = i /\ account[c] = forge[i].by
             \/ \E l \in late : l.write.id = i /\ l.by = forge[i].by]_vars

\* A run ends, also when another one writes at the same time.
EveryRunEnds == \A c \in Clones : (run[c].at # "rest") ~> (run[c].at = "rest")
=============================================================================
