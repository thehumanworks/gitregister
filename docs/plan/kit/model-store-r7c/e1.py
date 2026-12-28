"""round7b/body.n.tla (the landed body of Store.tla) -> body.a.tla: the packing as Git does it, and the rules of D96, points 9 and 10, as text."""
R = "/Users/tomas/experiments/gitregister/.work/_scratch/model-store/"
s = open(R + "round7b/body.n.tla").read()
def sub(a, b, n=1):
    global s
    assert s.count(a) == n, (s.count(a), a[:130]); s = s.replace(a, b)

# --- the job of a `gc` knows how it packs
sub("""  guarded,    \\* the store's own `config` has the two keys for a Git that gitregister does not start (5.1, "Packing")
""", """  guarded,    \\* the store's own `config` has the keys for a Git that gitregister does not start (5.1, "Packing"; `Forms`)
""")
sub("""\\* is "old" (two weeks), or "all" (`--prune=now`).
NoJob  == [does |-> "none", at |-> "", left |-> {}, found |-> {}, old |-> {}, new |-> {}, drops |-> "nothing"]
""", """\\* is "old" (two weeks), or "all" (`--prune=now`). form: how it packs (`Forms`).
NoJob  == [does |-> "none", at |-> "", left |-> {}, found |-> {}, old |-> {}, new |-> {}, drops |-> "nothing", form |-> "all"]
""")

# --- the store at the beginning
sub("""  /\\ packs = ({OfLedger(refs.ledger) \\cup (IF w.packed THEN OfSession(refs.session) ELSE {}) \\cup (refs.other \\ w.nowhere)
                \\cup {Bad(x) : x \\in w.rotten}}
               \\cup (IF w.unreached = {} THEN {} ELSE {w.unreached \\cup {Times}})) \\ {x.of : x \\in w.files}
  /\\ broken = w.broken
  /\\ single = (IF w.packed THEN {} ELSE OfSession(refs.session)) \\ ({x.of : x \\in w.broken} \\cup w.nowhere)
""", """  /\\ packs = LET bad  == {Bad(x) : x \\in w.rotten}
                 pack == (OfLedger(refs.ledger) \\ w.rotten) \\cup (IF w.packed THEN OfSession(refs.session) ELSE {})
                         \\cup (refs.other \\ w.nowhere)
             IN ((IF w.kept THEN {pack, bad \\cup {Keep}} ELSE {pack \\cup bad})
                 \\cup (IF w.unreached = {} THEN {} ELSE {w.unreached \\cup {Times}})) \\ ({x.of : x \\in w.files} \\cup {{}})
  /\\ broken = w.broken
  \\* What the pack has damaged of the ledger is there as a single object too, or `w.lost`.
  /\\ single = ((IF w.packed THEN {} ELSE OfSession(refs.session)) \\cup (w.rotten \\cap OfLedger(refs.ledger)))
              \\ ({x.of : x \\in w.broken} \\cup w.nowhere)
""")

# --- names
sub("""Kept  == {x \\in packs : Keep \\in x}                    \\* the packs that Git keeps whole
""", """Kept  == {x \\in packs : Keep \\in x}                    \\* the packs that Git keeps whole
\\* What the packs of S have, by name. A name does not say whether the copy is whole.
NamesIn(S) == UNION S \\cup {x \\in w.rotten : Bad(x) \\in UNION S}
""")

