-------------------------------- MODULE Due --------------------------------
\* When the drain of a hook packs the store (ARCHITECTURE 5.1, "Packing"; DECISIONS D30, D96 point 9, D102; REQ-NFR-004).
\*
\* `Store.tla` has what a `git gc` does to the objects, and lets a drain pack whenever it has written, so what it promises holds
\* whatever the rule for that time is. This model is about the rule: a drain must not pack again and again while little comes,
\* and a store that grows must be packed at last, also where nobody ever runs `repair`.
\*
\* THE RULE. A note, `state/packed`, says what the store weighed when a drain last packed it. A drain that has written, and that
\* no command waits for, asks what the store weighs now.
\*   1. When that is more than the note says by a limit, the store is due. The drain writes the note first, with the weight of
\*      now. Then it does all that belongs to packing: missing indexes, files that are no object, one `git gc` that packs
\*      everything.
\*   2. When that has ended, well or not, it writes the note again, with the weight of then.
\*   3. When the store is not due and weighs less than the note says, the drain writes the note, with the weight of now.
\* A note that is not there counts as 0. So does one that this version cannot read, because it is damaged or of a newer version,
\* and it is replaced like any other. When the note cannot be written, nothing is packed. Nobody else writes it, and no clock is
\* asked.
\*
\* WHAT STANDS FOR WHAT
\*   a unit     a part of the limit. The weight is one number: the KiB of loose objects and packs, and so much more for each
\*              loose object and each pack. The limit is 100 MiB, or a quarter of the note where that is more. That it is higher
\*              where the store is large is not here: as long as a note stands it is one limit, and rule 3 only makes it lower
\*              (tried with the weights themselves, and a limit that is a part of the note: the promises about states and steps
\*              hold).
\*   more       by how much the store weighs more than the note says. Below zero it weighs less. The rule sees nothing else. It
\*              is counted up to the limit, because the rule asks for no more, and down to -Most.
\*   disk       the same for the note that the disk has. Nobody waits for the disk (D39), so after a power cut an older note can
\*              be there again.
\*   w.leaves   Git 2.34: what no ref reaches stays as single objects until it is two weeks old, whatever `gc` runs. In a
\*              session that grows this is nearly everything, because each capture takes the place of the one before it. And its
\*              `gc` takes out of the packs what no ref reaches any more, so the store can weigh more after it than before
\*              (tried). A newer Git puts all that into a pack of its own (`gc.cruftPacks=true`).
\*   harm       "file": a file has the name of a single object and is none. Git 2.56 ends its `gc` there. So does 2.34 while
\*              that file is younger than two weeks and no ref needs its object; after that its `gc` gets through and deletes
\*              the file (tried with both). "object": what only a person can put right, and every `gc` ends there until then: an
\*              object that a ref needs has no whole copy, or a file is there that nobody but a person may take away (D96, point
\*              7.3).
\*
\* WHAT IT ASSUMES (`Fairness`). Hooks go on. Not every drain meets a command that waits or a note that cannot be written, and
\* not every packing is killed, before its `gc` or in it.
\*
\* A TEST that carries these promises has to count as the steps here do. One that begins its counts again wherever the code
\* writes the note sees nothing when the second note is left out for a store that got heavier, when 3 is left out, and when a
\* note that cannot be read is only written anew (tried).
\*
\* WHAT BREAKS WITHOUT EACH PART. In place of the rule, what fails, and the length of the trace in states.
\*   no note: all that the store weighs counts (also when nothing goes wrong, with both Gits)   NothingIsPackedForNothing    7
\*   no first note, only the second (when a drain is killed)                                    NothingIsPackedForNothing    7
\*   the note is written when a `gc` got through, and at no other time                          NothingIsPackedForNothing    7
\*   a drain packs also when it cannot write the note                                           NothingIsPackedForNothing    7
\*   no second note: what came between that `gc` and the next drain does not count              AsMuchAgainMakesItDue        8
\*   the second note only when the store is lighter (the older Git can make it heavier)         NothingIsPackedForNothing    8
\*   a drain that finds the store lighter leaves the note as it is                              AsMuchAgainMakesItDue        6
\*   a lost note is written anew with the weight of then, and nothing is packed                 AsMuchAgainMakesItDue        4
\*   a note of a newer version stays, and nothing is packed                                     AStoreThatGrowsIsPacked      7
\*   a drain leaves the files that are no object (with the newer Git)                           AStoreThatGrowsIsPacked     13
\*   a drain packs whenever it has written                                                      NothingIsPackedForNothing    3
\*   it never packs                                                                             AsMuchAgainMakesItDue        3
\* Without what it assumes AStoreThatGrowsIsPacked fails: a command waits at the end of every drain (8), every `gc` is
\* killed (11), hooks stop (8). For that promise it is some trace, and not the shortest: another run can show another number.
\* And each promise needs its words: NothingIsPackedForNothing without `grown` 4 (the newer Git needs it only where somebody is
\* killed) and without `lost` 4 (with power cuts alone 7), AsMuchAgainMakesItDue without `smaller` 4, AStoreThatGrowsIsPacked
\* without `harm` 9.
\*
\* TIMES IN PLACE OF THE NOTE were the rule before this one: what is later than the time of a file that the drain writes has
\* come. That needs a rule for a time that is later than now, and each such rule failed somewhere: the clock of a file system
\* is not the one of the machine. And others write that file.
\*
\* NOT HERE. How large what came can get while drains give way, or while commands write that do not pack (`import`, `link`): the
\* next drain that has written, and that nobody waits for, packs it. How long the lock is held: that is in the report. Two
\* drains that pack at once, which only a store without locks can have.
EXTENDS Integers

