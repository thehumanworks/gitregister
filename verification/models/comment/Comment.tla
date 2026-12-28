------------------------------ MODULE Comment ------------------------------
(*
The one comment that `git register forge comment` keeps on a merge request or pull request.

WHAT IT MODELS
  ARCHITECTURE 5.11 ("How it is reached", for where a list ends; "forge comment" with "The protocol"; "Pipelines"),
  5.5 (what a clone holds back), 7.5 (status 2), 4.3 (the ledger only grows); DECISIONS D69, D81, D91 and D95;
  REQ-FORGE-001 and REQ-FORGE-002; the packets M5-10a and M5-10b (point 2). ARCHITECTURE 5.11 has these rules, and
  D95 the second part of R5. docs/plan/reports/MODEL-comment.md says how they were found. By their names in the table:

  R1  Of its own comments a run keeps the one with the smallest ID, and deletes the others. After it has created a
      comment it begins again at the listing, and after a replace that was answered "no such comment", too. It creates
      one comment at most. Whose a comment is and what it says is what the last page that showed it says. The comment
      that the run has just created counts, as the run wrote it, until a page shows it.
  R2  The comment says in a hidden line for which list of commits it was made, from how many records of the ledger
      about them, and a digest of its text. A text that does not fit its digest was changed by hand; it is replaced
      like one without that line. No other text is replaced that was made for the same list from as many records as
      the run has itself, or from more. None is deleted that was made from more records than the text which the run
      leaves in the comment that it keeps; when there is such a one the run replaces nothing either, but for what has
      to go by R5, and both stay. The list of commits is asked for after the comments.
  R3  The comments are asked for in the order of their creation, page after page while the forge names a next one. When
      there is more than one page they are read again from the last to the first, and that reading counts.
  R4  In a pipeline one job of a request runs at a time, and `git register fetch` is a part of that job. It is no step
      of this model: rows 27 and 28 show what it gives.
  R5  Of a session that the clone holds back from every remote the comment shows the digits only. Of the records about
      it those count that another clone can have: what a remote has, as far as the clone's copies of the remotes'
      ledgers say, and a withdrawal or a tombstone that goes there although the session is held back (5.5). An entry
      or a tombstone among them counts only when a link or a withdrawal among them names the session for these
      commits, or the message of a commit does. A link that only this clone has does not: a remote can have the entry
      because of a link to another commit, and then no other clone counts it here.
      A comment of ours that shows a link or an entry of such a session which this clone has and no remote has goes
      from the page, whatever the numbers say: it is replaced, or deleted when it is not the one that is kept. Only
      this clone can have written it. The link can be to a commit that the request does not list any more. The comment
      names an entry by digits of its own, so that one clone's is told from another's (row 51). A comment that a person
      changed goes in the same way when it has the digits of such a session anywhere, of which this clone has a link or
      an entry that no remote has: its lines can say anything.

THE WORLD
  One request on a forge that gitregister does not control, with its comments. Clones that each run the command, one
  run at a time: a person's clone, or a pipeline's job. Each has its ledger and writes with one account, the same as
  the others or another. The steps of a run are the calls to the forge: a page of the list, a write. Between any two
  of them another clone can take steps, a person can change the page, a push can change the list of commits, a ledger
  can grow, and a clone can begin to hold a session back. With the push one commit can leave the list and another can
  come, each with its links. The forge cuts the list into pages first and then leaves out what the account may not
  read, so a page can show fewer comments than it has room for while more follow (D81). A remote has some of the
  records about such a session, in any combination: also the entry alone. A person who changes a comment by hand can
  leave everything on the page that it showed.

WHAT IS PROMISED, AND WHEN
  Which of two texts is older is judged by the ledgers that they were made from, as far as another clone can have
  them, and not by the number that the rule gives (IsOlder). What only one clone can have put on the page is judged in
  the same way, by what a text shows and not by what the rule looks for (GivesAway). So a rule that counts too much, or
  looks for too much, breaks a promise, and so does one that does too little (rows 41 to 45 and 49 to 58).
  OneCommentInTheEnd, ACommentIsThere and TheLastRunWins speak of the moments when no run of the account is at work.
  The forge performs a write also when the comment has changed since it was read, so four things suspend them:
    - a comment of ours was changed by something else than a run at work, that is by a person, or by a write which the
      forge performed after its run had given up on it: all three;
    - a run was cut short after it had created a comment: OneCommentInTheEnd;
    - a list did not show a comment of ours that the run had not created itself: OneCommentInTheEnd;
    - two runs of one account were at work at once: TheLastRunWins, for the texts of these two. What a run that had
      ended before them wrote is not replaced by something older, unless such a list did not show one of the two a
      comment of ours: that run can put an older text into the first comment while the other one deletes the second,
      which had the newer text (row 23).
  The next run that begins after this and ends well makes them due again, with one exception: a run that finds two
  comments of ours and the newer text in the second leaves both (R2), and OneCommentInTheEnd waits for a run of a
  clone that has these records, or for the first run after the next push. R5 adds two. That newer text can be the
  run's own, with a record that does not count any more since the clone holds the session back and that the text does
  not show, such as an entry that a later one has replaced; both stay then, although nothing went wrong. And a clone
  takes a text off the page whatever the numbers say, so what it writes there can have fewer records than another
  clone's run had, which left that text, or a second one beside it, because it was made from more: TheLastRunWins then
  waits for the next run of a clone that has them. The product does not promise that a next run comes: status 2 asks a
  person for it, and a pipeline has one with the next push. Rows 19 to 23, 36 and 47 show that none of this can be
  left out.
  The other promises have no exception, but for UnchangedSendsNothing, HeldIsTakenOff and NoEditStays. The first does
  not speak of a run whose list did not show our comment. The other two do not either, nor of a run beside which a
  comment of ours was changed by something else than a run at work: a write that an earlier run of the clone gave up
  on can put the session back on the page (row 48). And NoEditStays does not speak of a run that leaves a newer text in
  another comment: what a person changed stays beside it then, unless it has to go by R5 (rows 57 and 60).

WHAT IT LEAVES OUT, AND WHY THAT IS SAFE
  - What the comment says. A text stands for its list of commits and the records it was made from; it shows the links
    that are not withdrawn, and by an entry the name of the AI model and the digits of that entry. That the same list
    and the same records give the same bytes, the digest, how a run finds a link or an entry in a text that is there,
    and the cut at 60,000 bytes belong to the tests.
  - A link to a commit that the request never listed. It is no record here; that a remote can have the entry of a
    session and no link of it is all that comes of it.
  - A push that is taken back, so that a list is there again that was there before. A text is made of its list and of
    records that only grow, so one from before is as good as a new one with the same number.
  - That a link of a session which a clone holds back is withdrawn, or that such a session is purged. A withdrawal that
    goes to a remote all the same counts like a link that a remote has, and a tombstone like an entry (R5). A text that
    does not list the session any more shows nothing that has to go, and stays by its number like any other.
  - What the program cannot use: a list that it cannot read whole, a refusal, no answer in time. The run ends with
    status 2 and sends nothing more, which is IsCutShort and can come at every step. `--dry-run` is a run that is cut
    short before its first write.
  - How a run learns which account it writes with. It knows it, and it is right.
  - That a clone stops holding a session back (`allow`). It has more to say then, like a clone whose ledger has grown.
  - The bound of five listings. A run needs it when a person deletes the comment each time; a run that gives up there
    is IsCutShort.
  - Two versions of gitregister. For R2 a comment of a newer format is one that was made from more records, and nobody
    looks for a session in it.
ASSUMED OF THE FORGE
  - It has no write that is refused when the comment has changed since it was read, and no key that makes a create
    happen once only (D69). With the first, two runs at once could not undo each other's text.
  - A comment keeps its ID and its author, and every run sees the same order of the IDs.
  - Its word on the next page is right for the list that it answers from. An answer without that word (no `Link` header
    at all) is outside of the model. The product then goes on while the page is full. That is right where the forge
    leaves nothing out of a page (row 30), and where it does, it is the fault of row 29.
  - The list shows the text that a comment has at that moment. An old text would do what a second run at once does.
ASSUMED OF A CLONE
  - A link or an entry that no remote has, as far as the clone's copies of the remotes' ledgers say, no other clone has.
    A copy of the clone's directory breaks that, a push whose answer never came does until the next fetch, and so does
    a remote that was removed. Two clones that recorded one session in the same state have the same entry, too; it
    worked in both then, so both hold it back until `allow` (5.5, scope `mixed`). The clones take turns when one of
    them holds the session back and the other does not (row 46).

THE CONSTANTS (Comment.cfg)
  Clones = {1, 2}      Two are enough for every row of the table.
  Ledgers = {{}, {"link"}, {"link", "void"}}
                       Three states of one ledger. The first and the last show the same, because the link is withdrawn
                       in the last, but they were not made from the same number of records.
  Private = {}         No session that can be held back.
  Said = {}            So no message of a commit names one.
  Leaving = {}         The push changes the list. No record leaves with a commit,
  Coming = {}          and none comes.
  PageSize = 2         100 in the product. With two a page can be short, and a comment can move to the page before.
  MaxRuns = 2          At once, or one after the other.
  MaxTrouble = 1       One thing that goes wrong is enough for every row.
  MaxGrowth = 0        Each clone keeps its ledger.
  Comment.ends.cfg checks that a run ends, without trouble. Comment.full.cfg has a third run, "the next one", and a
  fourth ledger that neither contains the others nor is contained in them. Comment.held.cfg has one session with an
  entry and two links that a clone can hold back, the commit of the one leaves with the push and that of the other
  comes; a clone that has fetched the entry alone; and nothing that goes wrong. Comment.rest.cfg has the same session
  and runs without end, for ComesToRest. Comment.said.cfg has runs without end, too, and a session that the message of
  a commit names, of which each of two clones can have an entry of its own. What was checked once by hand is in the
  report: pages of one comment, three clones at once, two things that go wrong, a ledger that grows, two sessions that
  two clones hold back, other lists of commits, one session with a link or an entry of its own in each of two clones,
  and one with one thing that goes wrong. No configuration has a state constraint.

CHANGES THAT BITE
  The change to this model, the property that fails, the states of the shortest trace (one worker; the states before a
  lasso closes are not given). The constants are those of Comment.cfg, but MaxTrouble is 0 where no "t" stands, to
  show that nothing else has to go wrong. For R5 they are those of Comment.rest.cfg, and of Comment.said.cfg where
  "said" stands, with two or three runs, and without end for ComesToRest.
    1  as first specified: no second listing, nothing deleted, no         OneCommentInTheEnd         7
       hidden line
    2  the same, two runs one after the other                             TheLastRunWins            12
    3  the same, two runs at once, not excused                            TheLastRunWins            12
   R1
    4  no second listing after a create                                   OneCommentInTheEnd         9
    5  a second listing, but nothing is deleted                           OneCommentInTheEnd         8
    6  only the listing after a create deletes                            OneCommentInTheEnd         8
    7  a run keeps the comment that it created, not the oldest            ACommentIsThere           21
    8  the created comment counts only when the list shows it           t OneCommentInTheEnd        19
    9  a run creates again when its comment is gone                     t ARunCreatesOnce           11
   10  a listing after every write, and no R2: two runs undo each         EveryRunEnds           lasso
       other
   31  a page only adds: it does not take away what the run knows of    t OnlyOursIsReplaced        12
       the comment that it created                                      t ANewerTextIsLeft          18
   32  only the reading that counts tells of that comment, not the      t ANewerTextIsLeft          18
       first pass                                                       t OnlyOursIsReplaced        21
   37  a replace that was answered "no such comment" ends the run,      t ReportedIsThere            9
       or it goes on to delete the others                               t ReportedIsThere            9
   R2
   11  no hidden line                                                     TheLastRunWins            12
                                                                          ANewerTextIsLeft           7
   12  the hidden line does not name the list of commits                  TheLastRunWins             8
   13  a body that differs in the hidden line only is not sent            TheLastRunWins            14
   14  the list of commits is asked for before the comments               ANewerTextIsLeft          12
   15  an equal body is sent                                              UnchangedSendsNothing      7
   33  only the comment that is kept is asked for its number              ANewerTextIsLeft           7
       (before D91)                                                     t TheLastRunWins            14
   34  a run that finds a newer text sends nothing at all                 OneCommentInTheEnd        19
   35  it keeps the newest and deletes the others                         ACommentIsThere           16
   38  it puts the newest text into the one that it keeps, and          t nothing fails
       deletes the others (the report says why not)
   39  it spares the newer text and still replaces the one that it      t TheLastRunWins            22
       keeps (constants of Comment.full.cfg)
   40  a text from as many other records is replaced (Ledgers =           ComesToRest            lasso
       {{"link"}, {"more"}}, Endless)
   60  every text that a person changed goes, also beside a newer one   t TheLastRunWins            22
       (constants of Comment.full.cfg)
   61  a text that a person changed is left like any other                NoEditStays                7
   R3
   16  pages from the first to the last                                 t UnchangedSendsNothing      6
                                                                        t OneCommentInTheEnd         6
   29  a page that is not full is the last                                OneCommentInTheEnd         4
                                                                          UnchangedSendsNothing      4
   30  the same, and the forge leaves nothing out of a page             t nothing fails
   R5
   41  a comment that shows the session is left like any other            HeldIsTakenOff            11
   42  it is replaced, but a second one is spared for its number          HeldIsTakenOff            15
   43  it is not replaced while a newer text is in another one            HeldIsTakenOff             8
   55  only links to commits that the request has now are looked for      HeldIsTakenOff            16
       (before D95)
   56  an entry is no reason, because the text does not say whose it      HeldIsTakenOff            11
       is (before D95)                                               said HeldIsTakenOff            11
   57  a text that a person changed stays beside a newer one, whatever    HeldIsTakenOff             8
       digits it has (before D95)
   51  the text does not say whose entry it shows, and it goes when  said ANewerTextIsLeft          12
       this clone has an entry and no remote has one: a second clone said ComesToRest            lasso
       in which the session goes on has one, too
   58  the text does not say it, and one goes that looks like what        HeldIsTakenOff            16
       this clone would write if it held nothing back (Ledgers =          ANewerTextIsLeft          12
       {{"link"}, {"link", "entry"}, {"link", "entry2"},                  ComesToRest            lasso
       {"link", "void", "entry2"}}, Private = Said =
       {{"entry", "entry2"}}, Leaving = Coming = {})
   59  the hidden line says which clone made a text, and a run            nothing fails
       replaces its clone's own (the report says why not)
   44  it goes also when a remote has the link                            ANewerTextIsLeft          12
                                                                          ComesToRest            lasso
   45  no record of a session that is held back counts (D81)              ANewerTextIsLeft          12
                                                                          TheLastRunWins            13
   46  two clones have a link that no remote has: a copied directory      ANewerTextIsLeft          12
                                                                          ComesToRest            lasso
   47  what R5 suspends is not excused; in the third line only       said OneCommentInTheEnd        20
       for a text that a person changed (Ledgers = {{"link"},             TheLastRunWins            17
       {"link", "void"}, {"link", "s1"}}, Private = Said =              t TheLastRunWins            23
       {{"s1"}}, Leaving = Coming = {})
   48  a write that the forge performs late is not excused (Ledgers     t HeldIsTakenOff            18
       = {{"link"}, {"link", "s1", "s2", "entry"}}, two runs)
   49  a text goes that names the session in any way: the message of      ANewerTextIsLeft          12
       a commit can name it, and every clone shows that (Ledgers =        ComesToRest            lasso
       {{"link"}, {"link", "entry"}, {"link", "void", "entry"},
       {"link", "s1", "entry"}}, Private = Said = {{"s1", "entry"}},
       Leaving = Coming = {})
   50  a link goes that another clone made of the same session            ANewerTextIsLeft          12
       (Ledgers = {{"link"}, {"link", "s1", "entry"},                     ComesToRest            lasso
       {"link", "s2", "entry"}, {"link", "void", "s2", "entry"}},
       Leaving = Coming = {})
   52  an entry that a remote has counts when only a link that no         ANewerTextIsLeft           9
       remote has names the session here (D91 as first worded)            TheLastRunWins            13
   53  an entry never counts without a link that counts, also when   said ANewerTextIsLeft          12
       the message of a commit names the session                     said TheLastRunWins            13
   54  every record of a session that is held back counts (before         ANewerTextIsLeft           9
       D81)                                                               TheLastRunWins            13
   whose comment it is
   17  the account is not compared                                        OnlyOursIsReplaced         8
   18  the first line is not compared                                     OnlyOursIsReplaced         5
   what suspends a promise
   19  two runs at once are not excused                                   TheLastRunWins            15
   20  a late write is not excused                                      t OneCommentInTheEnd        15
                                                                        t TheLastRunWins            16
   21  a person's change is not excused                                 t OneCommentInTheEnd         2
                                                                        t ACommentIsThere            8
                                                                        t TheLastRunWins             8
   22  a run that was cut short after its create is not excused         t OneCommentInTheEnd        15
   23  a list that does not show another comment of ours is not         t OneCommentInTheEnd         4
       excused; in the third line only beside another run (constants    t UnchangedSendsNothing      4
       of Comment.full.cfg)                                             t TheLastRunWins           20
   36  a run that leaves two comments is not excused                      OneCommentInTheEnd         7
   24  OnlyOursIsReplaced asks for our first line when the write        t OnlyOursIsReplaced         9
       lands
   the frame
   25  a run that has ended keeps its last write                          TypeOK                     8
   26  a run may stop for ever (no fairness)                              EveryRunEnds           lasso
   R4 without R2
   27  one job at a time, its ledger fetched before its turn              TheLastRunWins            12
   28  one job at a time, its ledger fetched in its turn (Clones =      t nothing fails
       {1}, MaxRuns = 3, MaxGrowth = 2; no page with two of ours).
       ANewerTextIsLeft is not asked: without R2 no number says
       which text is newer

WHAT IT DOES NOT SHOW
  It is bounded: two or three clones say nothing certain about five. It checks the design and not the code; the
  property tests do that (verification/models/README.md). It knows the order of events and no times.
*)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Clones,      \* who runs the command, as numbers from 1
  Ledgers,     \* the ledgers that a clone can have: sets of records about the commits and sessions of this request
  Private,     \* the sessions that a clone can hold back, each as the set of the records about it: links and entries
  Said,        \* those of them that the message of a commit of this request names
  Leaving,     \* the links and withdrawals whose commit the push takes from the list
  Coming,      \* those whose commit the push brings
  PageSize,    \* how many comments a page of the forge's list has room for
  MaxRuns,     \* how many runs begin in all
  MaxTrouble,  \* how many things go wrong in all: a run is cut short, a list lacks a comment, a person changes the page
  MaxGrowth,   \* how often a ledger grows in all
  MaxHeld,     \* how often a clone begins to hold a session back in all
  Endless      \* whether runs begin without end. If not, MaxRuns of them