# --- who removes what is no object
sub("""\\* Proposed for D96, point 7. Git 2.56 stops its `gc` beside a file that has the name of a single object and is none ("empty",
\\* "nothing"), and a write of that object leaves the file as it is. So `repair` looks for such files before it reads and writes
\\* anything, and each removal that takes objects away before its `gc` (`AsksFiles`). They have fixed names, so without locks
\\* that is for `repair --nothing-running`.
Clears(p) == (IsRepairing(p) /\\ w.locks) \\/ TakesObjects(p)
IsNothing(x) == x.is \\in {"empty", "nothing"}
""", """\\* D96, points 7 and 9. Git 2.56 stops its `gc` beside a file that has the name of a single object and is none ("empty",
\\* "nothing"), and a write of that object leaves the file as it is. So `repair` looks for such files before it reads and writes
\\* anything, and each removal that takes objects away and each drain that packs right before its `gc` (`AsksFiles`). They have
\\* fixed names, so without locks that is for `repair --nothing-running`.
Clears(p) == ((IsRepairing(p) \\/ p = "drain") /\\ w.locks) \\/ TakesObjects(p)
IsNothing(x) == x.is \\in {"empty", "nothing"}
\\* An empty one can be told by its size alone, without Git. So "whoever holds the lock removes the empty files under
\\* `objects/xx/` before it writes" (D96, point 10), with the other leftovers (`Look`), and a `sync` before its `git fetch`.
IsEmpty(x) == x.is = "empty"
""")
sub("""                                       locks |-> IF IsSure(p) THEN {x.ref : x \\in reflocks} ELSE {},
                                       none |-> {},
""", """                                       locks |-> IF IsSure(p) THEN {x.ref : x \\in reflocks} ELSE {},
                                       none |-> IF IsSure(p) THEN {x.of : x \\in {y \\in broken : IsEmpty(y)}} ELSE {},
""")
sub("""        /\\ robbed' = robbed \\cup {x \\in taken : x.from \\in Programs /\\ job[x.from].does # "index"}
  /\\ plan' = [plan EXCEPT ![p].seen = NoneSeen]
  /\\ Goto(p, IF IsRepairing(p) /\\ Clears(p) /\\ HasNothing THEN "files" ELSE Cleaned(p))
  /\\ UNCHANGED <<job, reader, run, said, locks, refs, single, broken, events, others, mistaken>>

\\* The files that have the name of a single object and are none (proposed for D96, point 7). Git says which they are: shown the
""", """        /\\ robbed' = robbed \\cup {x \\in taken : x.from \\in Programs /\\ job[x.from].does # "index"}
  /\\ LET names == plan[p].seen.none
     IN broken' = {x \\in broken : x.of \\notin names} /\\ single' = single \\ names
  /\\ plan' = [plan EXCEPT ![p].seen = NoneSeen]
  /\\ Goto(p, IF IsRepairing(p) /\\ Clears(p) /\\ (\\E x \\in broken' : IsNothing(x)) THEN "files" ELSE Cleaned(p))
  /\\ UNCHANGED <<job, reader, run, said, locks, refs, events, others, mistaken>>

\\* The files that have the name of a single object and are none (D96, point 7). Git says which they are: shown the
""")
sub("""       LET Goes(x) == IsNothing(x) /\\ (x.is = "empty" \\/ x.of \\in There \\/ (answers /\\ x.of \\notin Held))
""", """       LET Goes(x) == IsNothing(x) /\\ (IsEmpty(x) \\/ x.of \\in There \\/ (answers /\\ x.of \\notin Held))
""")

# --- a fetch
sub("""  /\\ IF ~w.locks /\\ reflocks # {}
       THEN Fail(p) /\\ UNCHANGED <<job, files>>
       ELSE /\\ job' = [job EXCEPT ![p] = Job("fetch", "", {})]
            /\\ files' = files \\cup {File("unfinished", {}, p)}
            /\\ Goto(p, "fetching") /\\ UNCHANGED <<run, said>>
  /\\ reader' = reader \\ {p}
  /\\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>
""", """  /\\ IF ~w.locks /\\ reflocks # {}
       THEN Fail(p) /\\ UNCHANGED <<job, files, broken>>
       ELSE /\\ job' = [job EXCEPT ![p] = Job("fetch", "", {})]
            /\\ files' = files \\cup {File("unfinished", {}, p)}
            \\* It has not looked for leftovers yet. With the lock nobody else makes or takes such a file, so this is one step.
            /\\ broken' = IF w.locks THEN {x \\in broken : ~IsEmpty(x)} ELSE broken
            /\\ Goto(p, "fetching") /\\ UNCHANGED <<run, said>>
  /\\ reader' = reader \\ {p}
  /\\ UNCHANGED <<plan, locks, refs, single, packs, temps, reflocks, events, others, ghosts>>
""")
sub("""\\* checks refuse it removes at once with locks, as a purge does. Without them it says that it stays, and ends (5.5).
FetchEnds(p) ==
  /\\ job[p].does \\in {"fetch", "index"}
  /\\ IF Mine(files, p) # {}
       THEN /\\ LET brings == IF p = "sync" THEN OfLedger(OfRemote) ELSE OfOther
               IN IF job[p].does = "index" THEN packs' = packs \\cup {brings \\cup {Keep}} /\\ UNCHANGED single
                                           ELSE single' = single \\cup (brings \\ There) /\\ UNCHANGED packs
            /\\ IF""", """\\* checks refuse it removes at once with locks, as a purge does. Without them it says that it stays, and ends (5.5).
\\* `index-pack` compares each object with the copy that the store has. Where that one is damaged, and no pack has it whole, it
\\* stops, and leaves its unfinished pack (tried with both Gits).
Brings(p) == IF p = "sync" THEN OfLedger(OfRemote) ELSE OfOther
FetchEnds(p) ==
  /\\ job[p].does \\in {"fetch", "index"}
  /\\ LET stops == \\E x \\in broken : x.of \\in Brings(p) \\ There
     IN IF Mine(files, p) # {} /\\ ~stops
       THEN /\\ IF job[p].does = "index" THEN packs' = packs \\cup {Brings(p) \\cup {Keep}} /\\ UNCHANGED single
                                         ELSE single' = single \\cup (Brings(p) \\ There) /\\ UNCHANGED packs
            /\\ files' = Not(files, p)
            /\\ IF""")