CONSTANTS
  Worlds,     \* the worlds of this run
  Limit,      \* so many units more make the store due
  Most        \* by so much the store can weigh less than the note says

VARIABLES
  w,          \* leaves: see above
  drain,      \* "idle"; "asks": it has written, and asks whether the store is due; "packs"; "packed": that has ended
  more, disk, \* see above
  harm,       \* "none", "file", "object"
  \* Only the model knows these.
  one,        \* any one thing that came: "none"; "waits" to be packed; "late": it came when the `gc` of a drain had begun
  came,       \* how much came since a drain last began to pack
  grown,      \* how much heavier the store got since the note was last written, and nothing came: see `Grows`. The `gc` of a
              \* drain that lives to write its second note does not count
  counted,    \* how much came that the rule has to count: since the note was last written, or a drain last saw the store lighter
  smaller,    \* since then somebody else made the store lighter, or the note is an older one that says more
  lost        \* since the note was last written it was lost, or became an older one that says less
vars == <<w, drain, more, disk, harm, one, came, grown, counted, smaller, lost>>

Max(a, b)  == IF a > b THEN a ELSE b
Within(n)  == IF n > Limit THEN Limit ELSE Max(n, -Most)

\* THE RULE.
IsDue == more >= Limit

Init ==
  /\ w \in Worlds
  /\ drain = "idle" /\ more = 0 /\ disk = 0 /\ harm = "none" /\ one = "none" /\ came = 0 /\ grown = 0 /\ counted = 0
  /\ smaller = FALSE /\ lost = FALSE

\* The note says now what the store weighs.
Notes == more' = 0 /\ grown' = 0 /\ counted' = 0 /\ smaller' = FALSE /\ lost' = FALSE
ReachesDisk == disk # more /\ disk' = more /\ UNCHANGED <<w, drain, more, harm, one, came, grown, counted, smaller, lost>>