ASSUME Said \subseteq Private

VARIABLES
  forge,       \* the request's comments, in the order in which they were made. The ID of a comment is its place here
  list,        \* the request's list of commits: 1, and 2 after the push
  account,     \* the account that each clone writes with
  ledger,      \* the ledger of each clone
  shared,      \* the records about such sessions that a remote has
  held,        \* the sessions that each clone holds back from every remote
  run,         \* what each clone's run of the command is doing
  late,        \* writes that their run gave up on and that the forge may still perform
  begun, trouble, grown,    \* how much of MaxRuns, MaxTrouble and MaxGrowth is used
  due, best, calm, same     \* kept for the promises only: no step reads them

vars == <<forge, list, account, ledger, shared, held, run, late, begun, trouble, grown, due, best, calm, same>>

Accounts == {"me", "other"}

----------------------------------------------------------------------------
(* What a comment says *)

\* "The comment lists the request's commits (as the forge gives them) with, for each, the sessions linked here" (5.11).
\* records: those that the body was made from and that count. digits: the sessions of which it holds "nothing beyond
\* [their] digits". from: what its clone had about this request, as far as another clone can have it. It is kept for the
\* promises only; no step reads it. Under R5 it is the same as records; the changes of rows 45 and 52 to 54 make the two
\* differ.
Text(l, records) == [list |-> l, records |-> records, digits |-> {}, from |-> records]