sub("""       ELSE \\* Its unfinished pack was removed: Git fails.
            /\\ IF job[p].does = "fetch" /\\ IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
            /\\ UNCHANGED <<single, packs>>
  /\\ files' = Not(files, p)
  /\\ job' = [job EXCEPT ![p] = NoJob]
""", """       ELSE \\* Git fails, there or because its unfinished pack was removed.
            /\\ IF job[p].does = "fetch" /\\ IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
            /\\ files' = Left(files, p) /\\ UNCHANGED <<single, packs>>
  /\\ job' = [job EXCEPT ![p] = NoJob]
""")

# --- how a `gc` packs
sub("""\\* The store has a `gc.pid` that Git still respects.
MustProbe ==""", """\\* How it packs. "all": what the refs reach goes into one new pack, and of each object Git reads the copy that is whole, single
\\* or in a pack. In the other forms it goes by names, and does not see whether that copy is whole (all tried with both Gits).
\\*   "usual"  `git gc` as it comes. A pack that has a `.keep` stays as it is, and what it has is left out of the new one.
\\*   "big"    The same for each pack over the `gc.bigPackThreshold` that a person can have in a configuration of their own.
\\*   "auto"   `git gc --auto` when there are too many single objects: every pack stays, and only the single objects that none
\\*            of them has go into the new one. Git starts one by itself after a `git fetch` that a person types.
\\* At its end each of them deletes every single object that any pack has, by name again (`GcDropsIndexes`): where the copy in
\\* the pack is the damaged one, that was the last whole copy. "Each `git gc` of gitregister has `repack.packKeptObjects=true` on
\\* its command line", and a drain packs everything too, and not with `--auto`: it "sees for itself whether that is due" (D96,
\\* point 9). A person's one reads the store's `config`, which has that key as well, `gc.bigPackThreshold=0` (point 10) and
\\* `gc.auto=0` (proposed).
Forms(p)   == IF p # "person" \\/ guarded THEN {"all"} ELSE {"usual", "big", "auto"}
Stay(form) == CASE form = "auto" -> packs                              \\* the packs that it leaves as they are
                [] form = "big"  -> Kept \\cup {x \\in packs : ~Rest(x)}
                [] OTHER         -> Kept
LeftOut(form) == IF form = "all" THEN {} ELSE NamesIn(Stay(form))      \\* what it does not pack, because one of these has it

\\* The store has a `gc.pid` that Git still respects.
MustProbe ==""")
sub("""        /\\ job' = [job EXCEPT ![p] = [NoJob EXCEPT !.does = "gc", !.at = "locked", !.drops = Drops(p)]]
""", """        /\\ \\E form \\in Forms(p) :
             job' = [job EXCEPT ![p] = [NoJob EXCEPT !.does = "gc", !.at = "locked", !.drops = Drops(p), !.form = form]]
""")
sub("""  /\\ pc[p] \\in {"pack", "pack now"} /\\ ~MustAsk(p) /\\ Runs(p)
  /\\ (IsRepairing(p) => ~HasWork""", """  /\\ pc[p] \\in {"pack", "pack now"} /\\ (p = "drain" \\/ ~MustAsk(p)) /\\ Runs(p)
  /\\ (IsRepairing(p) => ~HasWork""")