\* A capture, by a drain or by a command. "Each capture stores a whole new copy" (M7-1, finding 9). Without locks a command
\* writes also while a drain packs.
Comes(by) ==
  /\ by = "drain" => drain = "idle"
  /\ more' = Within(more + 1) /\ disk' = Within(disk + 1) /\ came' = Within(came + 1) /\ counted' = Within(counted + 1)
  /\ one' \in {one, IF one = "none" THEN IF drain = "packs" THEN "late" ELSE "waits" ELSE one}
  /\ drain' = IF by = "drain" THEN "asks" ELSE drain
  /\ UNCHANGED <<w, harm, grown, smaller, lost>>

\* "After a round it gives `lock` back, does not pack": a command waits. Or the note cannot be written: then nothing is packed.
GivesWay == drain = "asks" /\ drain' = "idle" /\ UNCHANGED <<w, more, disk, harm, one, came, grown, counted, smaller, lost>>

\* The note comes before anything that can fail or be killed.
Decides ==
  /\ drain = "asks"
  /\ IF IsDue THEN drain' = "packs" /\ came' = 0 /\ Notes
     ELSE /\ drain' = "idle" /\ UNCHANGED came
          /\ IF more < 0 THEN Notes
             ELSE smaller' = FALSE /\ counted' = (IF smaller THEN 0 ELSE counted) /\ UNCHANGED <<more, grown, lost>>
  /\ UNCHANGED <<w, disk, harm, one>>

\* "Right before its `git gc`" the drain removes a file that is no object (D96, point 9 c).
Clears == drain = "packs" /\ harm = "file" /\ harm' = "none"
          /\ UNCHANGED <<w, drain, more, disk, one, came, grown, counted, smaller, lost>>

\* What a `gc` can do to the weight of the store. It packs, and drops what is old: the store weighs less. Or it weighs more, and
\* nothing came (`grown`): the older Git takes single objects out of the packs, each of them once; and one that is killed after
\* its new pack has its name leaves the old ones beside it. (`Limit` stands for that much and more.)
Less(n, by) == IF n = Limit THEN Within(n - by)..Limit ELSE {Within(n - by)}
Shrinks     == \E n \in 0..(Limit + Most) : more' \in Less(more, n) /\ disk' \in Less(disk, n)
Grows       == \E n \in 1..Limit : more' = Within(more + n) /\ disk' = Within(disk + n) /\ grown' = Within(grown + n)
Changes     == (Shrinks /\ UNCHANGED grown) \/ (w.leaves /\ Grows)

\* With the older Git the file is old enough at some time. Until then its `gc` is one that `Fails`.
StopsThere == harm = "object" \/ (harm = "file" /\ ~w.leaves)
Late(x)    == IF x = "late" THEN "waits" ELSE x
GetsThrough ==
  /\ drain = "packs" /\ ~StopsThere
  /\ Changes /\ drain' = "packed" /\ harm' = "none" /\ one' = IF one = "late" THEN "waits" ELSE "none"
  /\ UNCHANGED <<w, came, counted, smaller, lost>>
\* It ends with an error.
Fails == drain = "packs" /\ drain' = "packed" /\ one' = Late(one)
         /\ UNCHANGED <<w, more, disk, harm, came, grown, counted, smaller, lost>>
\* Somebody kills it with its drain: a container ends with its agent.
IsKilled ==
  /\ drain = "packs" /\ drain' = "idle" /\ one' = Late(one) /\ (UNCHANGED <<more, disk, grown>> \/ Grows)
  /\ UNCHANGED <<w, harm, came, counted, smaller, lost>>

\* The second note. What came while the drain packed is in it, and so it does not count. Or the drain is killed before that, or
\* cannot write it: then the first note stands.
NotesAgain == drain = "packed" /\ drain' = "idle" /\ Notes /\ UNCHANGED <<w, disk, harm, one, came>>
IsKilledThen == drain = "packed" /\ drain' = "idle" /\ smaller' = TRUE
                /\ UNCHANGED <<w, more, disk, harm, one, came, grown, counted, lost>>