\* A text with a digest that does not fit, or with no hidden line (R2): a person changed it, or wrote it. This one has
\* nothing about a session that can be held back.
Edited == Text(0, {})
Texts  == [list : {0}, records : SUBSET UNION Private, digits : SUBSET Private, from : {{}}]
            \cup [list : {1, 2}, records : SUBSET UNION Ledgers, digits : SUBSET Private, from : SUBSET UNION Ledgers]

\* The entries of a session's transcripts. The second is a later one, made in the same clone or in another one in which
\* the session goes on.
Entries == {"entry", "entry2"}

\* What a reader sees of the records. "void" withdraws "link" (4.3), and the session is not listed any more. An entry
\* gives the AI model's name in the line of its session, and its own digits. Of two entries the later one is shown.
Shown(t) == LET seen == t.records \ UNION t.digits
            IN seen \ ((IF "void" \in seen THEN {"link", "void"} ELSE {})
                         \cup IF "entry2" \in seen THEN {"entry"} ELSE {})

\* What a person leaves of text t who changes a word of it: no digest fits it, and it can still show all that t showed.
\* Only what is about the sessions that can be held back matters here: what is shown of them, or else that their digits
\* are there. Every text has the digits of a session that the message of a commit names.
ByHand(t) == LET still == Shown(t) \cap UNION Private
             IN [Edited EXCEPT !.records = still, !.digits = {s \in t.digits \cup Said : s \cap still = {}}]

