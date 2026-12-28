-------------------------------- MODULE Due --------------------------------
\* When the drain of a hook packs the store (ARCHITECTURE 5.1, "Packing"; DECISIONS D30, D96 point 9, D102; REQ-NFR-004).
\*
\* `Store.tla` has what a `git gc` does to the objects, and lets a drain pack whenever it has written, so what it promises holds
\* whatever the rule for that time is. This model is about the rule: a drain must not pack again and again while little comes,
\* and a store that grows must be packed at last, also where nobody ever runs `repair`.
\*
\* THE RULE. A drain that has written, and that no command waits for, looks at what came into the store since a drain last began
\* to pack. When that is more than a limit, it first notes the time (the mark), and then does all that belongs to packing:
\* missing indexes, files that are no object, one `git gc` that packs everything. What has a time later than now does not count
\* until that time has come: such a file is none, and such a mark is none.
\*
\* WHAT STANDS FOR WHAT
\*   a unit     a part of the limit that has come: so many single objects, so many KiB of them, or packs. The product has a
\*              limit for each of the three, and the store is due when one of them is passed. Here is one. The numbers come from
\*              trials (docs/plan/reports/MODEL-store.md). That the limit of the KiB is higher where the packs are large is not
\*              here: it is a limit all the same.
\*   the mark   a time: that of a file which the drain writes, compared with the time of each file under `objects/`. Two times
\*              are told apart only by which came first. D102 takes the store's `config`, which a drain about to pack writes for
\*              its keys. So somebody else can move the mark (`MarkMoves`).
\*   w.leaves   Git 2.34: what no ref reaches stays as single objects until it is two weeks old, whatever `gc` runs. In a
\*              session that grows this is nearly everything, because each capture takes the place of the one before it. And its
\*              `gc` takes out of the packs what no ref reaches any more: single objects again, with the time of their pack
\*              (tried). A newer Git puts all that into a pack of its own (`gc.cruftPacks=true`).
\*   w.clock    The clock is ahead for a while, and somebody puts it right. What was written meanwhile has a time later than
\*              now, until that time has come. Once is enough: two times are told apart only by which came first. A clock that
\*              went back is the same thing, seen from the time before.
\*   harm       "file": a file has the name of a single object and is none. Git 2.56 ends its `gc` there. So does 2.34 while
\*              that file is younger than two weeks and no ref needs its object; after that its `gc` gets through and deletes
\*              the file (tried with both). "object": what only a person can put right, and every `gc` ends there until then: an
\*              object that a ref needs has no whole copy, or a file is there that nobody but a person may take away (D96, point
\*              7.3).
\*
\* WHAT IT ASSUMES (`Fairness`). Hooks go on. Not every drain meets a command that waits or a mark that cannot be written, and
\* not every `gc` is killed.
\*
\* WHAT BREAKS WITHOUT EACH PART. In place of the rule, what fails, and the length of the trace in states.
\*   every single object counts, as `git count-objects -v` says it (also when nothing goes      NothingIsPackedForNothing    7
\*   wrong, with the older Git)
\*   what came since the last `gc` that got through counts (the time of the oldest pack         NothingIsPackedForNothing    7
\*   without a `.keep`: that would need no mark)
\*   the mark is made when a `gc` got through                                                   NothingIsPackedForNothing    7
\*   the mark is made at the end, also of a `gc` that stopped, but not of one that was killed   NothingIsPackedForNothing    7
\*   no mark: a drain packs when what it wrote takes the total over another multiple of the     NothingIsPackedForNothing    7
\*   limit (the `gc` of the older Git takes away what is two weeks old, and the total falls)
\*   a drain leaves the files that are no object (with the newer Git)                           AStoreThatGrowsIsPacked     10
\*   a mark that is later than now counts like any other                                        AStoreThatGrowsIsPacked     10
\*   a file that is later than now does                                                         NothingIsPackedForNothing    9
\*   a drain packs whenever it has written                                                      NothingIsPackedForNothing    3
\*   it never packs                                                                             AStoreThatGrowsIsPacked      5
\* Without what it assumes AStoreThatGrowsIsPacked fails: a command waits at the end of every drain (6), every `gc` is
\* killed (6), somebody moves the mark again and again (8). For that promise it is some trace, and not the shortest.
\* And NothingIsPackedForNothing needs each of the three cases of `odd`: the clock is put right (9), the time has come
\* (10), objects came out of the packs (4).
\*
\* NOT HERE. How large what came can get while drains give way, or while commands write that do not pack (`import`, `link`): the
\* next drain that nobody waits for packs it. How long the lock is held: that is in the report. A `config` with an older time
\* than it had (a backup that was put back): one packing too early. The pack that a drain's own `gc` makes is later than its
\* mark, so it counts as one that came (with a newer Git there are two): one or two of the 50 packs of the product's limit.
EXTENDS Naturals