sub("""\\* Where a ref names what has no whole copy, whoever made that ref, it stops here and drops nothing (`GcFails`; tried with both
\\* Gits). It reads the copy that is whole, wherever that lies (tried; what Git leaves out by name beside a `.keep`, and in the
\\* `--auto` of a drain, is not here: header, "Not exact here"). It lists the packs that are there: Git 2.34 also those without
\\* an index, which it will delete with the others; a newer one does not see them (tried with both). Then it writes a pack of
\\* all that the refs reach and one of the rest, and their indexes, all under temporary names. (Git 2.34 leaves the rest as
\\* single objects: there as well, and so in one world, `w.loosens`.) What the world calls `unreached` is older than two weeks.
""", """\\* Where a ref names what has no whole copy, whoever made that ref, it stops here and drops nothing (`GcFails`; tried with both
\\* Gits). It lists the packs that are there: Git 2.34 also those without an index, which it will delete with the others; a newer
\\* one does not see them (tried with both). Then it writes a pack of all that the refs reach and one of the rest, and their
\\* indexes, all under temporary names (`Forms`). (Git 2.34 leaves the rest as single objects: there as well, and so in one
\\* world, `w.loosens`. So does the form "auto".) What the world calls `unreached` is older than two weeks.
""")
sub("""       LET stays == (There \\ UNION Kept) \\ (CASE job[p].drops = "old" -> w.unreached \\ Held
                                               [] job[p].drops = "all" -> There \\ Held
                                               [] OTHER                -> {})
           other == stays \\ Held
       IN /\\ job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "written", !.old = listed \\ Kept,
                       !.new = {stays \\cap Held} \\cup (IF other = {} \\/ w.loosens THEN {} ELSE {other \\cup {Times}})]]
          /\\ single' = IF w.loosens""", """       LET form  == job[p].form
           stays == (There \\ LeftOut(form)) \\ (CASE job[p].drops = "old" -> w.unreached \\ Held
                                                 [] job[p].drops = "all" -> There \\ Held
                                                 [] OTHER                -> {})
           other == stays \\ Held
           spare == IF other = {} \\/ w.loosens \\/ form = "auto" THEN {} ELSE {other \\cup {Times}}
       IN /\\ job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "written", !.old = listed \\ Stay(form),
                                                 !.new = ({stays \\cap Held} \\ {{}}) \\cup spare]]
          /\\ single' = IF w.loosens""")
sub("""\\* first, as here; 2.34.8 the pack first, and an index without its pack harms nothing (tried). It does not look whether its own
\\* packs can be read (tried with both Gits: the store is lost). A single object goes when it is in a pack that can be read, and
\\* a damaged one too: it goes by its name, and the pack was made a moment ago from what is whole. What is dropped because it is
\\* old goes in every form that it has (tried).
""", """\\* first, as here; 2.34.8 the pack first, and an index without its pack harms nothing (tried). It does not look whether its own
\\* packs can be read (tried with both Gits: the store is lost). A single object goes when any pack with an index has its name,
\\* also one that stays, and whatever the two copies are like (tried). What is dropped because it is old goes in every form that
\\* it has (tried).
""")
sub("""  /\\ LET gone == (job[p].old \\ job[p].new) \\cap packs
     IN /\\ packs' = packs \\ gone
        /\\ files' = files \\cup {File("pack", x, p) : x \\in gone}
        /\\ single' = single \\ UNION (job[p].new \\cap packs)
        /\\ broken' = {x \\in broken : /\\ x.of \\notin UNION (job[p].new \\cap packs)
                                     /\\ job[p].drops = "old" => x.of \\notin w.unreached \\ Held}
""", """  /\\ LET gone  == (job[p].old \\ job[p].new) \\cap packs
         names == NamesIn(packs \\ gone)
     IN /\\ packs' = packs \\ gone
        /\\ files' = files \\cup {File("pack", x, p) : x \\in gone}
        /\\ single' = single \\ names
        /\\ broken' = {x \\in broken : x.of \\notin names /\\ (job[p].drops = "old" => x.of \\notin w.unreached \\ Held)}
""")