SaysTheSame(t, u) == t.list = u.list /\ Shown(t) = Shown(u) /\ t.digits = u.digits

\* R2: "the number of ledger records that the body was made from" (5.11). Records are only ever added to a ledger (4.3,
\* "Append-only rule"), so of two states of one ledger the newer has the larger number.
Number(t)     == Cardinality(t.records)
HasMore(t, u) == t.list = u.list /\ Number(t) > Number(u)

\* For the promises. Of two ledgers of which neither contains the other, none is older, and the text of either is right.
IsOlder(t, u) == t.list < u.list \/ (t.list = u.list /\ t.from # u.from /\ t.from \subseteq u.from)

\* The links and withdrawals whose commit is not on list l; and which of these records are about list l: "the links and
\* withdrawals of these commits, and the entries and tombstones of the sessions named" (5.11), by one of these links or
\* by the message of a commit. An entry can be there because of a link to another commit.
Elsewhere(l)      == CASE l = 1 -> Coming [] l = 2 -> Leaving [] OTHER -> {}
About(records, l) ==
  LET here == records \ Elsewhere(l)
  IN here \ UNION {t \cap Entries : t \in {s \in Private \ Said : s \cap here \subseteq Entries}}

\* R5: what another clone can have of the ledger of clone c. Not what is about a session that c holds back, unless a
\* remote has it.
ForOthers(c) == ledger[c] \ ((UNION held[c]) \ shared)

\* What clone c would write now. R5: those records count that would be about this request in another clone, too. So a
\* link that no remote has names no session there, and the entry of such a session does not count (row 52). Of a session
\* that c holds back the comment has the digits, when a link here or a message names it.
Made(c) == [list    |-> list,
            records |-> About(ForOthers(c), list),
            digits  |-> {t \in held[c] : t \in Said \/ ~(t \cap (ledger[c] \ Elsewhere(list)) \subseteq Entries)},
            from    |-> About(ForOthers(c), list)]

\* R5: what this clone has of the sessions that it holds back, and no remote has, for whatever commit. When a text shows
\* any of it, this clone wrote that text, before it held the session back.
Alone(c)              == (ledger[c] \cap UNION held[c]) \ shared

\* What has to go, before any number is looked at: a text that shows any of that. A text that a person changed can say
\* anything, so that one goes when it has the digits of a session with any of that.
Names(there, s)       == s \in there.digits \/ s \cap there.records # {}
HasToGo(there, alone) == IF there.list = 0 THEN \E s \in Private : s \cap alone # {} /\ Names(there, s)
                                           ELSE alone \cap Shown(there) # {}

\* R2: a run replaces no text that was made for the same list from more records than it has, or from as many. As many
\* are the same ones, and "an equal body is not sent" (5.11), or they are others.
IsLeft(there, mine, alone) == there.list = mine.list /\ Number(there) >= Number(mine) /\ ~HasToGo(there, alone)

\* For the promises, so that a change of the rule does not change them: a text that gives away what a clone has alone,
\* and a text without what one of these clones has to take off the page.
GivesAway(there, alone) == IF there.list = 0 THEN \E s \in Private : s \cap alone # {} /\ Names(there, s)
                                             ELSE alone \cap Shown(there) # {}
Rest(there, clones)     ==
  [there EXCEPT !.from = About(@ \ UNION {Alone(c) : c \in {d \in clones : GivesAway(there, Alone(d))}}, there.list)]

----------------------------------------------------------------------------
(* What the forge offers: a list of comments in pages, and three writes *)

\* The first line of a comment is "ours" (the hidden line, "which never changes in any version"), "none" (any other), or
\* "taken" (it was ours, and a person made the comment theirs by removing that line). "hidden" stands for a comment with
\* any line that the accounts of the runs may not read.
Written(by, line, text) == [by |-> by, line |-> line, text |-> text, there |-> TRUE]
Gone == [by |-> "other", line |-> "none", text |-> Edited, there |-> FALSE]

Listed == SelectSeq([i \in 1..Len(forge) |-> i], LAMBDA i : forge[i].there)

\* "A comment is gitregister's own when it begins with the hidden first line ... and was written by the account that the
\* run writes with" (5.11).
IsOurs(i, a) == forge[i].there /\ forge[i].line = "ours" /\ forge[i].by = a
Ours(a)      == {i \in 1..Len(forge) : IsOurs(i, a)}
Oldest(ids)  == CHOOSE i \in ids : \A j \in ids : i <= j

\* What the forge answers to "page p", when its list has the first n of the comments that are there: what the page
\* shows, and whether it names a next page. "A page that is not full is not the end by itself: a forge can leave out of
\* a page what the account may not read" (5.11).
Shows(p, n) ==
  {i \in {Listed[k] : k \in {m \in 1..n : (p - 1) * PageSize < m /\ m <= p * PageSize}} : forge[i].line # "hidden"}
NamesNext(p, n) == p * PageSize < n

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

\* at: "rest" (no run), "count" (asks for page after page, to learn how many there are), "look" (reads them back from
\* the last), "make" (makes the text and decides), "write" (a write is on its way). own: the comment that this run has
\* created, 0 when it has created none. place: the page that is asked for next. found: the comments of its own that the
\* run knows of, with their texts. made: the text of this run. alone: what only its clone has and holds back (R5).
\* shown: kept for the promises only, no step reads it. What the last page that showed a comment said of it, for those
\* that the run knows of and the one that it created.
None   == [i \in {} |-> Edited]
Theirs == Text(0, {"theirs"})

Resting == [at |-> "rest", own |-> 0, place |-> 0, found |-> None, shown |-> None, made |-> Edited,
            alone |-> {}, write |-> Nothing]
Looking == [Resting EXCEPT !.at = "count", !.place = 1]

\* "only when a person or a pipeline runs them" (5.11).
Begins(c) ==
  /\ run[c].at = "rest"
  /\ begun < MaxRuns \/ Endless
  /\ begun' = IF begun < MaxRuns THEN begun + 1 ELSE begun
  /\ run' = [run EXCEPT ![c] = Looking]
  /\ UNCHANGED <<forge, list, account, ledger, shared, held, late, trouble, grown>>

\* The run of clone c after the answer to its question, when the forge's list has the first n of the comments. R3: "A
\* list goes on while the answer names a next page"; "when there is more than one page, it reads the pages again from
\* the last to the first, and that reading counts" (5.11). A comment that stays is found then, whatever is added or
\* deleted meanwhile. R1: what a page says counts for every comment that it shows and the run knows of. Before the
\* reading that counts, that is only the one which it has just created.
After(c, n) ==
  LET r      == run[c]
      page   == Shows(r.place, n)
      ours   == {i \in page : IsOurs(i, account[c])}
      goesOn == r.at = "count" /\ NamesNext(r.place, n)
      counts == r.at = "look" \/ (r.place = 1 /\ ~goesOn)
      found  == (DOMAIN r.found \ page) \cup (IF counts THEN ours ELSE ours \cap DOMAIN r.found)
      known  == found \cup ({r.own} \ {0})
  IN [r EXCEPT !.at    = IF goesOn THEN "count" ELSE IF counts /\ r.place = 1 THEN "make" ELSE "look",
               !.place = IF goesOn THEN @ + 1 ELSE IF counts THEN @ - 1 ELSE @,
               !.found = [i \in found |-> IF i \in ours THEN forge[i].text ELSE @[i]],
               !.shown = [i \in known \cap (page \cup DOMAIN @) |->
                            IF i \in ours THEN forge[i].text ELSE IF i \in page THEN Theirs ELSE @[i]]]

ReadsPage(c) ==
  /\ run[c].at \in {"count", "look"}
  /\ run' = [run EXCEPT ![c] = After(c, Len(Listed))]
  /\ UNCHANGED <<forge, list, account, ledger, shared, held, late, begun, trouble, grown>>

\* "it keeps the one with the smallest ID" (5.11). What that one says when the run is done with it, if it replaces it.
Kept(found) == Oldest(DOMAIN found)
Leaves(found, mine, alone) == LET there == found[Kept(found)] IN IF IsLeft(there, mine, alone) THEN there ELSE mine

\* R2: the others that were made from more records than that. "It does not delete one that was made for the same list
\* from more records than the text that would stay in the first" (5.11).
Newer(found, mine, alone) ==
  {i \in DOMAIN found \ {Kept(found)} : HasMore(found[i], Leaves(found, mine, alone)) /\ ~HasToGo(found[i], alone)}

\* R1: "and deletes the others of its own" (5.11), one after the other.
Removal(found, mine, alone) ==
  LET others == DOMAIN found \ ({Kept(found)} \cup Newer(found, mine, alone))
  IN IF others = {} THEN Nothing ELSE Remove(Oldest(others))

\* "When there is no comment of its own, it creates one. Otherwise it keeps the one with the smallest ID, replaces its
\* body if it has to"; "A run creates one comment at most (when somebody deletes that one at once, the run ends there)"
\* (5.11). R2: it replaces nothing when a newer text is in another one.
Decision(own, found, mine, alone) ==
  IF found = None THEN (IF own = 0 THEN Create(mine) ELSE Nothing)
  ELSE IF \/ Newer(found, mine, alone) # {} /\ ~HasToGo(found[Kept(found)], alone)
          \/ Leaves(found, mine, alone) = found[Kept(found)] THEN Removal(found, mine, alone)
  ELSE Replace(Kept(found), mine)

Sends(r, write) == IF write = Nothing THEN Resting ELSE [r EXCEPT !.at = "write", !.write = write]

\* "Then it asks for the request's commits and makes the body" (5.11). R2: both are read after the comments.
Makes(c) ==
  /\ run[c].at = "make"
  /\ LET mine == Made(c)
     IN run' = [run EXCEPT ![c] = Sends([@ EXCEPT !.made = mine, !.alone = Alone(c)],
                                        Decision(@.own, @.found, mine, Alone(c)))]
  /\ UNCHANGED <<forge, list, account, ledger, shared, held, late, begun, trouble, grown>>