CONSTANTS
  Worlds,     \* the worlds of this run
  Limit,      \* so many units make the store due
  Most        \* no more are counted: neither the rule nor a promise asks for more than the limit

VARIABLES
  w,          \* leaves, clock: see above
  drain,      \* "idle"; "asks": it has written, and asks whether the store is due; "packs"
  loose,      \* how much lies there as single objects, of each kind (`Kinds`)
  harm,       \* "none", "file", "object"
  clock,      \* "right"; "ahead"; "put right", and the time that it showed has not come yet; "over": that has come
  ahead,      \* the mark was made while the clock was ahead
  moved,      \* somebody else has moved the mark
  came,       \* only the model knows it: how much came since a drain last began to pack
  odd         \* and this: since a drain last began to pack something happened after which it may pack too early, once
vars == <<w, drain, loose, harm, clock, ahead, moved, came, odd>>

\* "mark": its time is later than that of the mark. "gc": no `gc` that got through has seen it. "ahead": written while the
\* clock was ahead.
Kinds == SUBSET {"mark", "gc", "ahead"}
Capped(n) == IF n > Most THEN Most ELSE n
RECURSIVE Sum(_)
Sum(S)   == IF S = {} THEN 0 ELSE LET x == CHOOSE y \in S : TRUE IN loose[x] + Sum(S \ {x})
Unpacked == Sum({x \in Kinds : "gc" \in x})

IsLater(x) == clock = "put right" /\ "ahead" \in x
MarkIsLater == clock = "put right" /\ ahead
\* THE RULE: what counts, and when it is enough.
Counts(x) == ~IsLater(x) /\ ("mark" \in x \/ MarkIsLater)
IsDue     == Sum({x \in Kinds : Counts(x)}) >= Limit

Init ==
  /\ w \in Worlds
  /\ drain = "idle" /\ loose = [x \in Kinds |-> 0] /\ harm = "none" /\ clock = "right" /\ ahead = FALSE /\ moved = FALSE
  /\ came = 0 /\ odd = FALSE

\* A capture, by a drain or by a command. "Each capture stores a whole new copy" (M7-1, finding 9).
Comes(by) ==
  /\ drain = "idle"
  /\ LET new == {"gc"} \cup (IF MarkIsLater THEN {} ELSE {"mark"}) \cup (IF clock = "ahead" THEN {"ahead"} ELSE {})
     IN loose' = [loose EXCEPT ![new] = Capped(@ + 1)]
  /\ came' = Capped(came + 1)
  /\ drain' = IF by = "drain" THEN "asks" ELSE "idle"
  /\ UNCHANGED <<w, harm, clock, ahead, moved, odd>>

\* "After a round it gives `lock` back, does not pack": a command waits. Or the mark cannot be written: then nothing is packed.
GivesWay == drain = "asks" /\ drain' = "idle" /\ UNCHANGED <<w, loose, harm, clock, ahead, moved, came, odd>>

\* The time of the mark is now. Everything that is there came before it, but for what has a time later than now.
Marked(l) == [x \in Kinds |-> IF ("mark" \in x) = IsLater(x) THEN Capped(l[x \ {"mark"}] + l[x \cup {"mark"}]) ELSE 0]
Marks     == loose' = Marked(loose) /\ ahead' = (clock = "ahead")

\* The mark comes before anything that can fail or be killed.
Decides ==
  /\ drain = "asks"
  /\ IF IsDue THEN drain' = "packs" /\ came' = 0 /\ odd' = FALSE /\ Marks
              ELSE drain' = "idle" /\ UNCHANGED <<came, odd, loose, ahead>>
  /\ UNCHANGED <<w, harm, clock, moved>>

\* "Right before its `git gc`" the drain removes a file that is no object (D96, point 9 c).
Clears == drain = "packs" /\ harm = "file" /\ harm' = "none" /\ UNCHANGED <<w, drain, loose, clock, ahead, moved, came, odd>>

\* Everything goes into packs, or with the older Git what the refs reach. Of the rest it drops what is old. So any part stays.
\* What stays came before this `gc`.
Seen(l)   == [x \in Kinds |-> IF "gc" \in x THEN 0 ELSE Capped(l[x] + l[x \cup {"gc"}])]
Packed(l) == IF w.leaves THEN {[x \in Kinds |-> IF "gc" \in x THEN 0 ELSE y[x]] :
                                 y \in {z \in [SUBSET {"mark", "ahead"} -> 0..Most] : \A x \in DOMAIN z : z[x] <= Seen(l)[x]}}
                         ELSE {[x \in Kinds |-> 0]}