\* `repair`, a removal or a person packs, or a person makes the store anew. None of them writes the note. `repair` and a
\* removal clear such files too, and they wait for the lock. A person's `git gc` does neither.
SomebodyPacks ==
  /\ ~StopsThere \/ (harm = "file" /\ drain \in {"idle", "asks"})
  /\ Changes /\ smaller' = TRUE /\ one' = "none" /\ harm' = "none"
  /\ UNCHANGED <<w, drain, came, counted, lost>>
SomebodyIsKilled == Grows /\ UNCHANGED <<w, drain, harm, one, came, counted, smaller, lost>>

\* All that the store has counts: a person deletes the note, a power cut leaves one that cannot be read, or another version of
\* gitregister works here as well and has written one that this version cannot read.
LosesNote ==
  /\ more' \in Max(0, Max(more, disk))..Limit /\ lost' = TRUE
  /\ UNCHANGED <<w, drain, disk, harm, one, came, grown, counted, smaller>>

\* The machine stops. The note is the one that the disk has, and a `gc` that was at work was killed.
PowerCut ==
  /\ drain' = "idle" /\ one' = Late(one)
  /\ \E n \in 0..(IF drain = "packs" THEN Limit ELSE 0) :
       more' = Within(disk + n) /\ disk' = Within(disk + n) /\ grown' = Within(grown + n)
  /\ smaller' = (smaller \/ drain = "packed" \/ disk < more) /\ lost' = (lost \/ disk > more)
  /\ UNCHANGED <<w, harm, came, counted>>

\* A power cut, or a disk that fails. An object is put right only by a person.
Harm  == harm = "none" /\ harm' \in {"file", "object"}
         /\ UNCHANGED <<w, drain, more, disk, one, came, grown, counted, smaller, lost>>
Mends == harm = "object" /\ harm' = "none" /\ UNCHANGED <<w, drain, more, disk, one, came, grown, counted, smaller, lost>>

Next == \/ Comes("drain") \/ Comes("command") \/ GivesWay \/ Decides \/ Clears \/ GetsThrough \/ Fails \/ IsKilled
        \/ NotesAgain \/ IsKilledThen \/ SomebodyPacks \/ SomebodyIsKilled \/ LosesNote \/ ReachesDisk \/ PowerCut
        \/ Harm \/ Mends

Fairness == /\ WF_vars(Comes("drain")) /\ SF_vars(Decides) /\ SF_vars(Clears) /\ SF_vars(GetsThrough)
            /\ WF_vars(Fails \/ IsKilled) /\ WF_vars(NotesAgain \/ IsKilledThen)
Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
TypeOK == /\ drain \in {"idle", "asks", "packs", "packed"} /\ harm \in {"none", "file", "object"}
          /\ more \in (-Most)..Limit /\ disk \in (-Most)..Limit
          /\ one \in {"none", "waits", "late"} /\ came \in 0..Limit /\ grown \in 0..Limit /\ counted \in 0..Limit
          /\ smaller \in BOOLEAN /\ lost \in BOOLEAN

\* A drain begins to pack only when so much came since a drain last began to. So a store into which nothing comes is not packed
\* again, one that stays full of what cannot be packed is not packed at each capture, and one in which every `gc` fails or is
\* killed neither: the work of packing goes with what comes. (Two things count as if they had come: what `Grows` has, and what
\* a note that was lost, or an older one, had counted already. After each of them one packing can come too early.)
NothingIsPackedForNothing == [][drain' = "packs" /\ drain # "packs" => came + grown >= Limit \/ lost]_vars

\* Whatever came is packed at last, or there is something that only a person can put right.
AStoreThatGrowsIsPacked == one = "waits" ~> (one = "none" \/ harm = "object")

\* And not later than it should: when so much came since the last packing ended, the store is due. After somebody else made it
\* lighter that holds from the next drain on that looks.
AsMuchAgainMakesItDue == drain = "asks" /\ counted >= Limit /\ ~smaller => IsDue

EveryWorld == {[leaves |-> x] : x \in BOOLEAN}
=============================================================================