Without(found, i) == [j \in DOMAIN found \ {i} |-> found[j]]

\* The forge performs a write and answers it. "After a create it lists once more", "after a replace that was answered
\* with 'no such comment' it lists again, too" (5.11). Otherwise the run goes on to delete the others, and ends.
Lands(c) ==
  /\ run[c].at = "write"
  /\ LET r         == run[c]
         write     == r.write
         new       == Len(forge) + 1
         GoesOn(f) == Sends([r EXCEPT !.found = f], Removal(f, r.made, r.alone))
     IN /\ forge' = Performed(write, account[c])
        /\ run' = [run EXCEPT ![c] =
             CASE write.op = "create" -> [Looking EXCEPT !.own = new, !.found = [i \in {new} |-> write.text]]
               [] write.op = "replace" /\ ~forge[write.id].there -> [Looking EXCEPT !.own = r.own]
               [] write.op = "replace" /\ forge[write.id].there -> GoesOn([r.found EXCEPT ![write.id] = write.text])
               [] write.op = "remove" -> GoesOn(Without(r.found, write.id))]
  /\ UNCHANGED <<list, account, ledger, shared, held, late, begun, trouble, grown>>

----------------------------------------------------------------------------
(* What can happen beside them *)

\* The program is killed, a pipeline's job is cancelled, or the forge refuses, fails, or does not answer in time. "After
\* a write that was refused or not answered it ends with status 2 ...; it repeats no write by itself" (5.11).
IsCutShort(c) ==
  /\ run[c].at # "rest"
  /\ trouble < MaxTrouble
  /\ trouble' = trouble + 1
  /\ late' = IF run[c].at = "write"
               THEN late \cup {[write |-> run[c].write, by |-> account[c], n |-> trouble]}
               ELSE late
  /\ run' = [run EXCEPT ![c] = Resting]
  /\ UNCHANGED <<forge, list, account, ledger, shared, held, begun, grown>>