# --- the promises
sub("""\\* other Git is at work, nothing keeps it from it but what only the word of a person removes, and for 12 hours the `gc.pid` of a
\\* `gc` that was killed and left such a pack (`AGcCanBeAtWork`).
ADrainCanPack ==
  /\\ pc["drain"] = "pack" /\\ \\A q \\in Cast \\ {"drain"} : ~IsAtWork(q)
  /\\ \\A x \\in files : ~OnlyTheWordRemoves(x) /\\ (x.what = "pack" => GetsIndex("drain", x, broken))
  /\\ MayPack \\/ ~AGcCanBeAtWork
  => ENABLED (GiveIndexes \\/ (StartGc("drain") /\\ job' # job))
""", """\\* other Git is at work, nothing keeps it from it but what only the word of a person removes, and for 12 hours the `gc.pid` of a
\\* `gc` that was killed and left such a pack (`AGcCanBeAtWork`). And where all that the refs need has a whole copy, no file that
\\* is no object stops the `gc` that it has begun: it would stop there each time that the store is due (D96, point 9).
ADrainCanPack ==
  /\\ /\\ pc["drain"] = "pack" /\\ \\A q \\in Cast \\ {"drain"} : ~IsAtWork(q)
     /\\ \\A x \\in files : ~OnlyTheWordRemoves(x) /\\ (x.what = "pack" => GetsIndex("drain", x, broken))
     /\\ MayPack \\/ ~AGcCanBeAtWork
     => ENABLED (GiveIndexes \\/ AsksFiles("drain") \\/ (StartGc("drain") /\\ job' # job))
  /\\ IsAt("drain", "list") /\\ Held \\subseteq There => ~IsBeside("drain")
""")
sub("""WhoGaveUpWroteNothing ==
  /\\ said["import"] = "busy" => ~IsRecorded("i")
  /\\ said["link"] = "busy" => ~IsRecorded("l")
""", """WhoGaveUpWroteNothing ==
  /\\ said["import"] = "busy" => ~IsRecorded("i")
  /\\ said["link"] = "busy" => ~IsRecorded("l")

\\* 2. With the lock a command does not fail for something that a killed writer or a power cut left there, but where a file with
\\* something in it is damaged. (A Git of a person in the store can take an unfinished file from it.)
ACommandFailsForAReason ==
  w.locks /\\ (\\E p \\in Commands : said[p] = "failed") =>
    kills # w.kills \\/ "person" \\in w.cast \\/ \\E x \\in w.broken : ~IsEmpty(x)
""")
sub("""\\* 5. A `repair` of a store that is in order and packed changes nothing in it and starts no Git that writes. So the second of
\\* two runs with nobody else at work writes nothing. (Its second part is a drain, for the events that wait. Where others can be
\\* at work, it can have planned to complete what one of them has completed since. The old values stop that write, so it is not
\\* counted here: `PlanHolds`.)
""", """\\* 5. A `repair` of a store that is in order and packed changes nothing in it and starts no Git that writes. So the second of
\\* two runs with nobody else at work writes nothing. (Its second part is a drain, for the events that wait. Where others can be
\\* at work, it can have planned to complete what one of them has completed since. The old values stop that write, so it is not
\\* counted here: `PlanHolds`. And `repair --nothing-running` without locks takes every `.keep` file away.)
""")
sub("""      /\\ (run.part = 0 => ~HasUnreached)
""", """      /\\ (run.part = 0 => ~HasUnreached /\\ Kept = {})
""")

# --- the worlds
sub("""\\* the pack (D96). half: the captures that have no entry yet, because their writer was killed between its two transactions.
\\* nowhere: the objects that have no whole copy from the beginning. loosens: every `git gc` leaves what nothing
\\* reaches as single objects, as Git 2.34 does. mine: what a ref names that is not gitregister's, or `HEAD`. unseen: a `git gc`
\\* whose command was killed before is still at work, and what it drops.
""", """\\* the pack (D96). kept: these last are in a pack of their own, and it has a `.keep`. half: the captures that have no entry
\\* yet, because their writer was killed between its two transactions. nowhere: the objects that have no whole copy from the
\\* beginning. loosens: every `git gc` leaves what nothing reaches as single objects, as Git 2.34 does. mine: what a ref names
\\* that is not gitregister's, or `HEAD`. unseen: a `git gc` whose command was killed before is still at work, and what it
\\* drops.
""")
sub("""                half |-> {}, broken |-> {}, rotten |-> {}, nowhere |-> {}, loosens |-> FALSE, mine |-> {}, unseen |-> ""]
""", """                half |-> {}, broken |-> {}, rotten |-> {}, kept |-> FALSE, nowhere |-> {}, loosens |-> FALSE, mine |-> {},
                unseen |-> ""]
""")
open(R + "round7c/body.a.tla", "w").write(s)
print("body.a.tla", len(s.split("\n")), "lines; over 128:", [(i, len(x)) for i, x in enumerate(s.split("\n"), 1) if len(x) > 128])