\* With the older Git the file is old enough at some time. Until then its `gc` is one that `Ends`.
StopsThere == harm = "object" \/ (harm = "file" /\ ~w.leaves)
GetsThrough ==
  /\ drain = "packs" /\ ~StopsThere
  /\ loose' \in Packed(loose)
  /\ drain' = "idle" /\ harm' = "none" /\ UNCHANGED <<w, clock, ahead, moved, came, odd>>
\* It ends with an error, or somebody kills it: the machine is switched off, or a container ends with its agent.
Ends == drain = "packs" /\ drain' = "idle" /\ UNCHANGED <<w, loose, harm, clock, ahead, moved, came, odd>>

\* `repair`, a removal or a person packs. None of them makes a mark. The first two clear such files too. With the older Git
\* single objects come back out of the packs, and the pack of the last drain is later than its mark. (Out of a drain's own `gc`
\* they come with a time before its mark, and do not count.)
Again == {[x \in Kinds |-> IF "gc" \in x THEN 0 ELSE y[x]] :
            y \in {z \in [SUBSET {"mark", "ahead"} -> 0..Most] :
                     \A x \in DOMAIN z : "ahead" \in x /\ clock \notin {"ahead", "put right"} => z[x] = 0}}
SomebodyPacks ==
  /\ drain = "idle" /\ harm # "object" /\ harm' = "none"
  /\ \/ loose' \in Packed(loose) /\ odd' = odd
     \/ w.leaves /\ loose' \in Again /\ odd' = TRUE
  /\ UNCHANGED <<w, drain, clock, ahead, moved, came>>

\* An `init` that puts a key back, or a person's `git config`, writes the file whose time is the mark. (Once here. Who did it
\* for ever, each time before the limit is reached, would keep the store from being packed.)
MarkMoves == ~moved /\ moved' = TRUE /\ Marks /\ UNCHANGED <<w, drain, harm, clock, came, odd>>

\* A power cut, or a disk that fails. An object is put right only by a person.
Harm  == harm = "none" /\ harm' \in {"file", "object"} /\ UNCHANGED <<w, drain, loose, clock, ahead, moved, came, odd>>
Mends == harm = "object" /\ harm' = "none" /\ UNCHANGED <<w, drain, loose, clock, ahead, moved, came, odd>>

GoesAhead == w.clock /\ clock = "right" /\ clock' = "ahead" /\ UNCHANGED <<w, drain, loose, harm, ahead, moved, came, odd>>
PutRight  == clock = "ahead" /\ clock' = "put right" /\ odd' = (odd \/ ahead)
             /\ UNCHANGED <<w, drain, loose, harm, ahead, moved, came>>
\* The time that the clock showed has come.
CatchesUp ==
  /\ clock = "put right" /\ clock' = "over" /\ ahead' = FALSE /\ odd' = TRUE
  /\ loose' = [x \in Kinds |-> IF "ahead" \in x THEN 0 ELSE Capped(loose[x] + loose[x \cup {"ahead"}])]
  /\ UNCHANGED <<w, drain, harm, moved, came>>

Next == \/ Comes("drain") \/ Comes("command") \/ GivesWay \/ Decides \/ Clears \/ GetsThrough \/ Ends
        \/ SomebodyPacks \/ MarkMoves \/ Harm \/ Mends \/ GoesAhead \/ PutRight \/ CatchesUp

Fairness == /\ WF_vars(Comes("drain")) /\ SF_vars(Decides)
            /\ WF_vars(Clears \/ Ends) /\ SF_vars(Clears) /\ SF_vars(GetsThrough)
Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
TypeOK == /\ drain \in {"idle", "asks", "packs"} /\ loose \in [Kinds -> 0..Most] /\ harm \in {"none", "file", "object"}
          /\ clock \in {"right", "ahead", "put right", "over"} /\ ahead \in BOOLEAN /\ moved \in BOOLEAN /\ came \in 0..Most
          /\ odd \in BOOLEAN

\* A drain begins to pack only when so much came since a drain last began to. So a store into which nothing comes is not packed
\* again, one that stays full of what cannot be packed is not packed at each capture, and one in which every `gc` fails neither:
\* the work of packing goes with what comes. (`odd` is when one packing may come too early: after the clock was ahead, when it
\* is put right and when the time has come that it showed; and after a `gc` of the older Git that no drain ran, because what
\* came out of the packs then counts, and did not come.)
NothingIsPackedForNothing == [][drain' = "packs" /\ drain # "packs" => came >= Limit \/ odd]_vars

\* Whatever came is packed at last, or there is something that only a person can put right.
AStoreThatGrowsIsPacked == Unpacked > 0 ~> (Unpacked = 0 \/ harm = "object")

EveryWorld == {[leaves |-> x, clock |-> y] : x \in BOOLEAN, y \in BOOLEAN}
=============================================================================