\* "a list that does not show a new comment yet" (5.11, "What stays"): the answer is made from a list that does not have
\* comment i of ours, nor those that came after it. It can also fail to name the page that they are on.
Before(i)   == Cardinality({j \in 1..(i - 1) : forge[j].there})
Lacks(c, i) == run[c].at \in {"count", "look"} /\ run'[c] = After(c, Before(i)) /\ run'[c] # After(c, Len(Listed))

MissesOne(c) ==
  /\ run[c].at \in {"count", "look"}
  /\ trouble < MaxTrouble
  /\ trouble' = trouble + 1
  /\ \E i \in Ours(account[c]) :
       /\ After(c, Before(i)) # After(c, Len(Listed))
       /\ run' = [run EXCEPT ![c] = After(c, Before(i))]
  /\ UNCHANGED <<forge, list, account, ledger, shared, held, late, begun, grown>>

\* "a write that the forge performs late" (5.11, "What stays") ...
LandsLate(l) ==
  /\ forge' = Performed(l.write, l.by)
  /\ late' = late \ {l}
  /\ UNCHANGED <<list, account, ledger, shared, held, run, begun, trouble, grown>>

\* ... or never.
IsLost(l) ==
  /\ late' = late \ {l}
  /\ UNCHANGED <<forge, list, account, ledger, shared, held, run, begun, trouble, grown>>

\* After the last run nobody would see a change any more, so none is made then.
IsGoingOn == begun < MaxRuns \/ \E c \in Clones : run[c].at # "rest"

\* "a comment that a person changes or deletes meanwhile" (5.11, "What stays").
SomebodyChanges(page) ==
  /\ IsGoingOn
  /\ trouble < MaxTrouble
  /\ trouble' = trouble + 1
  /\ forge' = page
  /\ UNCHANGED <<list, account, ledger, shared, held, run, late, begun, grown>>

\* A person changes the text of a comment of ours and leaves the first line.
SomebodyEdits(i) ==
  /\ \E c \in Clones : IsOurs(i, account[c])
  /\ SomebodyChanges([forge EXCEPT ![i] = [@ EXCEPT !.text = ByHand(@)]])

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

\* The branch of the request gets other commits: one can leave, and another can come.
SomebodyPushes ==
  /\ IsGoingOn
  /\ list = 1
  /\ list' = 2
  /\ UNCHANGED <<forge, account, ledger, shared, held, run, late, begun, trouble, grown>>

\* A capture, a link, a withdrawal, a sync or a fetch in a clone, at any moment (4.3, 5.3, 5.5). What another clone has
\* about a session that can be held back comes over a remote only.
LedgerGrows(c) ==
  /\ IsGoingOn
  /\ grown < MaxGrowth
  /\ grown' = grown + 1
  /\ \E more \in Ledgers :
       /\ ledger[c] \subseteq more /\ ledger[c] # more
       /\ (more \ ledger[c]) \cap UNION {ledger[d] : d \in Clones \ {c}} \cap UNION Private \subseteq shared
       /\ ledger' = [ledger EXCEPT ![c] = more]
  /\ UNCHANGED <<forge, list, account, shared, held, run, late, begun, trouble>>

\* `git register private <session>`, or the session has worked outside of the repository since (5.5, scope `mixed`).
HoldsBack(c) ==
  /\ IsGoingOn
  /\ Cardinality({p \in Clones \X Private : p[2] \in held[p[1]]}) < MaxHeld
  /\ \E t \in Private \ held[c] : t \cap ledger[c] # {} /\ held' = [held EXCEPT ![c] = @ \cup {t}]
  /\ UNCHANGED <<forge, list, account, ledger, shared, run, late, begun, trouble, grown>>

Finished ==
  /\ \A c \in Clones : run[c].at = "rest"
  /\ begun = MaxRuns
  /\ late = {}
  /\ UNCHANGED vars

----------------------------------------------------------------------------
(* When a promise is due (the header, "What is promised, and when") *)

\* "clean" stands for HeldIsTakenOff and NoEditStays.
Promises == {"one", "there", "newest", "clean"}

\* What this step does to the run of clone c. Only IsCutShort ends a run, and only MissesOne moves it, with trouble.
Began(c)     == run[c].at = "rest" /\ run'[c].at # "rest"
EndedWell(c) == run[c].at # "rest" /\ run'[c].at = "rest" /\ trouble' = trouble
WasCut(c)    == run[c].at # "rest" /\ run'[c].at = "rest" /\ trouble' # trouble
Missed(c)    == trouble' # trouble /\ \E i \in Ours(account[c]) : Lacks(c, i)

AtWork(a) == {c \in Clones : account[c] = a /\ run[c].at # "rest"}

\* After this step two runs of the account are at work.
AreTwo(a) == Cardinality({c \in Clones : account[c] = a /\ run'[c].at # "rest"}) > 1

\* For a run that ends in this step: its text, what only its clone has and holds back, and the comments of its own that
\* it knows of then.
Ending(c) == IF run[c].at = "make" THEN Made(c) ELSE run[c].made
Hides(c)  == IF run[c].at = "make" THEN Alone(c) ELSE run[c].alone
Known(c)  == IF run[c].write.op = "remove" THEN Without(run[c].found, run[c].write.id) ELSE run[c].found

\* The promises to account a that this step suspends.
Disturbed(a) ==
  LET beside == run' = run            \* a step of nobody at work: of a person, or a late write
  IN (IF \E c \in Clones : account[c] = a /\ WasCut(c) /\ run[c].own # 0
        THEN {"one"} ELSE {})
     \cup (IF \E c \in Clones : /\ account[c] = a /\ trouble' # trouble
                                /\ \E i \in Ours(a) : Lacks(c, i) /\ \E j \in Ours(a) \ {run[c].own} : j >= i
        THEN Promises \ {"there", "newest"} ELSE {})
     \cup (IF beside /\ Ours(a)' # Ours(a)
        THEN Promises ELSE {})
     \cup (IF beside /\ \E i \in Ours(a) : forge'[i].text # forge[i].text
        THEN Promises \ {"one", "there"} ELSE {})

Newest(texts) == {t \in texts : \A u \in texts : ~IsOlder(t, u)}

\* There is one comment of ours, and it is what this clone would write now.
IsNothingNew(c) ==
  \E i \in Ours(account[c]) : Ours(account[c]) = {i} /\ forge[i].text = Made(c)

\* The run that ends leaves a second comment, because that has a newer text than the run can make (R2).
LeavesTwo(c) == Known(c) # None /\ Newer(Known(c), Ending(c), Hides(c)) # {}

\* R5: that newer text is its own. Its clone holds a session back since the run made it, and a record that no remote has
\* does not count any more. The text does not show that record, or it would go.
LeavesItsOwn(c) ==
  LeavesTwo(c) /\ \E i \in Newer(Known(c), Ending(c), Hides(c)) : Known(c)[i].from \cap Hides(c) # {}

\* What the last page that showed comment i to the run of clone c said of it, or else what the run wrote.
Seen(c, i) == IF i \in DOMAIN run[c].shown THEN run[c].shown[i] ELSE run[c].found[i]

\* R5: the run of clone c replaces or deletes a comment that gives away what only c has. What it leaves can lack records
\* that a run of another clone had, and did not write because that comment, or a second one, was made from more.
TakesOff(c) == /\ run[c].write.op \in {"replace", "remove"}
               /\ run'[c] # run[c] /\ trouble' = trouble
               /\ GivesAway(Seen(c, run[c].write.id), run[c].alone)

\* Two runs of the account are at work after this step, and a list did not show one of them a comment of ours that was
\* there. (What else takes "clean" from a run suspends TheLastRunWins anyway.)
IsBlind(a) == AreTwo(a) /\ \E c \in Clones : account[c] = a /\ run'[c].at # "rest" /\ "clean" \notin calm'[c]

\* calm: the promises that nothing has disturbed since the run began. A run that begins beside a run which was
\*       disturbed does not have them either.
\* same: there was nothing new for the run at any moment since it began.
\* due:  the promises that hold when nobody is at work: what a run that ended well had in calm.
\* best: the newest of the texts of such runs.
Measured ==
  LET disturbed == [a \in Accounts |->
        Disturbed(a) \cup IF \E c \in AtWork(a) : EndedWell(c) /\ LeavesItsOwn(c) THEN {"one"} ELSE {}] IN
  /\ calm' = [c \in Clones |->
       IF run'[c].at = "rest" THEN {}
       ELSE (IF Began(c) THEN {p \in Promises : \A d \in AtWork(account[c]) : p \in calm[d]} ELSE calm[c])
              \ (disturbed[account[c]] \cup IF AreTwo(account[c]) THEN {"newest"} ELSE {})]
  /\ same' = [c \in Clones |-> run'[c].at # "rest" /\ (Began(c) \/ same[c]) /\ ~Missed(c) /\ IsNothingNew(c)']
  /\ due' = [a \in Accounts |->
       (due[a] \cup UNION {calm[c] \ ({"clean"} \cup IF LeavesTwo(c) THEN {"one"} ELSE {}) :
                             c \in {d \in AtWork(a) : EndedWell(d)}}) \ disturbed[a]]
  /\ best' = [a \in Accounts |->
       IF "newest" \in disturbed[a] \/ IsBlind(a) THEN {}
       ELSE Newest({t \in best[a] : \A c \in AtWork(a) : TakesOff(c) => t.from \subseteq ledger[c]} \cup
                     {Ending(c) : c \in {d \in AtWork(a) : EndedWell(d) /\ "newest" \in calm[d]}})]

----------------------------------------------------------------------------
(* The whole *)

\* The list begins with a comment that the accounts may not read. After it there is a comment of the same account that
\* is not ours; or one of another account with our first line, and one of ours from an earlier run; or two of ours, the
\* newer text in the second. Two runs at once leave the last when the newer one is cut short after its create, so
\* OneCommentInTheEnd is not due there. Clones of one account are told apart by their ledgers only, so one of each two
\* mirrored cases is enough; clones of two accounts have nothing to do with each other, so equal ledgers are enough.
\* shared: what two clones have went over a remote; what no clone has makes no difference while no ledger grows. A
\* remote can have an entry and no link of this request: the entry went there with a link to an older commit (5.5).
Hidden == Written("other", "hidden", Edited)
Most   == LET open == {records \in Ledgers : \A t \in Private : t \cap records = {}}
          IN CHOOSE records \in open : \A others \in open : Cardinality(others) <= Cardinality(records)

Init ==
  /\ list = 1
  /\ account \in {f \in [Clones -> Accounts] : f[1] = "me"}
  /\ ledger \in {f \in [Clones -> Ledgers] : \A c, d \in Clones : c < d =>
                   IF account[c] = account[d] THEN ~(f[d] \subseteq f[c] /\ f[d] # f[c]) ELSE f[c] = {} /\ f[d] = {}}
  /\ shared \in {some \in SUBSET UNION Private :
                   /\ \A c, d \in Clones : c # d => ledger[c] \cap ledger[d] \cap UNION Private \subseteq some
                   /\ MaxGrowth = 0 => some \subseteq UNION {ledger[c] : c \in Clones}}
  /\ forge \in { <<Hidden, Written("me", "none", Edited)>>,
                 <<Hidden, Written("other", "ours", Edited), Written("me", "ours", Text(1, {}))>>,
                 <<Hidden, Written("me", "ours", Text(1, {})), Written("me", "ours", Text(1, About(Most, 1)))>> }
               \cup {<<Hidden, Written("me", "ours", ByHand(Text(1, About(ledger[c], 1)))),
                               Written("me", "ours", Text(1, About(Most, 1)))>> : c \in Clones}
  /\ held = [c \in Clones |-> {}]
  /\ run = [c \in Clones |-> Resting]
  /\ late = {}
  /\ begun = 0 /\ trouble = 0 /\ grown = 0
  /\ due  = [a \in Accounts |-> IF Cardinality(Ours(a)) > 1 THEN {} ELSE {"one"}]
  /\ best = [a \in Accounts |-> {}]
  /\ calm = [c \in Clones |-> {}]
  /\ same = [c \in Clones |-> FALSE]

Works(c) == ReadsPage(c) \/ Makes(c) \/ Lands(c)

Happens ==
  \/ \E c \in Clones : Begins(c) \/ Works(c) \/ IsCutShort(c) \/ MissesOne(c) \/ LedgerGrows(c) \/ HoldsBack(c)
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
                              /\ forge[i].line \in {"ours", "none", "taken", "hidden"}
                              /\ forge[i].text \in Texts
                              /\ forge[i].there \in BOOLEAN
  /\ list \in {1, 2}
  /\ account \in [Clones -> Accounts]
  /\ ledger \in [Clones -> Ledgers]
  /\ shared \subseteq UNION Private
  /\ held \in [Clones -> SUBSET Private]
  /\ \A c \in Clones : /\ run[c].at \in {"rest", "count", "look", "make", "write"}
                       /\ run[c].own \in 0..Len(forge) /\ run[c].place \in 0..Len(forge)
                       /\ (run[c].place = 0) = (run[c].at \in {"rest", "make", "write"})
                       /\ DOMAIN run[c].found \subseteq 1..Len(forge)
                       /\ \A i \in DOMAIN run[c].found : run[c].found[i] \in Texts
                       /\ \A i \in DOMAIN run[c].shown : run[c].shown[i] \in Texts \cup {Theirs}
                       /\ run[c].made \in Texts /\ run[c].alone \subseteq UNION Private
                       /\ (run[c].write = Nothing) = (run[c].at # "write")
                       /\ calm[c] \subseteq Promises
                       /\ same[c] \in BOOLEAN
  /\ \A l \in late : l.by \in Accounts /\ l.write # Nothing
  /\ begun \in 0..MaxRuns /\ trouble \in 0..MaxTrouble /\ grown \in 0..MaxGrowth
  /\ \A a \in Accounts : due[a] \subseteq Promises /\ best[a] \subseteq Texts

\* "keeps one comment on a pull or merge request" (5.11), for each account that writes there.
OneCommentInTheEnd ==
  \A a \in Accounts : (AtWork(a) = {} /\ "one" \in due[a]) => Cardinality(Ours(a)) <= 1

\* What R1 needs beside it: runs that delete do not delete the last one.
ACommentIsThere ==
  \A a \in Accounts : (AtWork(a) = {} /\ "there" \in due[a]) => Ours(a) # {}

\* "So a run with an older ledger takes nothing back from the page: a session that was withdrawn or purged does not come
\* back because a clone that has not fetched ran last" (5.11). Where two comments stay, one of them has the newer text.
TheLastRunWins ==
  \A a \in Accounts : AtWork(a) = {} =>
    \A t \in best[a] :
      \E i \in Ours(a) : SaysTheSame(forge[i].text, t) \/ ~IsOlder(forge[i].text, Rest(t, Clones))

\* The part of it that holds with runs at once, too. What a run has seen of a comment is what the last page that showed
\* it said, in the first pass as well, or else what the run wrote. A run never replaces a text of which it has seen that
\* it is newer, and deletes a comment only while it knows of another one with a text that is not older.
ANewerTextIsLeft ==
  \A c \in Clones :
    LET r == run[c] IN
    /\ r.write.op = "replace" => ~IsOlder(r.write.text, Rest(Seen(c, r.write.id), {c}))
    /\ r.write.op = "remove"  =>
         \E i \in DOMAIN r.found \ {r.write.id} : ~IsOlder(r.found[i], Rest(Seen(c, r.write.id), {c}))

\* R5: when a run ends well, no comment of ours shows a link or an entry that its clone holds back and no remote has.
\* None that a person changed has the digits of a session of which the clone has such a link or entry. The header says
\* what suspends it.
HeldIsTakenOff ==
  [][\A c \in Clones : EndedWell(c) /\ "clean" \in calm[c] =>
        \A i \in 1..Len(forge') : IsOurs(i, account[c])' => ~GivesAway(forge'[i].text, Hides(c))]_vars

\* "Changes made to it by hand are lost" (the last line of the comment, 5.11): when a run ends well, no comment of ours
\* has a text that a person changed, unless the run has left a newer text in another one.
NoEditStays ==
  [][\A c \in Clones : EndedWell(c) /\ "clean" \in calm[c] /\ ~LeavesTwo(c) =>
        \A i \in 1..Len(forge') : IsOurs(i, account[c])' => forge'[i].text.list # 0]_vars

\* "An equal body is not sent" (5.11): a run with nothing new sends no write at all.
UnchangedSendsNothing ==
  \A c \in Clones : run[c].at = "write" => ~same[c]

\* "A run creates one comment at most" (5.11), whatever the forge's list shows.
ARunCreatesOnce ==
  \A c \in Clones : run[c].write.op = "create" => run[c].own = 0

\* A comment of somebody else is neither replaced nor deleted. A step of a run, or a late write, changes a comment only
\* when the account of that run wrote it and it had our first line. "It had": a person can remove that line between the
\* listing and the write, and the forge does not refuse the write then (row 24). But no write goes to a comment that the
\* last page which showed it to the run showed as somebody's.
OnlyOursIsReplaced ==
  [][/\ \A i \in 1..Len(forge) :
          (forge'[i] # forge[i] /\ trouble' = trouble) =>
             /\ forge[i].line \notin {"none", "hidden"}
             /\ \/ \E c \in Clones : run[c].write.id = i /\ account[c] = forge[i].by
                \/ \E l \in late : l.write.id = i /\ l.by = forge[i].by
     /\ \A c \in Clones :
          run'[c].write.op \in {"replace", "remove"} =>
             (run'[c].write.id \in DOMAIN run'[c].shown => run'[c].shown[run'[c].write.id] # Theirs)]_vars

\* A run that ends well says that a comment is there. It knows of one then: a page showed it or the run wrote it, and
\* the forge has not answered "no such comment" since. Or the one that it created is gone.
ReportedIsThere ==
  [][\A c \in Clones : EndedWell(c) =>
        \/ run[c].own # 0
        \/ /\ Known(c) # None
           /\ run[c].write.op = "replace" => forge[run[c].write.id].there]_vars

\* Clones do not take turns: when runs begin without end and nothing else changes any more, at last none sends anything.
ComesToRest == <>[][forge' = forge]_vars

\* A run ends, also when another one writes at the same time.
EveryRunEnds == \A c \in Clones : (run[c].at # "rest") ~> (run[c].at = "rest")
=============================================================================
