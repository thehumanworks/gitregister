------------------------------ MODULE Store ------------------------------
EXTENDS Naturals, FiniteSets

CONSTANT
  Worlds      \* the worlds of this run: one of the sets at the end of the file, for each configuration

-----------------------------------------------------------------------------
\* Names and values.

Programs == {"hook", "drain", "import", "link", "sync", "repair", "person", "init", "uninstall", "purge", "stray"}
Commands == {"import", "link", "sync"}          \* a person types them, and each records one thing

Nobody == "nobody"      \* has the lock
Gone   == "gone"        \* made a leftover: the program that made it has ended
Newer  == "newer"       \* made a temporary ref with a name that this version gives to none (5.1)
\* "purge" stands for every command that does the removal here (5.6): `purge`, and a `sync` or `fetch` that does it again.
\* "stray" is no program. It is the `git gc` of a `repair` that was killed, where no lock says that it is still at work (D89).

\* What is recorded. "e": what the event of the hook asks for. "a": the same for an event that was set aside before.
\* "i": what `import` records. "l": what `link` records. "r", "q": what only the remote has. "o": what the store had of the
\* session before that (`w.older`). "p": the entry of the session that is purged, and "t": its tombstone.
\* These have two halves here: an entry in the ledger (4.3) and a snapshot in the tree of the session ref (4.4).
WithSnapshot == {"o", "e", "a", "i"}
\* "The new snapshot replaces each current snapshot that it continues" (5.3, step 6): its entry names them in `replaces`, and
\* the new tree has "the current snapshots after this capture" (step 8). Here each capture continues "o", and none another one.
Replaced(S) == IF S \cap {"e", "a", "i"} # {} THEN {"o"} ELSE {}
Current(S)  == (S \cap WithSnapshot) \ Replaced(S)

\* A commit of the ledger: the records in its tree, and the trees of all commits before it (4.3).
First       == [recs |-> {}, hist |-> {}]
Child(c, x) == [recs |-> c.recs \cup x, hist |-> c.hist \cup {c.recs}]
Merge(c, d) == [recs |-> c.recs \cup d.recs, hist |-> c.hist \cup d.hist \cup {c.recs, d.recs}]
IsIn(c, d)  == c = d \/ (c.recs \in d.hist /\ c.hist \subseteq d.hist)      \* c is d or an ancestor of d

\* A commit of the session ref is the set of its snapshots. It has no parent (4.4).

\* A commit in the object store: of the ledger, named by its records, or of the session ref, named by its snapshots. A commit
\* of the ledger needs all commits before it.
OfLedger(c)  == {[of |-> "ledger", set |-> x] : x \in {c.recs} \cup c.hist}
OfSession(x) == {[of |-> "session", set |-> x]}
\* All that the store has of the session that is purged. It is another one than that of the captures, with a ref of its own. Two
\* objects stand for all of it: the commit that the ref names, and what that commit needs.
OfOther == {[of |-> "other", set |-> x] : x \in {{"p"}, {}}}
\* A pack is the set of what it holds. One for what nothing reaches has a file with the times of its objects (`.mtimes`).
Times   == [of |-> "times", set |-> {}]
Rest(x) == Times \in x
\* One that has a `.keep` file beside it is left whole by every `git gc`. A `git fetch` has one from the end of its `index-pack`
\* to its own end (gitregister fetches with `fetch.unpackLimit=1`, 5.5), so one that is killed in between leaves it there
\* (tried with both Gits).
Keep    == [of |-> "keep", set |-> {}]
\* Damage (D96). A file can have the name of a single object and be no whole one. "nothing": Git, shown the single files alone,
\* calls that object missing, because its first bytes are damaged or no object's. "empty": the same, and there is nothing in it.
\* "cut": Git takes it for the object and cannot read it to its end. And a copy in a pack can be damaged.
Damaged(S, how) == {[of |-> x, is |-> how] : x \in S}
Bad(x) == [x EXCEPT !.of = [ledger |-> "bad ledger", session |-> "bad session", other |-> "bad other"][@]]

\* The files that a killed writer or Git leaves beside its temporary refs and its lock files of refs (5.1, "Leftovers").
\*   "unfinished"             what has a temporary name (`tmp_*`, `.tmp-*`, the `.keep` of a `fast-import`), one element for all
\*                            that one run has
\*   "pack"                   a pack that has its name and no index. One that holds nothing is one that gets no index: `git
\*                            index-pack` cannot read it
\*   "gc.pid", "gc.pid.lock"  how one `git gc` keeps a second one out
Kinds == {"unfinished", "pack", "gc.pid", "gc.pid.lock"}

-----------------------------------------------------------------------------
VARIABLES
  w,          \* the world of this behaviour; it never changes
  \* Programs
  pc,         \* where each program is
  plan,       \* what it read, and what it wants to add
  job,        \* what the Git that it started is doing
  reader,     \* the programs whose reading Git is open (7.1)
  run,        \* of `repair`: its part, whether it has the person's word ("no", "yes", or "was" when its own lock file has
              \* been there and nobody has begun since), whether something is not in order, and whether it met an object that
              \* it could not read
  said,       \* what each program has told its caller
  \* The lock of the store, and the sign beside it
  lock,       \* the program that has the open file, itself or through a Git that it lent it to, or Nobody
  copy,       \* a child that is being started still has a copy of the open file, and its program has let go
  sign,       \* who has the lock on `lock.wait`, or Nobody
  \* The store
  refs,       \* ledger, session, remote: what each ref names. packed: what packed-refs has for the ledger. other: what the ref
              \* of the session that is purged reaches
  single,     \* the commits that lie there as single objects
  packs,      \* the packs that have their index. A pack is what it holds, and that is also its name
  broken,     \* the files with the name of a single object that are no whole one: see `Damaged`
  temps,      \* the temporary refs, one element for all of one attempt
  reflocks,   \* the lock files of refs (`*.lock` under refs/register, `packed-refs.lock`, `packed-refs.new`)
  files,      \* what else a writer has while it works: see `Kinds`
  guarded,    \* the store's own `config` has the keys for a Git that gitregister does not start (5.1, "Packing"; `Forms`)
  \* Beside the store
  queue, aside,   \* the events that wait, and those in `events/failed/`
  captured,       \* the snapshots of which `state/captured/` says that the store has them
  keys,           \* the keys of our hook in the configuration
  here,           \* a file `purging/<session id>` says that the removal here is not finished (5.6)
  \* What only the model knows
  kills, noted, robbed, mistaken

vars == <<w, pc, plan, job, reader, run, said, lock, copy, sign, refs, single, packs, broken, temps, reflocks, files,
          guarded, queue, aside, captured, keys, here, kills, noted, robbed, mistaken>>

progs  == <<pc, plan, job, reader, run, said>>
locks  == <<lock, copy, sign>>
store  == <<refs, single, packs, broken>>
rest   == <<temps, reflocks, files>>             \* what a crash can leave
events == <<queue, aside, captured, noted>>
others == <<guarded, keys, here, kills>>
ghosts == <<robbed, mistaken>>

NoneSeen == [files |-> {}, locks |-> {}, none |-> {}, walks |-> FALSE]
NoPlan == [ledger |-> First, session |-> {}, remote |-> First, other |-> {}, adds |-> {}, seen |-> NoneSeen]
\* left: the refs that a transaction still has to move. found: what a `fast-import` found and does not write again. old, new:
\* the packs that a `gc` found, and those that it makes. drops: what it drops of that which nothing reaches: "nothing", what
\* is "old" (two weeks), or "all" (`--prune=now`). form: how it packs (`Forms`).
NoJob  == [does |-> "none", at |-> "", left |-> {}, found |-> {}, old |-> {}, new |-> {}, drops |-> "nothing", form |-> "all"]
Job(does, at, left) == [NoJob EXCEPT !.does = does, !.at = at, !.left = left]
File(what, of, p) == [what |-> what, of |-> of, by |-> p, old |-> FALSE]

Init ==
  /\ w \in Worlds
  /\ refs = LET older == w.older \cup (IF w.other = {} /\ ~w.fetches THEN {} ELSE {"p"})
                begin == IF older = {} THEN First ELSE Child(First, older)
            IN [ledger |-> begin, session |-> w.older \cup w.half, remote |-> First, packed |-> begin, other |-> w.other]
  /\ pc = [p \in Programs |->
             CASE p \notin w.cast                      -> "off"
               [] p = "drain" /\ "hook" \in w.cast     -> "off"      \* the hook starts it
               [] p = "person" /\ w.late               -> "off"      \* `PersonComes`
               [] p = "repair" /\ p \in w.later        -> "over"     \* `RepairAgain`
               [] p \in w.later \cup {"stray"}          -> "off"      \* `Comes`
               [] p \in {"hook", "person"}             -> "begin"
               [] OTHER                                -> "ask"]
  /\ plan = [p \in Programs |-> NoPlan]
  /\ job = [p \in Programs |-> IF p = "stray" /\ w.unseen # ""
                               THEN [NoJob EXCEPT !.does = "gc", !.at = "list", !.drops = w.unseen] ELSE NoJob]
  /\ reader = {}
  /\ run = [part |-> IF w.alone /\ ~w.locks THEN 0 ELSE 1, word |-> IF w.alone THEN "yes" ELSE "no", bad |-> FALSE,
            unread |-> FALSE]
  /\ said = [p \in Programs |-> ""]
  /\ lock = Nobody /\ copy = FALSE
  /\ sign = IF w.stopped = {} THEN Nobody ELSE CHOOSE p \in w.stopped : TRUE
  /\ packs = LET bad  == {Bad(x) : x \in w.rotten}
                 pack == (OfLedger(refs.ledger) \ w.rotten) \cup (IF w.packed THEN OfSession(refs.session) ELSE {})
                         \cup (refs.other \ w.nowhere)
             IN ((IF w.kept THEN {pack, bad \cup {Keep}} ELSE {pack \cup bad})
                 \cup (IF w.unreached = {} THEN {} ELSE {w.unreached \cup {Times}})) \ ({x.of : x \in w.files} \cup {{}})
  /\ broken = w.broken
  \* What the pack has damaged of the ledger is there as a single object too, or `w.lost`.
  /\ single = ((IF w.packed THEN {} ELSE OfSession(refs.session)) \cup (w.rotten \cap OfLedger(refs.ledger)))
              \ ({x.of : x \in w.broken} \cup w.nowhere)
  /\ temps = w.temps /\ guarded = w.guarded
  \* Without locks a `git gc` of ours that drops something runs under a lock file that `repair` made (5.1).
  /\ reflocks = IF w.unseen = "all" THEN {[ref |-> "ledger", by |-> Gone]} ELSE {}
  /\ files = w.files \cup (IF w.unseen = "" THEN {} ELSE {File("gc.pid", {}, "stray")})
  /\ queue = {} /\ aside = w.aside /\ captured = {}
  /\ keys = {} /\ here = w.here
  /\ kills = w.kills
  /\ noted = w.aside
  /\ robbed = {} /\ mistaken = FALSE

-----------------------------------------------------------------------------
\* Small helpers.

Cast == w.cast \cup {"stray"}
IsAlive(p)  == pc[p] \notin {"off", "over", "dead"}
Runs(p)     == IsAlive(p) /\ p \notin w.stopped
IsAtWork(p) == job[p].does # "none"                       \* its Git is
IsLent(p)   == job[p].does \notin {"none", "index"} /\ p # "person"      \* that Git has the open file of the lock

Mine(S, p) == {x \in S : x.by = p}
Not(S, p)  == {x \in S : x.by # p}
Left(S, p) == Not(S, p) \cup {[x EXCEPT !.by = Gone] : x \in Mine(S, p)}    \* what p made is a leftover now

\* The next step of p. When a Git ends and its program is dead, nobody goes on.
Goto(p, step) == pc' = [pc EXCEPT ![p] = step]
Return(p, step) == pc' = IF IsAlive(p) THEN [pc EXCEPT ![p] = step] ELSE pc
\* The system keeps the lock until the last copy of the open file is closed (D26, D31).
GitLetsGo(p) == lock' = IF lock = p /\ ~IsAlive(p) /\ ~copy THEN Nobody ELSE lock

\* 5.1, "The order of `repair`": 1. it "puts events back"; 2. it "drains, as a reader does"; 3. the rest, "in one hold of
\* `lock`". A part with nothing to do is passed over: "a queue with nothing to do is learned from the file system alone".
\* Where there are no locks, `repair --nothing-running` has a part 0 before these, the steps 1 to 5 of its order: what only
\* the person's word allows, the removal here of a purge, and the `git gc` that takes objects away (D89, D94). After it, in
\* step 6, "others can be at work by now, so nothing more is done on the person's word".
Part == IF run.part = 0 THEN 0 ELSE IF run.part = 1 /\ aside # {} THEN 1 ELSE IF run.part # 3 /\ queue # {} THEN 2 ELSE 3
IsDraining(p)  == p = "drain" \/ (p = "repair" /\ run.part = 2)
IsRepairing(p) == p = "repair" /\ run.part = 3
IsAlone(p)     == p = "repair" /\ run.part = 0
IsRemoving(p)  == p = "purge" \/ IsAlone(p)
Fetches(p)     == p = "import" /\ w.fetches                     \* it is `transcript --fetch`
\* It has brought a tree that the checks refuse, and wants nothing of it any more (5.5).
HasRefused(p)  == Fetches(p) /\ w.refused /\ plan[p].adds = {}
\* A removal that takes objects away as well: a `git gc --prune=now` is part of it (5.1, 5.5, 5.6).
TakesObjects(p) == IsAlone(p) \/ (w.locks /\ (p = "purge" \/ HasRefused(p)))

\* The remote's ledger. In one world it has two commits of its own, and a `sync` that was killed has brought the older one.
OfRemote == IF w.ahead THEN Child(Child(First, {"r"}), {"q"}) ELSE Child(First, {"r"})

\* Every object of which there is a whole copy. And what a listing of the store names: it does not look whether a copy is whole.
There  == (single \cup UNION packs) \ ({Times, Keep} \cup {Bad(x) : x \in w.rotten})
Listed == There \cup {x.of : x \in broken} \cup {x \in w.rotten : Bad(x) \in UNION packs}
\* What Git reads. 2.56 ends at a single copy of a blob that is cut, also when a pack has the object whole. (It passes over
\* one that is "nothing", and 2.34 over both. Tried.)
Reads  == There \ {x.of : x \in {y \in broken : y.is = "cut"}}
Kept  == {x \in packs : Keep \in x}                    \* the packs that Git keeps whole
\* What the packs of S have, by name. A name does not say whether the copy is whole.
NamesIn(S) == UNION S \cup {x \in w.rotten : Bad(x) \in UNION S}
\* What the refs of gitregister reach, of the temporary ones those in T.
ReachedWith(T) == OfLedger(refs.ledger) \cup OfLedger(refs.remote) \cup OfSession(refs.session) \cup refs.other
                  \cup UNION {t.names : t \in T}
Reached == ReachedWith(temps)
\* What any ref of the store reaches, or its `HEAD`. Somebody else can have made one (`w.mine`). Git drops nothing of it.
Held == Reached \cup w.mine
HasUnreached == ~(Listed \subseteq Reached)     \* there is "an object that no ref of gitregister reaches" (5.6)

\* `repair --nothing-running`: "with that option the person says that no other gitregister or Git command is at work". With
\* locks that holds for its drain too, so that a stale lock file of Git is gone before that drain writes (packet M2-9).
\* Without them it holds until its own lock file is there (`Part`).
HasWord(p) == p = "repair" /\ run.word = "yes"
\* Where there are no locks "a `git gc` goes on when the command that started it is killed, the person cannot see that" (D89).
\* (Not in the instant in which it has its `gc.pid.lock`; and the other Gits end at once when their program is gone.)
IsUnseen(p) == ~w.locks /\ p # "person" /\ job[p].does = "gc" /\ job[p].at # "locked"
\* Whoever has the lock knows that no earlier writer that gitregister started is at work (D31), and with the person's word
\* nobody is.
IsSure(p) == w.locks \/ HasWord(p)
\* 5.1, "Leftovers": what p takes away when it finds it. With locks nearly everything goes at once. Without them "what has a
\* name of its own" goes when it is an hour old, and "what has a fixed name [...] is never removed by a writer". Three things
\* are not removed with locks either, because the `git gc` of a person can have them (D72, D76): a pack without its index, to
\* which `repair` and each removal that takes objects away give one, and `gc.pid` and `gc.pid.lock`, which are Git's: "only
\* `repair --nothing-running` removes it".
Takes(p, x) == CASE x.what = "unfinished"  -> IsSure(p) \/ x.old
                 [] x.what = "pack"        -> IsRepairing(p) \/ TakesObjects(p)
                 [] x.what = "gc.pid.lock" -> HasWord(p)
                 [] x.what = "gc.pid"      -> FALSE                      \* "nobody removes `gc.pid`" (D89, point 3)
\* The index "cannot be made either way" (5.1): there is nothing in the pack that Git can read, or the reason lies elsewhere, "a
\* full disk for one" (D90, `w.full`). A damaged single copy beside the pack is no reason: Git refuses the pack then, and "it is
\* made once more beside nothing" (D96, point 1). "The second try is `repair`'s", and "another writer leaves a pack that Git
\* refuses" (point 6). Both tries are one step, so the look for a `gc` at work is after the last one.
GetsNoIndex(x) == x.of = {} \/ w.full
GetsIndex(p, x, damage) == ~GetsNoIndex(x) /\ (p = "repair" \/ x.of \cap {y.of : y \in damage} = {})
\* D96, points 7 and 9. Git 2.56 stops its `gc` beside a file that has the name of a single object and is none ("empty",
\* "nothing"), and a write of that object leaves the file as it is. So `repair` looks for such files before it reads and writes
\* anything, and each removal that takes objects away and each drain that packs right before its `gc` (`AsksFiles`). They have
\* fixed names, so without locks that is for `repair --nothing-running`.
Clears(p) == ((IsRepairing(p) \/ p = "drain") /\ w.locks) \/ TakesObjects(p)
IsNothing(x) == x.is \in {"empty", "nothing"}
\* An empty one can be told by its size alone, without Git. So "whoever holds the lock removes the empty files under
\* `objects/xx/` before it writes" (D96, point 10), with the other leftovers (`Look`), and a `sync` before its `git fetch`.
IsEmpty(x) == x.is = "empty"
\* What stays until somebody runs `repair --nothing-running`, with locks too. (A `gc.pid` goes with the next `git gc`.)
OnlyTheWordRemoves(x) == x.what = "gc.pid.lock" \/ (x.what = "pack" /\ GetsNoIndex(x))
\* "A pack gets its index only while the store has no `gc.pid.lock` and no `gc.pid` younger than 12 hours (as long as Git
\* respects one)" (5.1, D80). Nobody asks here whether its process still lives, so what a killed `gc` left waits for as long.
AGcCanBeAtWork == \E x \in files : x.what = "gc.pid.lock" \/ (x.what = "gc.pid" /\ ~x.old)

\* 5.5, step 4: "The copy of the remote's ledger moves first, in a transaction of its own [...], and the local ledger after it"
\* (D70).
\* So a `sync` plans twice: the copy alone, and when that is there, the merge. `repair` ends a merge that was cut short "from
\* the store alone" in the same way (D78), before it completes captures: two plans here too.
IsMerge(p, pl) == (p = "sync" \/ IsRepairing(p)) /\ ~IsIn(pl.remote, pl.ledger)
NewLedger(p, pl) ==
  IF IsMerge(p, pl) THEN Merge(pl.ledger, pl.remote)
  ELSE IF pl.adds \subseteq pl.ledger.recs THEN pl.ledger ELSE Child(pl.ledger, pl.adds \ pl.ledger.recs)
NewSession(p, pl) == (pl.session \ Replaced(pl.adds)) \cup (pl.adds \cap WithSnapshot)
NewRemote(p, pl)  == IF p = "sync" THEN OfRemote ELSE pl.remote
New(p, ref) == CASE ref = "ledger"  -> NewLedger(p, plan[p])
                 [] ref = "session" -> NewSession(p, plan[p])
                 [] ref = "remote"  -> NewRemote(p, plan[p])
                 [] ref = "other"   -> IF "p" \in plan[p].adds THEN OfOther ELSE plan[p].other

\* The refs that the transaction of p names, as a change or as a check (D31: "every ref that a plan depends on").
Named(p) == CASE p = "link" \/ IsRemoving(p) -> {"ledger"}
              [] p = "import" /\ w.same -> {"ledger", "other"}
              [] p = "sync" -> IF plan[p].remote # OfRemote THEN {"remote"} ELSE {"ledger", "remote"}
              [] OTHER      -> IF IsMerge(p, plan[p]) THEN {"ledger", "remote"} ELSE {"ledger", "session"}
Changed(p) == {ref \in Named(p) : New(p, ref) # plan[p][ref]}
\* The commits that p has to make for that. The copy of a remote's ledger needs none: the fetch brought it.
Made(p) == (IF "ledger" \in Changed(p) THEN OfLedger(New(p, "ledger")) \ OfLedger(plan[p].ledger) ELSE {})
           \cup (IF "session" \in Changed(p) THEN OfSession(New(p, "session")) ELSE {})
           \cup (IF "other" \in Changed(p) THEN OfOther ELSE {})

IsRecorded(x) == x \in refs.ledger.recs /\ (x \in WithSnapshot => x \in refs.session)

\* 4.3: "it is a superset of every remote ledger it has seen, once that merge has ended". One that was cut short is there when
\* the copy has "a record that the ledger lacks". Not when it is ahead in Git's sense: a drain can have added to the ledger
\* since.
IsMerged == IsIn(refs.remote, refs.ledger)
\* What `repair` puts in order (5.1, 5.5, 5.6; REQ-INST-006): nothing is left of a killed writer, no capture has one half only,
\* no merge was cut short, and the store's `config` has the two keys. What a program or a Git at work has is no leftover. Every
\* object that its refs need can be read, and no file is left that is no object (proposed for D96, point 7). Where there are no
\* locks, `repair --nothing-running` also takes away what `transcript --fetch` has brought and no ref has (5.1, step 5). With
\* locks that command does it itself, and what is left when it is killed is no disorder that `repair` knows of (header, "What
\* no rule closes").
IsMended ==
  /\ \A x \in files \cup reflocks : x.by # Gone
  /\ \A x \in temps : x.by # Gone /\ (run.word # "no" => x.by # Newer)
  /\ refs.session = Current(refs.ledger.recs)
  /\ refs.other = {} \/ refs.ledger.recs \cap {"p", "t"} # {}
  /\ IsMerged /\ guarded
  /\ Reached \subseteq Reads /\ \A x \in broken : ~IsNothing(x)
  /\ w.locks \/ ~w.fetches \/ OfOther \cap There \subseteq refs.other

-----------------------------------------------------------------------------
\* Hooks. 5.1: "Hooks do one thing: write an event file and start `gitregister drain` detached". "A hook writes its event
\* file completely and under a name that nothing else has", so that is one step. A hook never looks at the lock.

QueueEvent ==
  /\ pc["hook"] = "begin"
  /\ queue' = queue \cup {"e"} /\ noted' = noted \cup {"e"}
  /\ Goto("hook", "queued")
  /\ UNCHANGED <<plan, job, reader, run, said, aside, captured, locks, store, rest, others, ghosts>>

StartDrain ==
  /\ pc["hook"] = "queued"
  /\ pc' = [pc EXCEPT !["hook"] = "over", !["drain"] = "ask"]
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

HookStep == QueueEvent \/ StartDrain

-----------------------------------------------------------------------------
\* The lock. 4.1: "locked by the one process that is changing the store (an advisory lock of the operating system
\* on this file [...])".

\* The first step of p when it has the lock.
FirstStep(p) ==
  CASE w.endless             -> "free"           \* a world about the lock alone
    [] p = "sync"            -> IF IsMerged THEN "fetch" ELSE "read"      \* "end it before anything else" (5.5, step 4)
    [] p = "init"            -> "set command"
    [] p = "uninstall"       -> "unset"
    [] p = "repair"          -> IF Part = 0 THEN "probe" ELSE <<"put back", "read", "look">>[Part]
    [] p = "purge"           -> "mark"
    [] OTHER                 -> "read"

\* Without locks the system answers "not supported" and the program goes on (D35). A drain asks for its turn only while no
\* command waits, but its last request does not look at the sign. That one comes after 10 seconds. A waiting command that is
\* not stopped has asked 200 times by then, so here it is the request beside one that is stopped. Where there are no locks a
\* drain "ends without touching anything" when it sees the announcement of `repair` (`Announce.tla` has that, and the hour
\* after which it does not hold any more). And `repair --nothing-running` waits "until those are gone that it saw at its first
\* look, and only then takes away what is left of these: a hook's drain that began a moment before is at work, and the person
\* does not know of it" (5.1, step 1). (Here the wait ends when that drain does; in the product after 10 seconds at the
\* latest: header, "What no rule closes".)
HasAnnounced == IsAlone("repair") /\ IsAlive("repair") /\ pc["repair"] # "ask" /\ run.word = "yes"
NoDrainIsAtWork == (IsAlive("drain") => pc["drain"] = "ask") /\ (IsAtWork("drain") => IsUnseen("drain"))

Ask(p) ==
  /\ pc[p] = "ask" /\ Runs(p) /\ (IsAlone(p) => NoDrainIsAtWork)
  /\ IF w.locks
       THEN /\ lock = Nobody
            /\ p = "drain" => sign \in {Nobody} \cup w.stopped
            /\ lock' = p
       ELSE UNCHANGED lock
  /\ sign' = IF sign = p THEN Nobody ELSE sign
  /\ run' = IF p = "repair" THEN [run EXCEPT !.part = Part] ELSE IF run.word = "was" THEN [run EXCEPT !.word = "no"] ELSE run
  /\ Goto(p, IF p = "drain" /\ HasAnnounced THEN "over" ELSE FirstStep(p))
  /\ UNCHANGED <<plan, job, reader, said, copy, store, rest, events, others, ghosts>>

\* "Every command but `drain` that finds `lock` busy takes a lock of the operating system on the empty file
\* `register/lock.wait` and keeps it until it has `lock` or gives up."
GiveSign(p) ==
  /\ w.signs /\ p # "drain"
  /\ pc[p] = "ask" /\ Runs(p) /\ lock # Nobody /\ sign = Nobody
  /\ sign' = p
  /\ UNCHANGED <<progs, lock, copy, store, rest, events, others, ghosts>>

\* "Waits up to 10 seconds for `lock` and then ends with status 2 and `another gitregister command is running; try again`:
\* nothing was written". The model has no clock: whoever finds the lock busy can give up at any time. "`repair` is the one
\* command that can have written when its wait for `lock` ends: it says what it did before that." When it is its drain that
\* gives up, the events wait and `repair` goes on, as a reader does.
GiveUp(p) ==
  /\ pc[p] = "ask" /\ Runs(p) /\ w.locks /\ lock # Nobody /\ ~w.endless
  /\ IF p = "repair" /\ Part = 2
       THEN /\ run' = [run EXCEPT !.part = 3, !.bad = TRUE]
            /\ UNCHANGED <<pc, said>>
       ELSE /\ said' = [said EXCEPT ![p] = IF p = "repair" /\ run.part # 1 THEN "something remains" ELSE "busy"]
            /\ Goto(p, "over") /\ UNCHANGED run
  /\ sign' = IF sign = p THEN Nobody ELSE sign
  /\ UNCHANGED <<plan, job, reader, lock, copy, store, rest, events, others, ghosts>>

\* `repair` speaks of all that is there. Without the person's word, and when others have begun since, it speaks only of what is
\* older than an hour, as of the moment of its look.
SeesAll == w.locks \/ run.word # "no"

Release(p) ==
  /\ pc[p] = "free" /\ Runs(p)
  \* A child that another thread is starting has every open file until its exec, so the lock can stay for a moment.
  /\ IF w.locks
       THEN \/ lock' = Nobody /\ UNCHANGED copy
            \/ w.copies /\ copy' = TRUE /\ UNCHANGED lock
       ELSE UNCHANGED <<lock, copy>>
  /\ plan' = [plan EXCEPT ![p] = NoPlan]
  /\ reader' = reader \ {p}
  /\ IF p = "drain" /\ w.endless
       THEN Goto(p, "ask") /\ UNCHANGED <<run, said, mistaken>>      \* hooks go on, and with them the drains
     ELSE IF p = "repair" /\ run.part # 3 /\ (run.part = 0 => ~run.bad)
       THEN /\ run' = [run EXCEPT !.part = @ + 1]                    \* the next part takes the lock itself
            /\ Goto(p, "ask") /\ UNCHANGED <<said, mistaken>>
     ELSE /\ Goto(p, "over") /\ UNCHANGED run
          /\ IF p = "repair"
               THEN /\ said' = [said EXCEPT ![p] = IF run.bad THEN "something remains" ELSE "in order"]
                    \* Without locks it speaks only of what is older than an hour. Beside a Git of the person it speaks of
                    \* what it saw: that Git holds nothing, and can be killed after the look.
                    /\ mistaken' = (mistaken \/ (~run.bad /\ SeesAll /\ "person" \notin w.cast /\ ~IsMended))
               ELSE UNCHANGED <<said, mistaken>>
  /\ reflocks' = IF IsAlone(p) THEN Not(reflocks, p) ELSE reflocks           \* its own lock file, when its `gc` failed
  /\ UNCHANGED <<job, sign, store, temps, files, events, others, robbed>>

CopyGoes ==
  /\ copy /\ copy' = FALSE /\ lock' = Nobody
  /\ UNCHANGED <<progs, sign, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
\* A write (5.1, "Drain"): read, plan, remove what killed writers left, objects, refs, state and events. The third part of
\* `repair` looks for leftovers first and plans then. It makes a missing entry from the manifest of the snapshot, so it
\* completes only what it can read.

Read(p) ==
  /\ pc[p] = "read" /\ Runs(p)
  /\ LET halves == (IF OfSession(refs.session) \subseteq Reads THEN refs.session \ refs.ledger.recs ELSE {})     \* no entry yet
                   \cup (IF refs.other # {} /\ refs.other \subseteq Reads /\ refs.ledger.recs \cap {"p", "t"} = {} THEN {"p"}
                         ELSE {})
         new == [ledger |-> refs.ledger, session |-> refs.session, remote |-> refs.remote, other |-> refs.other,
                 seen |-> NoneSeen,
                 adds |-> CASE IsDraining(p)  -> queue
                            [] IsRepairing(p) -> IF IsMerged THEN halves ELSE {}
                            [] p = "import"   -> IF ~w.same THEN {"i"} ELSE IF "t" \in refs.ledger.recs THEN {} ELSE {"p"}
                            [] p = "link"     -> {"l"}
                            [] IsRemoving(p)  -> IF here THEN {"t"} ELSE {}
                            [] OTHER          -> {}]
         writes == NewLedger(p, new) # new.ledger \/ NewSession(p, new) # new.session \/ NewRemote(p, new) # new.remote
                   \/ ("p" \in new.adds /\ new.other = {})
     IN /\ plan' = [plan EXCEPT ![p] = new]
        /\ Goto(p, IF IsRepairing(p) THEN IF writes THEN "make" ELSE "pack"
                   ELSE IF IsRemoving(p) THEN IF writes THEN "make" ELSE "forget"
                   ELSE IF writes THEN "look" ELSE "state")
  /\ reader' = reader \cup {p}
  /\ run' = IF IsRepairing(p) THEN [run EXCEPT !.unread = ~(Reached \subseteq Reads)] ELSE run
  /\ UNCHANGED <<job, said, locks, store, rest, events, others, ghosts>>

\* 5.1, "Leftovers". The look and the removal are two steps: "the age of a file says nothing about the file that is removed a
\* moment later" (D35). The look decides and notes names, and what then goes is what has the name. What has a temporary name
\* has one of its own. `gc.pid`, `gc.pid.lock` and the lock file of a ref always have the same name. "A pack is named after
\* its content", so a later `gc` over the same objects gives its pack the same name again (tried with both Gits). walks:
\* "every ref of the store, those of gitregister and any other, and its `HEAD` can be walked without" the packs that have no
\* index, "and every object of that walk can be read to its end" (5.1; D90, D96). "What a killed writer left under
\* `refs/register/tmp/` goes first" (D96, point 3), so that does not count.
Name(x) == [what |-> x.what, of |-> x.of, by |-> IF x.what = "unfinished" THEN x.by ELSE ""]

Look(p) ==
  /\ pc[p] = "look" /\ Runs(p)
  /\ plan' = [plan EXCEPT ![p].seen = [files |-> {Name(x) : x \in {y \in files : Takes(p, y)}},
                                       locks |-> IF IsSure(p) THEN {x.ref : x \in reflocks} ELSE {},
                                       none |-> IF IsSure(p) THEN {x.of : x \in {y \in broken : IsEmpty(y)}} ELSE {},
                                       walks |-> ReachedWith({x \in temps : x.by = Newer}) \cup w.mine \subseteq Reads]]
  /\ Goto(p, "remove")
  /\ UNCHANGED <<job, reader, run, said, locks, store, rest, events, others, ghosts>>

\* Where p goes on when all that is gone.
Cleaned(p) == IF IsRepairing(p) THEN IF guarded THEN "read" ELSE "keys" ELSE IF IsRemoving(p) THEN "read"
              ELSE IF HasRefused(p) THEN "pack" ELSE IF Made(p) = {} THEN "move" ELSE "make"
HasNothing == \E x \in broken : IsNothing(x)
\* "Nobody packs while one is there that could get no index, `repair` neither (the older Git deletes such a pack when it packs,
\* and it may be one that lost its index through damage)". The others have their index by now, came a moment ago, or wait for
\* theirs because a `gc` can be at work.
MayPack == \A x \in files : x.what # "pack"

Remove(p) ==
  /\ pc[p] = "remove" /\ Runs(p)
  /\ LET named   == {x \in files : Name(x) \in plan[p].seen.files}
         whole   == {x \in named : x.what = "pack" /\ GetsIndex(p, x, broken)}
         indexed == IF HasWord(p) \/ ~AGcCanBeAtWork THEN whole ELSE {}
         \* "When the index cannot be made either way, the pack stays and is named, and only `repair --nothing-running` removes
         \* it, and only when every ref" can be walked without it. It goes by its name, whether it has an index by now or not.
         spoilt  == {x \in named : x.what = "pack"} \ whole
         thrown  == {x.of : x \in {y \in plan[p].seen.files : y.what = "pack" /\ GetsNoIndex(y)}}
         isGiven == HasWord(p) /\ plan[p].seen.walks
         \* A removal that takes objects away removes the `.keep` files first. Nobody who needs one is at work then.
         left    == (packs \cup {x.of : x \in indexed}) \ (IF isGiven THEN thrown ELSE {})
         gone    == named \ (whole \cup (IF isGiven THEN {} ELSE spoilt))
         locked  == {x \in reflocks : x.ref \in plan[p].seen.locks}
         \* The temporary refs go last, each with the value that it was found with, so by the name of one attempt only.
         \* "One with any other name [...]: no writer removes it", but `repair --nothing-running` does.
         tmp     == {t \in temps : IF t.by = Newer THEN HasWord(p) ELSE IsSure(p) \/ t.old}
         taken   == {[from |-> x.by, what |-> x.what] : x \in gone}
                    \cup {[from |-> x.by, what |-> "ref lock"] : x \in locked}
                    \cup {[from |-> x.by, what |-> "temporary ref"] : x \in tmp}
     IN /\ files' = files \ (gone \cup indexed)
        /\ packs' = IF TakesObjects(p) THEN {x \ {Keep} : x \in left} ELSE left
        /\ reflocks' = reflocks \ locked
        /\ temps' = temps \ tmp
        \* The one Git that can be at work without the lock is the `index-pack` of a `git fetch` that was killed alone (D51).
        /\ robbed' = robbed \cup {x \in taken : x.from \in Programs /\ job[x.from].does # "index"}
  /\ LET names == plan[p].seen.none
     IN broken' = {x \in broken : x.of \notin names} /\ single' = single \ names
  /\ plan' = [plan EXCEPT ![p].seen = NoneSeen]
  /\ Goto(p, IF IsRepairing(p) /\ Clears(p) /\ (\E x \in broken' : IsNothing(x)) THEN "files" ELSE Cleaned(p))
  /\ UNCHANGED <<job, reader, run, said, locks, refs, events, others, mistaken>>

\* The files that have the name of a single object and are none (D96, point 7). Git says which they are: shown the
\* single files alone, it calls them missing. Such a file goes when there is nothing in it, when the store by itself has its
\* object whole in a pack, or when no ref needs that object. Any other stays: it is all that there is of what a ref needs, and
\* to take it away is for a person, as with a pack that a ref needs (D90). The packs have their indexes by now, and the refs
\* that a removal deletes are gone. Git says what the refs need, but not always where a part of that has no whole copy
\* (`answers`). The question and the removal are two steps, as with leftovers.
MustAsk(p) == pc[p] = "files" \/ (pc[p] = "pack" /\ ~IsRepairing(p) /\ Clears(p) /\ MayPack /\ HasNothing)
AsksFiles(p) ==
  /\ MustAsk(p) /\ Runs(p)
  /\ \E answers \in IF Held \subseteq There THEN {TRUE} ELSE BOOLEAN :
       LET Goes(x) == IsNothing(x) /\ (IsEmpty(x) \/ x.of \in There \/ (answers /\ x.of \notin Held))
       IN plan' = [plan EXCEPT ![p].seen.none = {x.of : x \in {y \in broken : Goes(y)}}]
  /\ Goto(p, "clear")
  /\ UNCHANGED <<job, reader, run, said, locks, store, rest, events, others, ghosts>>

ClearsFiles(p) ==
  /\ pc[p] = "clear" /\ Runs(p)
  /\ LET names == plan[p].seen.none
     IN broken' = {x \in broken : x.of \notin names} /\ single' = single \ names
  /\ plan' = [plan EXCEPT ![p].seen = NoneSeen]
  /\ Goto(p, IF IsRepairing(p) THEN Cleaned(p) ELSE "pack now")
  /\ UNCHANGED <<job, reader, run, said, locks, refs, packs, rest, events, others, ghosts>>

\* "`init`, `repair` and a drain that is about to pack write them into a store that lacks them" (5.1, "Packing"): both keys in
\* one step, because "the `config` file is read, changed and replaced whole by a rename".
WriteKeys(p) ==
  /\ pc[p] = "keys" /\ Runs(p)
  /\ guarded' = TRUE
  /\ Goto(p, IF p = "repair" THEN "read" ELSE "pack")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, keys, here, kills, ghosts>>

\* p did not get through. Its events stay; a command says so; `repair` goes on to its answer.
Fail(p) ==
  /\ Goto(p, "free")
  /\ said' = IF p \in Commands THEN [said EXCEPT ![p] = "failed"] ELSE said
  /\ run' = IF p = "repair" THEN [run EXCEPT !.bad = TRUE] ELSE run

\* Step 1 of a write: "One `git fast-import` run creates every blob, tree and commit of the plan. Its commits go to refs under
\* `refs/register/tmp/`". Without locks a writer first looks for a lock file of Git (D35, "Added with M2-2c"). `transcript
\* --fetch` goes the same way (`Fetches`): it "asks the ledger for the purge tombstone again in the hold of the lock in which
\* that one commit is fetched into the store", "and before anything of it is written there" (5.5). Its Git is a `git fetch`
\* (`FetchEnds`), what that brings is under no ref, and the last step moves the one ref. (In between it asks the remote again,
\* D93, point 5, which is no step of the store.) Without locks it looks for a lock file of Git before the fetch, too (D94,
\* points 4 and 6). A purge can run whole there between the question and the fetch. Then Git refuses the transaction of that
\* ref, because the ledger has moved, and what was brought stays until `repair --nothing-running`: the file of that purge
\* still has `here`.
StartImport(p) ==
  /\ pc[p] = "make" /\ Runs(p)
  /\ IF ~w.locks /\ reflocks # {}
       THEN Fail(p) /\ UNCHANGED <<job, reader, files>>
       ELSE \* An object that is there is not written again, and is not made younger (tried with both Gits, for one in a pack).
            \* Nor is one whose name a damaged file has. When that is a blob or a tree of the commit, Git says nothing, and
            \* the ref will name what cannot be read. At the commit itself it fails (tried with both Gits).
            /\ job' = [job EXCEPT ![p] = IF Fetches(p) THEN Job("fetch", "", {})
                                         ELSE [NoJob EXCEPT !.does = "import", !.found = Made(p) \cap Listed]]
            /\ files' = files \cup {File("unfinished", Made(p) \cap OfOther, p)}
            /\ reader' = reader \ {p}                    \* 7.1: "It ends that reader before it starts any program that writes"
            /\ Goto(p, "making") /\ UNCHANGED <<run, said>>
  /\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>

\* The objects are there, and nothing names them yet.
ImportWrites(p) ==
  /\ job[p].does = "import" /\ job[p].at = "" /\ Mine(files, p) # {}
  /\ single' = single \cup (Made(p) \ (job[p].found \cup Listed))
  /\ job' = [job EXCEPT ![p].at = "written"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, packs, broken, rest, events, others, ghosts>>

\* It makes the temporary refs and ends. Or it fails, because somebody removed what it had under a temporary name.
ImportEnds(p) ==
  /\ job[p].does = "import"
  /\ \/ /\ job[p].at = "written"
        /\ temps' = temps \cup {[by |-> IF IsAlive(p) THEN p ELSE Gone, old |-> FALSE, names |-> Made(p)]}
        /\ Return(p, "move") /\ UNCHANGED <<run, said>>
     \/ /\ job[p].at = "" /\ Mine(files, p) = {}
        /\ IF IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
        /\ UNCHANGED temps
  /\ files' = Not(files, p)
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ plan' = IF IsAlive(p) THEN plan ELSE [plan EXCEPT ![p] = NoPlan]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, copy, sign, store, reflocks, events, others, ghosts>>

\* Step 2: "Two `git update-ref --stdin` transactions, in this order: the first moves each session ref to its new commit; the
\* second moves `refs/register/ledger` and deletes the temporary refs. [...] Each ref has the old value the plan was computed
\* from. A write that has only one of the halves (`link`) has one transaction. Git takes all of the locks of a transaction
\* before it changes any ref." It waits a second for a lock file of somebody else and then fails. Every transaction "names the
\* ledger, at least as a check" (D89, point 4). And Git writes no name into a ref when that commit is not there; it does not
\* look at what the commit needs (tried with both Gits). The next transaction of p is the first of two.
IsOfSessions(p) == Changed(p) \in {{"session", "ledger"}, {"other", "ledger"}}
Tip(p, ref) == CASE ref \in {"ledger", "remote"} -> {[of |-> "ledger", set |-> New(p, ref).recs]}
                 [] ref = "session"              -> OfSession(New(p, ref))
                 [] ref = "other"                -> {x \in New(p, ref) : x.set # {}}

StartMove(p) ==
  /\ pc[p] = "move" /\ Runs(p)
  /\ LET moves   == IF IsOfSessions(p) THEN Changed(p) \ {"ledger"} ELSE Changed(p)
         part    == (IF IsOfSessions(p) THEN moves ELSE Named(p)) \cup {"ledger"}
         deletes == Made(p) # {} /\ ~IsOfSessions(p) /\ ~Fetches(p)     \* temporary refs: for that Git locks packed-refs too
         needs   == part \cup (IF deletes THEN {"packed-refs"} ELSE {})
         locked  == \E x \in reflocks : x.ref \in needs
         isGone  == deletes /\ Mine(temps, p) = {}
         current == \A ref \in part : refs[ref] = plan[p][ref]
         isThere == \A ref \in moves : Tip(p, ref) \subseteq There
     IN \/ /\ locked \/ isGone \/ (current /\ ~isThere)            \* isGone: a temporary ref that it would delete
           /\ Fail(p)
           /\ temps' \in {Not(temps, p), Left(temps, p)}          \* it tries to delete them, once
           /\ UNCHANGED <<job, reader, reflocks>>
        \/ /\ ~locked /\ ~isGone /\ ~current
           /\ Goto(p, "read")                                     \* somebody was faster: read and plan again
           /\ temps' \in {Not(temps, p), Left(temps, p)}
           /\ UNCHANGED <<job, reader, reflocks, run, said>>
        \/ /\ ~locked /\ ~isGone /\ current /\ isThere
           /\ job' = [job EXCEPT ![p] = Job("move", "", moves)]
           /\ reflocks' = reflocks \cup {[ref |-> ref, by |-> p] : ref \in needs}
           /\ reader' = reader \ {p}
           /\ Goto(p, "moving") /\ UNCHANGED <<temps, run, said>>
  /\ UNCHANGED <<plan, locks, store, files, events, others, ghosts>>

\* "A Git that is killed while it carries a transaction out [...] moves the refs one after another", and "Git does not promise
\* the order".
MoveRef(p) ==
  /\ job[p].does = "move" /\ job[p].left # {}
  /\ \E ref \in job[p].left :
       /\ refs' = [refs EXCEPT ![ref] = New(p, ref)]
       /\ reflocks' = {x \in reflocks : ~(x.by = p /\ x.ref = ref)}       \* the lock file becomes the ref
       /\ job' = [job EXCEPT ![p].left = @ \ {ref}]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, single, packs, broken, temps, files, events, others, ghosts>>

MoveEnds(p) ==
  /\ job[p].does = "move" /\ job[p].left = {}
  /\ IF IsOfSessions(p)
       THEN /\ temps' = IF IsAlive(p) THEN temps ELSE Left(temps, p)       \* the next transaction deletes them
            /\ plan' = [plan EXCEPT ![p] = IF ~IsAlive(p) THEN NoPlan
                                           ELSE [@ EXCEPT !.session = New(p, "session"), !.other = New(p, "other")]]
            /\ Return(p, "move")
       ELSE /\ temps' = Not(temps, p)
            /\ plan' = [plan EXCEPT ![p] = IF IsAlive(p) THEN @ ELSE NoPlan]
            /\ Return(p, IF IsRemoving(p) THEN "forget"
                         ELSE IF Made(p) = {} \/ (IsRepairing(p) /\ IsMerge(p, plan[p])) THEN "read"      \* for the second plan
                         ELSE IF IsRepairing(p) THEN "pack" ELSE "state")
  /\ reflocks' = Not(reflocks, p)
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, run, said, copy, sign, store, files, events, others, ghosts>>

\* Step 3: "State files are replaced atomically, in this order: [...] and the events last". Here one file stands for all of
\* them; the model `drain` has each. Whoever had nothing to write to the store may still have this file to write. "`import`
\* announces nothing, so without locks it writes no `state/captured/<id>`" (D89, point 5).
WriteState(p) ==
  /\ pc[p] = "state" /\ Runs(p)
  /\ captured' = captured \cup
       (IF (p = "import" /\ w.locks) \/ IsDraining(p) THEN {x \in plan[p].adds \cap WithSnapshot : IsRecorded(x)} ELSE {})
  /\ Goto(p, "settle")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, queue, aside, noted, others, ghosts>>

\* "An event is deleted only when what it asked for is true of the store". A command says what it wrote. The drain that a hook
\* started packs then, and writes the two keys before that; "a drain that a command runs before it reads does not". Nor does
\* one that gives way: "after a round it gives `lock` back, does not pack".
Settle(p) ==
  /\ pc[p] = "settle" /\ Runs(p)
  /\ queue' = IF IsDraining(p) THEN {x \in queue : x \notin plan[p].adds \/ ~IsRecorded(x)} ELSE queue
  /\ said' = IF p \in Commands THEN [said EXCEPT ![p] = "written"] ELSE said
  /\ \/ Goto(p, "free")
     \/ p = "drain" /\ Goto(p, IF guarded THEN "pack" ELSE "keys")
  /\ UNCHANGED <<plan, job, reader, run, locks, store, rest, aside, captured, noted, others, ghosts>>

\* The first part of `repair`: it moves the events of `events/failed/` back into the queue.
PutBack ==
  /\ pc["repair"] = "put back" /\ Runs("repair")
  /\ queue' = queue \cup aside /\ aside' = {}
  /\ Goto("repair", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, captured, noted, others, ghosts>>

\* The end of the third part: it "looks at the store and answers. What it says is in order was looked at after everything it
\* did". That look "is a listing of the leftovers and of such remotes" whose merge was cut short, "not a second check of the
\* store" (packet M2-9): what it could not complete it knows from its own steps (`Fail`), and since D78 a merge is one of these.
\* It sees names, and not who has them. When it met an object that it could not read, and can read it after its `gc`, it takes
\* the step for the captures once more, before it says anything (proposed for D96, point 7). Without locks it speaks only of
\* what is an hour old. A temporary ref with a strange name is no disorder; it mentions it.
LookLast ==
  /\ pc["repair"] = "last look" /\ Runs("repair")
  /\ LET finds == \/ \E x \in files : IsSure("repair") \/ x.old
                  \/ reflocks # {}
                  \/ \E x \in temps : x.by # Newer /\ (IsSure("repair") \/ x.old)
                  \/ ~IsMerged
                  \/ ~(Reached \subseteq Reads) \/ (IsSure("repair") /\ \E x \in broken : IsNothing(x))
     IN IF run.unread /\ Reached \subseteq Reads THEN Goto("repair", "read") /\ UNCHANGED run
        ELSE Goto("repair", "free") /\ run' = [run EXCEPT !.bad = @ \/ finds]
  /\ UNCHANGED <<plan, job, reader, said, locks, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
\* Packing (D30), one step for each thing that `git gc` does to the files of the store. The drain does it with Git's
\* thresholds, so it may do it or not. `repair` does it when there is something to pack. Both have the lock. A `git gc` that
\* a person runs in the store has none.

\* There is something to pack (crates/host/src/store_io/pack.rs). "`repair` runs its `gc` also when a `gc.pid` is all that is
\* there."
IsPacked == /\ single = {} /\ broken = {}
            /\ Cardinality({x \in packs \ Kept : ~Rest(x)}) <= 1 /\ Cardinality({x \in packs \ Kept : Rest(x)}) <= 1
HasWork  == ~IsPacked \/ \E x \in files : x.what = "gc.pid"
\* "A drain that is about to pack, which is before every `git gc --auto` of the detached drain, gives it its index first in
\* the same way, so that a `gc` which was killed between its two names is healed without a person" (5.1, D76). `repair` has
\* done it when it removed leftovers.
GiveIndexes ==
  /\ pc["drain"] = "pack" /\ Runs("drain") /\ ~AGcCanBeAtWork
  /\ LET found == {x \in files : x.what = "pack" /\ GetsIndex("drain", x, broken)}
     IN /\ found # {}
        /\ packs' = packs \cup {x.of : x \in found}
        /\ files' = files \ found
  /\ reader' = reader \ {"drain"}                    \* 7.1: `git index-pack` writes
  /\ UNCHANGED <<pc, plan, job, run, said, locks, refs, single, broken, temps, reflocks, events, others, ghosts>>

\* In one world a person comes only when a drain is about to pack, so when it has written the two keys (`AnOldStore`).
PersonComes ==
  /\ w.late /\ pc["person"] = "off" /\ pc["drain"] = "pack"
  /\ Goto("person", "begin")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

IsAt(p, step) == job[p].does = "gc" /\ job[p].at = step

\* It makes `gc.pid.lock`, and dies when there is one. With that in its hand it looks at `gc.pid`, and refuses when that is of a
\* process that lives. One of a process that has ended it takes over (tried with both Gits), but not when that number belongs to
\* another process again or the file names another machine: then after 12 hours.
\*
\* What it does with old objects and with refs is settled here. "gitregister's own `gc` gives its values on the command line":
\* it drops what nothing has reached for two weeks, and "on a file system without locks it prunes nothing, but for the one
\* that `repair --nothing-running` runs under `refs/register/ledger.lock`": that one drops all that nothing reaches. A
\* person's one reads the store's `config`: without the two keys it drops such objects and packs the refs. (Our own packs the
\* refs too, which is no step here. With the lock nobody else moves a ref, and without locks nobody removes a lock file of
\* Git, so Git's own rules hold: header, last part.)
Drops(p) == CASE p = "person"               -> IF guarded THEN "nothing" ELSE "old"
              [] pc[p] = "probe"            -> "nothing"
              [] TakesObjects(p)            -> "all"                                 \* `--prune=now`
              [] IsSure(p)                  -> "old"
              [] OTHER                      -> "nothing"

\* How it packs. "all": what the refs reach goes into one new pack, and of each object Git reads the copy that is whole, single
\* or in a pack. In the other forms it goes by names, and does not see whether that copy is whole (all tried with both Gits).
\*   "usual"  `git gc` as it comes. A pack that has a `.keep` stays as it is, and what it has is left out of the new one.
\*   "big"    The same for each pack over the `gc.bigPackThreshold` that a person can have in a configuration of their own.
\*   "auto"   `git gc --auto` when there are too many single objects: every pack stays, and only the single objects that none
\*            of them has go into the new one. Git starts one by itself after a `git fetch` that a person types.
\* At its end each of them deletes every single object that any pack has, by name again (`GcDropsIndexes`): where the copy in
\* the pack is the damaged one, that was the last whole copy. "Each `git gc` of gitregister has `repack.packKeptObjects=true` on
\* its command line", and a drain packs everything too, and not with `--auto`: it "sees for itself whether that is due" (D96,
\* point 9). A person's one reads the store's `config`, which has that key as well, `gc.bigPackThreshold=0` (point 10) and
\* `gc.auto=0` (proposed).
Forms(p)   == IF p # "person" \/ guarded THEN {"all"} ELSE {"usual", "big", "auto"}
Stay(form) == CASE form = "auto" -> packs                              \* the packs that it leaves as they are
                [] form = "big"  -> Kept \cup {x \in packs : ~Rest(x)}
                [] OTHER         -> Kept
LeftOut(form) == IF form = "all" THEN {} ELSE NamesIn(Stay(form))      \* what it does not pack, because one of these has it

\* The store has a `gc.pid` that Git still respects.
MustProbe == /\ \E x \in files : x.what = "gc.pid" /\ ~x.old
             /\ \A x \in files : x.what # "gc.pid.lock"

StartGc(p) ==
  /\ \/ p = "person" /\ pc[p] = "begin"
     \/ /\ p # "person" /\ pc[p] \in {"pack", "pack now"} /\ ~MustAsk(p) /\ Runs(p)
        /\ MayPack /\ (IsRepairing(p) => HasWork)
     \/ pc[p] = "probe" /\ Runs(p) /\ MustProbe                                                      \* `Probes`
  /\ \/ /\ \E x \in files : x.what = "gc.pid.lock" \/ (x.what = "gc.pid" /\ (x.by # Gone \/ ~x.old))
        /\ IF p = "person" THEN Goto(p, "over") /\ UNCHANGED <<run, said>> ELSE Fail(p)
        /\ UNCHANGED <<job, files>>
     \/ /\ \A x \in files : x.what # "gc.pid.lock" /\ (x.what = "gc.pid" => x.by = Gone)
        /\ \E form \in Forms(p) :
             job' = [job EXCEPT ![p] = [NoJob EXCEPT !.does = "gc", !.at = "locked", !.drops = Drops(p), !.form = form]]
        /\ files' = files \cup {File("gc.pid.lock", {}, p)}
        /\ Goto(p, "packing") /\ UNCHANGED <<run, said>>
  /\ reader' = reader \ {p}
  /\ UNCHANGED <<plan, locks, store, temps, reflocks, events, others, ghosts>>

\* `repair` can leave its `gc` out when an object of its refs cannot be read and has no single file that Git takes for it: there
\* is no whole copy, and Git would stop at it. But not when there is such a file: Git reads the copy that is whole, wherever it
\* is, and takes the other away (proposed for D96, point 7).
CannotHelp == \E x \in Reached \ Reads : x \notin {y.of : y \in {z \in broken : ~IsNothing(z)}}
SkipGc(p) ==
  /\ pc[p] \in {"pack", "pack now"} /\ (p = "drain" \/ ~MustAsk(p)) /\ Runs(p)
  /\ (IsRepairing(p) => ~HasWork \/ ~MayPack \/ CannotHelp) /\ (TakesObjects(p) => ~MayPack)
  /\ IF IsAlone(p) THEN Fail(p)
     ELSE Goto(p, IF p = "repair" THEN "last look" ELSE IF p = "drain" THEN "free" ELSE "ask store") /\ UNCHANGED <<run, said>>
  /\ UNCHANGED <<plan, job, reader, locks, store, rest, events, others, ghosts>>

\* It writes its number into the lock file and renames that to `gc.pid`. When somebody has removed the lock file, the rename
\* fails, Git does not look, and it goes on without a `gc.pid` (tried with both Gits).
GcTakesPid(p) ==
  /\ IsAt(p, "locked")
  /\ LET its == {x \in files : x.what = "gc.pid.lock"}
     IN files' = IF its = {} THEN files
                 ELSE {x \in files \ its : x.what # "gc.pid"} \cup {[x EXCEPT !.what = "gc.pid", !.old = FALSE] : x \in its}
  /\ job' = [job EXCEPT ![p].at = IF p = "person" /\ job[p].drops = "old" THEN "refs" ELSE "list"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, store, temps, reflocks, events, others, ghosts>>

\* `git pack-refs --all --prune`: packed-refs has the value of each ref now. Then it takes the lock of a ref and sees that the
\* ref still has that value.
GcPacksRef(p) ==
  /\ IsAt(p, "refs")
  /\ IF \E x \in reflocks : x.ref \in {"ledger", "packed-refs"}
       THEN job' = [job EXCEPT ![p].at = "list"] /\ UNCHANGED <<refs, reflocks>>
       ELSE /\ job' = [job EXCEPT ![p].at = "prune"]
            /\ refs' = [refs EXCEPT !.packed = refs.ledger]
            /\ reflocks' = reflocks \cup {[ref |-> "ledger", by |-> p]}
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, single, packs, broken, temps, files, events, others, ghosts>>

\* It deletes the file of the ref. From then on the ref has the value that packed-refs has.
GcPrunesRef(p) ==
  /\ IsAt(p, "prune")
  /\ refs' = [refs EXCEPT !.ledger = refs.packed]
  /\ reflocks' = Not(reflocks, p)
  /\ job' = [job EXCEPT ![p].at = "list"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, single, packs, broken, temps, files, events, others, ghosts>>

\* Where a ref names what has no whole copy, whoever made that ref, it stops here and drops nothing (`GcFails`; tried with both
\* Gits). It lists the packs that are there: Git 2.34 also those without an index, which it will delete with the others; a newer
\* one does not see them (tried with both). Then it writes a pack of all that the refs reach and one of the rest, and their
\* indexes, all under temporary names (`Forms`). (Git 2.34 leaves the rest as single objects: there as well, and so in one
\* world, `w.loosens`. So does the form "auto".) What the world calls `unreached` is older than two weeks.
GcWrites(p) ==
  /\ IsAt(p, "list") /\ Held \subseteq There
  /\ \E listed \in {packs, packs \cup {x.of : x \in {y \in files : y.what = "pack"}}} :
       LET form  == job[p].form
           stays == (There \ LeftOut(form)) \ (CASE job[p].drops = "old" -> w.unreached \ Held
                                                 [] job[p].drops = "all" -> There \ Held
                                                 [] OTHER                -> {})
           other == stays \ Held
           spare == IF other = {} \/ w.loosens \/ form = "auto" THEN {} ELSE {other \cup {Times}}
       IN /\ job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "written", !.old = listed \ Stay(form),
                                                 !.new = ({stays \cap Held} \ {{}}) \cup spare]]
          /\ single' = IF w.loosens THEN single \cup (other \ {x.of : x \in broken}) ELSE single
          /\ files' = files \cup {File("unfinished", stays \cap OfOther, p)}
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, packs, broken, temps, reflocks, events, others, ghosts>>

IsUnfinished(p) == \E x \in files : x.what = "unfinished" /\ x.by = p

\* It gives the packs their names, over those that have the same.
GcNamesPacks(p) ==
  /\ IsAt(p, "written") /\ IsUnfinished(p)
  /\ files' = {x \in files : ~(x.what = "pack" /\ x.of \in job[p].new)} \cup {File("pack", x, p) : x \in job[p].new \ packs}
  /\ job' = [job EXCEPT ![p].at = "named"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, store, temps, reflocks, events, others, ghosts>>

\* It gives the indexes their names, whether their packs are still there or not.
GcNamesIndexes(p) ==
  /\ IsAt(p, "named") /\ IsUnfinished(p)
  /\ LET whole == {x \in files : x.what = "pack" /\ x.of \in job[p].new}
     IN /\ packs' = packs \cup {x.of : x \in whole}
        /\ files' = {x \in files \ whole : ~(x.what = "unfinished" /\ x.by = p)}
  /\ job' = [job EXCEPT ![p].at = "indexed"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, single, broken, temps, reflocks, events, others, ghosts>>

\* It deletes the packs that it found at the beginning, but for one with the name of a new one. 2.56.1 deletes of each the index
\* first, as here; 2.34.8 the pack first, and an index without its pack harms nothing (tried). It does not look whether its own
\* packs can be read (tried with both Gits: the store is lost). A single object goes when any pack with an index has its name,
\* also one that stays, and whatever the two copies are like (tried). What is dropped because it is old goes in every form that
\* it has (tried).
GcDropsIndexes(p) ==
  /\ IsAt(p, "indexed")
  /\ LET gone  == (job[p].old \ job[p].new) \cap packs
         names == NamesIn(packs \ gone)
     IN /\ packs' = packs \ gone
        /\ files' = files \cup {File("pack", x, p) : x \in gone}
        /\ single' = single \ names
        /\ broken' = {x \in broken : x.of \notin names /\ (job[p].drops = "old" => x.of \notin w.unreached \ Held)}
  /\ job' = [job EXCEPT ![p].at = "dropping"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, temps, reflocks, events, others, ghosts>>

GcDropsPacks(p) ==
  /\ IsAt(p, "dropping")
  /\ LET gone == job[p].old \ job[p].new
     IN /\ packs' = packs \ gone
        /\ files' = {x \in files : ~(x.what = "pack" /\ x.of \in gone)}
  /\ job' = [job EXCEPT ![p].at = IF job[p].drops = "all" THEN "prune now" ELSE "deleted"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, single, broken, temps, reflocks, events, others, ghosts>>

\* With `--prune=now` a `git prune` follows. It finds out what is reachable, and then deletes every other single object, one
\* after the other. Of what somebody writes meanwhile it can take some and leave the rest, also when a ref names it by now.
\* (Tried with both Gits: a `git fetch` beside it, and the ref that moved afterwards named what was gone in 6 of 13 rounds
\* each.) What is older than two weeks is in packs here, so a `gc` that drops only that has no such step.
GcLooks(p) ==
  /\ IsAt(p, "prune now")
  /\ job' = [job EXCEPT ![p] = [@ EXCEPT !.at = "pruning", !.found = single \ Held,
                                          !.old = {single \cup Held}, !.new = {}]]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, store, rest, events, others, ghosts>>

GcPrunes(p) ==
  /\ IsAt(p, "pruning")
  /\ \E lost \in SUBSET (single \ UNION job[p].old) : single' = single \ (job[p].found \cup lost)
  /\ broken' = {x \in broken : x.of \in UNION job[p].old}
  /\ job' = [job EXCEPT ![p].at = "deleted"]
  /\ UNCHANGED <<pc, plan, reader, run, said, locks, refs, packs, rest, events, others, ghosts>>

\* At last a `git gc` deletes every index that has no pack of its name beside it, also under a temporary name: so that of
\* another `gc` that has named its pack and not yet its index (tried with both Gits). The other one then fails. And it deletes
\* what is at `gc.pid`.
GcEnds(p) ==
  /\ IsAt(p, "deleted")
  /\ files' = {x \in Not(files, p) : x.what # "gc.pid" /\ ~(x.what = "unfinished" /\ x.by \in Programs /\ IsAt(x.by, "named"))}
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ Return(p, CASE p = "person"  -> "over"
                   [] IsAlone(p)    -> IF job[p].drops = "nothing" THEN "look" ELSE "ask store"
                   [] p = "repair"  -> "last look"
                   [] p = "drain"   -> "free"
                   [] OTHER         -> "ask store")
  /\ GitLetsGo(p)
  /\ UNCHANGED <<plan, reader, run, said, copy, sign, store, temps, reflocks, events, others, ghosts>>

\* Beside damage a `git gc` stops, and each time in the same way (tried with both Gits; some of it is so with one of them only).
\* `LacksOne`: an object that it has to put into a pack has no whole copy. Where that is a blob, an unfinished pack stays there,
\* which can be nearly as large as the store. (Here one stays each time.) `IsBeside`: there is a file that is no object, for
\* Git 2.56. One that drops what is old stops before it changes anything, whatever that file is a copy of. The `git prune` of a
\* `--prune=now` stops when nothing reaches it: the packs are done then, and every single object is still there. One that drops
\* nothing goes on.
LacksOne(p) == /\ IsAt(p, "list")
               /\ \/ ~(Held \subseteq There)
                  \/ job[p].drops # "all" /\ \E x \in broken : ~IsNothing(x) /\ x.of \notin There
IsBeside(p) == \E x \in broken : /\ IsNothing(x)
                                 /\ \/ IsAt(p, "list") /\ job[p].drops = "old"
                                    \/ IsAt(p, "prune now") /\ x.of \notin Held
\* Or somebody removed what it had under a temporary name. It cannot give it its name, and stops there. (For the one in `Probes`
\* that is an answer too: it had the `gc.pid`, so no other one is at work.) What a `gc` of its own that stopped has left,
\* `repair` removes before it answers, when it has the lock (proposed for D96, point 7).
GcFails(p) ==
  /\ \/ (IsAt(p, "written") \/ IsAt(p, "named")) /\ ~IsUnfinished(p)
     \/ LacksOne(p) \/ IsBeside(p)
  /\ files' = Left({x \in files : x.what # "gc.pid"}, p) \cup
       (IF LacksOne(p) /\ ~(p = "repair" /\ IsAlive(p) /\ IsSure(p)) THEN {File("unfinished", {}, Gone)} ELSE {})
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ IF IsAlone(p) /\ job[p].drops = "nothing" THEN Goto(p, "look") /\ UNCHANGED <<run, said>>
     ELSE IF IsAlive(p) /\ p # "person" THEN Fail(p) ELSE Return(p, "over") /\ UNCHANGED <<run, said>>
  /\ GitLetsGo(p)
  /\ UNCHANGED <<plan, reader, copy, sign, store, temps, reflocks, events, others, ghosts>>

-----------------------------------------------------------------------------
\* The removal here of a purge (5.6), as far as it is about the store. `Announce.tla` has the state files and the events, and
\* `purge/Purge.tla` the remotes. With locks it is one hold of `lock`: the file, what killed writers left, the tombstone, the
\* ref, `git gc --prune=now`, the question to the store. "Without locks only `repair --nothing-running` takes `here` out,
\* whatever the store answers" (D94, point 1). An `import` that had read the ledger before the tombstone can still bring the
\* objects of the session after the question was asked, and nobody sees such an `import`; with the person's word there is
\* none.

\* "Write `purging/<session id>` with [...] the mark that the removal here is not finished (`here`)", and then the tombstone.
Marks ==
  /\ pc["purge"] = "mark" /\ Runs("purge")
  /\ here' = TRUE
  /\ Goto("purge", "look")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, keys, kills, ghosts>>

\* `repair --nothing-running` without locks "makes sure that no `git gc` is at work, because one goes on when its command is
\* killed" (5.1, step 2), before it removes anything or gives a pack its index. Its sign is `gc.pid`, and not the lock file of
\* the ledger: the `git gc` of a killed drain leaves no such file. "A `gc.pid.lock` goes on the person's word", and when there
\* is a `gc.pid` it runs a `git gc` that drops nothing. "Git takes over the file of a process that has ended and refuses
\* beside one that lives". So when there is no `gc.pid` afterwards, no `gc` is at work, however that one ended (tried with
\* both Gits), and otherwise the command ends and has removed nothing of the store.
Probes ==
  /\ pc["repair"] = "probe" /\ Runs("repair") /\ ~MustProbe
  /\ LET its == {x \in files : x.what = "gc.pid.lock"}
     IN IF its # {} THEN files' = files \ its /\ UNCHANGED <<pc, run, said>>
        ELSE /\ IF \E x \in files : x.what = "gc.pid" /\ ~x.old THEN Fail("repair")
                ELSE Goto("repair", "look") /\ UNCHANGED <<run, said>>
             /\ UNCHANGED files
  /\ UNCHANGED <<plan, job, reader, locks, store, temps, reflocks, events, others, ghosts>>

\* "Delete the local session ref". Here the transaction names the ledger too (`dev` does it for every one), so Git refuses it
\* while a lock file is there. It has one ref to change and is one step. `repair` goes on to its lock file when there is
\* something that its `git gc` could pack or take away, and gives the word back otherwise. It asks the store for that, whether
\* a file has `here` or not (5.1, step 5): what `transcript --fetch` has refused can lie in a pack, and nothing else says that
\* it is there.
Forgets(p) ==
  /\ pc[p] = "forget" /\ Runs(p)
  /\ IF here /\ refs.other # {} /\ (\E x \in reflocks : x.ref \in {"ledger", "packed-refs"})
       THEN Fail(p) /\ UNCHANGED refs
       ELSE /\ refs' = IF here THEN [refs EXCEPT !.other = {}] ELSE refs
            /\ UNCHANGED said
            /\ IF p = "purge" THEN Goto(p, IF w.locks THEN "pack" ELSE "free") /\ UNCHANGED run
               ELSE IF here \/ HasWork \/ HasUnreached THEN Goto(p, "own lock") /\ UNCHANGED run
               ELSE Goto(p, "free") /\ run' = [run EXCEPT !.word = "was"]
  /\ UNCHANGED <<plan, job, reader, locks, single, packs, broken, rest, events, others, ghosts>>

\* "It makes `refs/register/ledger.lock`". From here on Git refuses every transaction that names the ledger, so others may come.
MakesItsLock ==
  /\ pc["repair"] = "own lock" /\ Runs("repair")
  /\ IF \E x \in reflocks : x.ref = "ledger"
       THEN Fail("repair") /\ UNCHANGED reflocks
       ELSE /\ reflocks' = reflocks \cup {[ref |-> "ledger", by |-> "repair"]}
            /\ run' = [run EXCEPT !.word = "was"]
            /\ Goto("repair", "pack") /\ UNCHANGED said
  /\ UNCHANGED <<plan, job, reader, locks, store, temps, files, events, others, ghosts>>

\* The store "has no object that no ref of gitregister reaches", no pack is left "whose index could not be made", and nothing
\* that "a killed Git left under a temporary name" (5.6): the unfinished file of a person's `git gc` which was killed while
\* the removal was at work can have all of the session, and Git shows no object of it. A temporary ref is one of
\* gitregister's, so what a killed writer left under one counts as reached: that is why leftovers go first (`Look`). `repair`
\* asks while its lock file is still there (5.1, step 5): after that an `import` can come, and what it has written, and no ref
\* reaches yet, would keep `here` for nothing. `transcript --fetch` asks when it has removed what it refuses, and says what it
\* got to know.
IsClean == ~HasUnreached /\ \A x \in files : x.what \notin {"pack", "unfinished"}
AsksStore(p) ==
  /\ pc[p] = "ask store" /\ Runs(p)
  /\ here' = (here /\ (HasRefused(p) \/ ~IsClean))
  /\ said' = IF HasRefused(p) THEN [said EXCEPT ![p] = IF IsClean THEN "refused" ELSE "something remains"] ELSE said
  /\ run' = IF p = "repair" THEN [run EXCEPT !.bad = @ \/ ~IsClean] ELSE run
  /\ Goto(p, IF p = "repair" THEN "unlock" ELSE "free")
  /\ UNCHANGED <<plan, job, reader, locks, store, rest, events, guarded, keys, kills, ghosts>>

\* It "takes its lock file away, also when that gc failed" (5.1, step 5): then `Release` does it.
TakesItsLockAway ==
  /\ pc["repair"] = "unlock" /\ Runs("repair")
  /\ reflocks' = Not(reflocks, "repair")
  /\ Goto("repair", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, temps, files, events, others, ghosts>>

-----------------------------------------------------------------------------
\* `sync` as far as the store sees it: it fetches the remote's ledger and merges it, with the lock from the fetch to the end
\* of the merge (5.5: "held while a fetch writes and while a merge is written, never during the first look or a push").

\* Without locks it looks "for a lock file of Git under `refs/register/` before every `git fetch` into the store" (5.5; D94,
\* point 4), "as a writer does before `fast-import`".
StartFetch(p) ==
  /\ pc[p] = "fetch" /\ Runs(p)
  /\ IF ~w.locks /\ reflocks # {}
       THEN Fail(p) /\ UNCHANGED <<job, files, broken>>
       ELSE /\ job' = [job EXCEPT ![p] = Job("fetch", "", {})]
            /\ files' = files \cup {File("unfinished", {}, p)}
            \* It has not looked for leftovers yet. With the lock nobody else makes or takes such a file, so this is one step.
            /\ broken' = IF w.locks THEN {x \in broken : ~IsEmpty(x)} ELSE broken
            /\ Goto(p, "fetching") /\ UNCHANGED <<run, said>>
  /\ reader' = reader \ {p}
  /\ UNCHANGED <<plan, locks, refs, single, packs, temps, reflocks, events, others, ghosts>>

\* "The objects go to the store and no ref is written." Of an `index-pack` that goes on alone nobody hears, and the `.keep` of
\* its pack stays, because the `git fetch` that would have removed it is gone. What `transcript --fetch` has brought and the
\* checks refuse it removes at once with locks, as a purge does. Without them it says that it stays, and ends (5.5).
\* `index-pack` compares each object with the copy that the store has. Where that one is damaged, and no pack has it whole, it
\* stops, and leaves its unfinished pack (tried with both Gits).
Brings(p) == IF p = "sync" THEN OfLedger(OfRemote) ELSE OfOther
FetchEnds(p) ==
  /\ job[p].does \in {"fetch", "index"}
  /\ LET stops == \E x \in broken : x.of \in Brings(p) \ There
     IN IF Mine(files, p) # {} /\ ~stops
       THEN /\ IF job[p].does = "index" THEN packs' = packs \cup {Brings(p) \cup {Keep}} /\ UNCHANGED single
                                         ELSE single' = single \cup (Brings(p) \ There) /\ UNCHANGED packs
            /\ files' = Not(files, p)
            /\ IF job[p].does = "index" \/ ~IsAlive(p) THEN UNCHANGED <<pc, said>>
               ELSE IF ~(Fetches(p) /\ w.refused) THEN Goto(p, IF p = "sync" THEN "read" ELSE "move") /\ UNCHANGED said
               ELSE IF w.locks THEN Goto(p, "look") /\ UNCHANGED said
               ELSE Goto(p, "free") /\ said' = [said EXCEPT ![p] = "something remains"]
            /\ UNCHANGED run
       ELSE \* Git fails, there or because its unfinished pack was removed.
            /\ IF job[p].does = "fetch" /\ IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
            /\ files' = Left(files, p) /\ UNCHANGED <<single, packs>>
  /\ job' = [job EXCEPT ![p] = NoJob]
  /\ plan' = [plan EXCEPT ![p] = IF ~IsAlive(p) THEN NoPlan ELSE IF Fetches(p) /\ w.refused THEN [@ EXCEPT !.adds = {}] ELSE @]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, copy, sign, refs, broken, temps, reflocks, events, others, ghosts>>

\* A person has said that nothing else is at work, and `repair` has not made its lock file yet. Nobody else types a command
\* then.
WordHolds == IsAlive("repair") /\ run.word = "yes"

\* A program that comes when the world has gone on for a while. A hook comes at any time.
Comes ==
  /\ \E p \in w.later :
       /\ pc[p] = "off" /\ (p # "hook" => ~WordHolds)
       /\ Goto(p, IF p = "hook" THEN "begin" ELSE "ask")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

\* "The next `purge` of the session, every `sync` and every `fetch` do the removal here again before anything else" (5.6). Where
\* Git has refused a pack beside a damaged copy, the removal "says `repair`" (D96, point 6), and that comes first: no other
\* command gives that pack its index.
IsRefused(x) == x.what = "pack" /\ ~GetsNoIndex(x) /\ ~GetsIndex("purge", x, broken)
PurgeAgain ==
  /\ "purge" \in w.cast /\ pc["purge"] \in {"over", "dead"} /\ job["purge"] = NoJob
  /\ here /\ ~WordHolds /\ \A x \in files : ~IsRefused(x)
  /\ Goto("purge", "ask")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

\* "The next `sync`, `fetch` or `transcript --fetch` with that remote, or the next `repair`, ends it before anything else, each
\* time that a run starts" (4.3). A person types it, or a push starts it where `register.<remote>.auto` is true. Not while a
\* person's `repair --nothing-running` is at work. And where a lock file of a killed Git is in the way without locks, `repair`
\* comes first: a write that meets one "fails with a message that names that command" (5.1).
SyncAgain ==
  /\ "sync" \in w.cast /\ pc["sync"] \in {"over", "dead"} /\ job["sync"] = NoJob
  /\ ~IsMerged
  /\ ~WordHolds /\ (w.locks \/ reflocks = {})
  /\ said' = [said EXCEPT !["sync"] = ""]
  /\ Goto("sync", "ask")
  /\ UNCHANGED <<plan, job, reader, run, locks, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
\* The hooks in the configuration (5.9, way 2): "`init` sets the command before the event, and `uninstall` removes each
\* hook's section in one step. For the same reason `init` and `uninstall` change the hooks while they hold `lock`".

SetCommand ==
  /\ pc["init"] = "set command"
  /\ keys' = keys \cup {"command"} /\ Goto("init", "set event")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, here, kills, ghosts>>

SetEvent ==
  /\ pc["init"] = "set event"
  /\ keys' = keys \cup {"event"} /\ Goto("init", "read back")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, here, kills, ghosts>>

\* "`init` reads its section back after its last write" (D76): without locks an `uninstall` can have come between its two
\* writes.
ReadBack ==
  /\ pc["init"] = "read back"
  /\ Goto("init", IF "event" \in keys /\ "command" \notin keys THEN "set again" ELSE "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, others, ghosts>>

SetAgain ==
  /\ pc["init"] = "set again"
  /\ keys' = keys \cup {"command"} /\ Goto("init", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, here, kills, ghosts>>

Unset ==
  /\ pc["uninstall"] = "unset"
  /\ keys' = {} /\ Goto("uninstall", "free")
  /\ UNCHANGED <<plan, job, reader, run, said, locks, store, rest, events, guarded, here, kills, ghosts>>

-----------------------------------------------------------------------------
\* What can go wrong. A program is killed, or the Git that it started, or both, between any two steps.

\* The program alone. Its Git lives on, and with it the lock. Where there are no locks nobody sees that a `git gc` of `repair`
\* is still at work, and the next `repair` can come: that `gc` is "stray" then. A lock file of the ledger that `repair` made
\* stays.
KillProgram(p) ==
  /\ IsAlive(p) /\ p # "person" /\ pc[p] # "begin"
  /\ pc[p] = "ask" => sign = p \/ (p = "repair" /\ run.part \notin {0, 1})  \* before that it is as if it had never run
  /\ Goto(p, "dead")
  /\ reader' = reader \ {p}
  /\ lock' = IF lock = p /\ ~IsLent(p) /\ ~copy THEN Nobody ELSE lock
  /\ sign' = IF sign = p THEN Nobody ELSE sign
  /\ IF p = "repair" /\ ~w.locks /\ job[p].does = "gc"
       THEN /\ job["stray"] = NoJob
            /\ job' = [job EXCEPT !["stray"] = job[p], ![p] = NoJob]
            /\ files' = Not(files, p) \cup {[x EXCEPT !.by = "stray"] : x \in Mine(files, p)}
            /\ reflocks' = Left(reflocks, p)
            /\ plan' = [plan EXCEPT ![p] = NoPlan] /\ UNCHANGED temps
     ELSE IF IsAtWork(p) THEN UNCHANGED <<temps, plan, job, files, reflocks>>
     ELSE /\ temps' = Left(temps, p) /\ plan' = [plan EXCEPT ![p] = NoPlan]
          /\ reflocks' = Left(reflocks, p) /\ UNCHANGED <<job, files>>
  /\ UNCHANGED <<run, said, copy, store, events, guarded, keys, here, ghosts>>

\* The Git alone. What it had there stays. Its program sees that it failed, if there still is one.
KillGit(p) ==
  /\ IsAtWork(p) /\ job[p].does # "index"
  /\ temps' = Left(temps, p)
  /\ reflocks' = IF IsAlone(p) /\ job[p].does = "gc" THEN reflocks ELSE Left(reflocks, p)      \* the lock file is of `repair`
  \* A `git fetch` starts an `index-pack`, which has all of its input at the end, and does not have the lock.
  /\ \/ job' = [job EXCEPT ![p] = NoJob] /\ files' = Left(files, p)
     \/ job[p].does = "fetch" /\ job' = [job EXCEPT ![p] = Job("index", "", {})] /\ UNCHANGED files
  /\ IF p = "person" THEN Goto(p, "dead") /\ UNCHANGED <<run, said>>
     ELSE IF IsAlive(p) THEN Fail(p) ELSE UNCHANGED <<pc, run, said>>
  /\ plan' = [plan EXCEPT ![p] = NoPlan]
  /\ GitLetsGo(p)
  /\ UNCHANGED <<reader, copy, sign, store, events, guarded, keys, here, ghosts>>

Kill ==
  /\ kills > 0 /\ kills' = kills - 1
  /\ \E p \in Cast : KillProgram(p) \/ KillGit(p)

\* An hour passes, and the 12 hours after which Git distrusts a `gc.pid`. What a dead program left gets old, whatever others do
\* meanwhile. On a machine that slept (`w.slept`) what a writer at work has gets old too. Only what has an age that somebody
\* asks for is counted: with locks that is `gc.pid` alone (Git asks, and `AGcCanBeAtWork`). Here it gets old only when its `gc`
\* has ended (header, "What no rule closes").
AnHourPasses ==
  LET oldFiles == {x \in files : ~x.old /\ IF x.what = "gc.pid" THEN x.by = Gone ELSE ~w.locks /\ (w.slept \/ x.by = Gone)}
      oldTemps == {x \in temps : ~x.old /\ ~w.locks /\ (w.slept \/ x.by = Gone)}
      Aged(S, old) == (S \ old) \cup {[x EXCEPT !.old = TRUE] : x \in old}
  IN /\ oldFiles \cup oldTemps # {}
     /\ files' = Aged(files, oldFiles) /\ temps' = Aged(temps, oldTemps)
     /\ UNCHANGED <<progs, locks, store, reflocks, events, others, ghosts>>

\* The person runs `repair` again for as long as something is left that it can put in order (in some worlds at any time,
\* because nobody sees whether something is left), and with `--nothing-running` or not. Without locks, for a strange temporary
\* ref, for a pack that gets no index and for a `gc.pid.lock` only that helps, as `repair` says itself. "With that option the
\* person says that no other gitregister or Git command is at work", and that is true as far as the person can see
\* (`IsUnseen`).
RepairAgain ==
  LET strange == \E x \in temps : x.by = Newer
      needed  == ~w.locks \/ strange \/ \E x \in files : OnlyTheWordRemoves(x)
  IN /\ "repair" \in w.cast /\ pc["repair"] \in {"over", "dead"} /\ job["repair"] = NoJob
     /\ ~IsMended \/ aside # {} \/ strange \/ (here /\ ~w.locks) \/ "repair" \in w.later
     /\ \E word \in {TRUE, needed} :
          /\ word => \A p \in Cast : ~IsAlive(p) /\ (IsAtWork(p) => IsUnseen(p))
          /\ run' = [part |-> IF word /\ ~w.locks THEN 0 ELSE 1, word |-> IF word THEN "yes" ELSE "no", bad |-> FALSE,
                     unread |-> FALSE]
     /\ said' = [said EXCEPT !["repair"] = ""]
     /\ Goto("repair", "ask")
     /\ UNCHANGED <<plan, job, reader, locks, store, rest, events, others, ghosts>>

-----------------------------------------------------------------------------
ProgramStep(p) ==
  \/ Ask(p) \/ GiveSign(p) \/ Release(p)
  \/ Read(p) \/ Look(p) \/ Remove(p) \/ StartImport(p) \/ StartMove(p) \/ WriteState(p) \/ Settle(p)
  \/ WriteKeys(p) \/ AsksFiles(p) \/ ClearsFiles(p) \/ StartGc(p) \/ SkipGc(p) \/ StartFetch(p)
  \/ p = "drain" /\ GiveIndexes
  \/ p = "repair" /\ (PutBack \/ LookLast \/ Probes \/ MakesItsLock \/ TakesItsLockAway)
  \/ p = "purge" /\ Marks
  \/ Forgets(p) \/ AsksStore(p)
  \/ p = "init" /\ (SetCommand \/ SetEvent \/ ReadBack \/ SetAgain)
  \/ p = "uninstall" /\ Unset

GitStep(p) ==
  \/ ImportWrites(p) \/ ImportEnds(p) \/ MoveRef(p) \/ MoveEnds(p) \/ FetchEnds(p)
  \/ GcTakesPid(p) \/ GcPacksRef(p) \/ GcPrunesRef(p) \/ GcWrites(p) \/ GcNamesPacks(p) \/ GcNamesIndexes(p)
  \/ GcDropsIndexes(p) \/ GcDropsPacks(p) \/ GcLooks(p) \/ GcPrunes(p) \/ GcEnds(p) \/ GcFails(p)

IsOver == \A p \in Cast : ~Runs(p) /\ ~IsAtWork(p)
Finished == IsOver /\ lock = Nobody /\ UNCHANGED vars

Next ==
  /\ w' = w
  /\ \/ HookStep
     \/ \E p \in Cast : ProgramStep(p) \/ GitStep(p) \/ GiveUp(p)
     \/ CopyGoes \/ Kill \/ AnHourPasses \/ RepairAgain \/ SyncAgain \/ PurgeAgain \/ PersonComes \/ Comes
     \/ Finished

\* A program that runs goes on; a Git ends (nothing in the product makes sure of that: see the header); a child that is being
\* started gets to its exec; time passes; a person runs `repair` while something is left, and with locks somebody runs a purge
\* again that said that it is not finished. Nobody has to run `sync` again.
Fairness ==
  /\ WF_vars(HookStep /\ w' = w)
  /\ \A p \in Programs : /\ WF_vars(p \in w.cast /\ (ProgramStep(p) \/ GiveUp(p)) /\ w' = w)
                         /\ WF_vars(p \in Cast /\ GitStep(p) /\ w' = w)
  /\ WF_vars(CopyGoes /\ w' = w) /\ WF_vars(AnHourPasses /\ w' = w)
  /\ SF_vars(RepairAgain /\ w' = w) /\ WF_vars(PurgeAgain /\ w.locks /\ w' = w)

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
\* The promises.

Steps == {"off", "begin", "queued", "ask", "put back", "read", "look", "remove", "keys", "make", "making", "move", "moving",
          "state", "settle", "pack", "files", "clear", "pack now", "packing", "last look", "fetch", "fetching", "mark",
          "forget", "ask store", "probe", "own lock", "unlock", "set command", "set event", "read back", "set again",
          "unset", "free", "over", "dead"}

TypeOK ==
  /\ pc \in [Programs -> Steps]
  /\ \A p \in Programs : job[p].does \in {"none", "import", "move", "gc", "fetch", "index"}
                         /\ job[p].drops \in {"nothing", "old", "all"} /\ job[p].form \in {"all", "usual", "big", "auto"}
  /\ reader \subseteq Programs
  /\ run.part \in 0..3 /\ run.word \in {"no", "yes", "was"} /\ run.bad \in BOOLEAN
  /\ run.unread \in BOOLEAN
  /\ here \in BOOLEAN /\ refs.other \subseteq OfOther
  /\ \A p \in Programs : said[p] \in {"", "written", "refused", "failed", "busy", "in order", "something remains"}
  /\ lock \in Programs \cup {Nobody} /\ copy \in BOOLEAN /\ sign \in Programs \cup {Nobody}
  /\ \A x \in files : x.what \in Kinds
  /\ \A x \in broken : x.is \in {"empty", "nothing", "cut"}
  /\ \A x \in temps \cup files : x.by \in Programs \cup {Gone, Newer} /\ x.old \in BOOLEAN
  /\ \A x \in reflocks : x.by \in Programs \cup {Gone} /\ x.ref \in {"ledger", "session", "remote", "other", "packed-refs"}
  /\ queue \subseteq {"e", "a"} /\ aside \subseteq {"a"} /\ captured \subseteq WithSnapshot
  /\ guarded \in BOOLEAN /\ keys \subseteq {"command", "event"} /\ kills \in 0..2

\* 1. A ref of gitregister, a temporary one too, never names what is not there, and all commits before it are there.
RefsNameWhatIsThere ==
  w.lost \/ (/\ OfLedger(refs.ledger) \subseteq There /\ OfLedger(refs.remote) \subseteq There
             /\ OfSession(refs.session) \subseteq There /\ refs.other \subseteq There
             /\ \A t \in temps : t.names \subseteq There)

\* 5. In a store whose pack has lost its index (`w.lost`) the refs name what no Git can read. The pack still has it, and "the
\* pack can then be the one that holds the ledger" (D90): nobody deletes it. This is about every ref of the store and its
\* `HEAD`: one that is not gitregister's "is somebody's work, and the product loses nobody's" (D96, point 3). Of two copies, one
\* of them damaged, the whole one is never the one that goes.
WhatIsNeededIsNeverDeleted == Held \ w.nowhere \subseteq There \cup UNION {x.of : x \in {y \in files : y.what = "pack"}}

\* 5. A damaged file with something in it stays as long as a ref needs its object and there is no whole copy: it is all that is
\* left, and to take it away is for a person, as with a pack that a ref needs (D90; proposed for D96, point 7).
TheLastTraceStays == \A x \in w.broken : x.is # "empty" /\ x.of \in Held \cap w.nowhere => x \in broken

\* 1. "Only gitregister moves `refs/register/ledger` in the store, and only forwards" (4.2). So no commit of it is lost, and
\* of two writers that extend the same commit one does not get through.
TheLedgerOnlyMovesForwards == [][IsIn(refs.ledger, refs'.ledger)]_vars

\* 5.5, step 4: a merge that was killed with the local ledger moved and the copy not "left records whose remote the store did
\* not know, so that a purge found no remote to go to" (D70).
TheRemoteOfARecordIsKnown == \A x \in OfRemote.recs : x \in refs.ledger.recs => x \in refs.remote.recs

\* 2. What a command reported as written is there, whatever happens to anybody afterwards.
ReportedIsThere ==
  /\ said["import"] = "written" => IF w.same THEN refs.other # {} \/ "t" \in refs.ledger.recs ELSE IsRecorded("i")
  /\ said["link"] = "written" /\ ~w.endless => IsRecorded("l")
  /\ said["sync"] = "written" => IsIn(OfRemote, refs.ledger) /\ refs.remote = OfRemote

WhoGaveUpWroteNothing ==
  /\ said["import"] = "busy" => ~IsRecorded("i")
  /\ said["link"] = "busy" => ~IsRecorded("l")

\* 2. With the lock a command does not fail for something that a killed writer or a power cut left there, but where a file with
\* something in it is damaged. (A Git of a person in the store can take an unfinished file from it.)
ACommandFailsForAReason ==
  w.locks /\ (\E p \in Commands : said[p] = "failed") =>
    kills # w.kills \/ "person" \in w.cast \/ \E x \in w.broken : ~IsEmpty(x)

\* 3. A hook's next step is there to be taken in every state of the world (REQ-CAPTURE-008, REQ-NFR-004).
AHookNeverWaits == pc["hook"] \in {"begin", "queued"} => ENABLED HookStep

\* 3. An event waits, or is set aside, or what it asked for is in the store, both halves of it.
QueuedIsNeverLost == \A x \in noted : x \in queue \cup aside \/ IsRecorded(x)

\* 4. "Whoever holds `lock` therefore knows that no earlier writer that gitregister started is still at work, with one
\* exception" (5.1): that `index-pack`, which makes objects that no ref names. So the lock was never taken from one that is
\* alive.
HasTheStore(p) == w.locks /\ IsAlive(p) /\ pc[p] \notin {"begin", "queued", "ask"} /\ p \notin {"hook", "person"}
TheHolderIsAlone ==
  \A p \in w.cast : HasTheStore(p) =>
    /\ lock = p
    /\ \A q \in w.cast \ {p} : ~HasTheStore(q) /\ (IsAtWork(q) => q = "person" \/ job[q].does = "index")

\* 7.1: "a write never runs beside the host's own reader".
NoReaderBesideItsWriter == \A p \in reader : ~IsAtWork(p)

\* 5. With locks, nothing that a program or a Git of gitregister is using is ever removed by another, and of a Git of the person
\* only what has a temporary name: that Git then fails. Without locks a writer that is older than an hour can lose what has a
\* name of its own, and then it fails; what has a fixed name it never loses (D35).
OnlyLeftoversAreRemoved ==
  \A x \in robbed : IF x.from = "person" THEN x.what = "unfinished"
                                         ELSE ~w.locks /\ x.what \in {"unfinished", "temporary ref"}

\* 5. "No writer removes it [...] and `repair --nothing-running` removes it".
AStrangeRefStaysWithoutTheWord == [][{t \in temps : t.by = Newer} = {t \in temps' : t.by = Newer} \/ HasWord("repair")]_vars

\* 5. A pack without its index "is never removed by a writer": it gets its index, or stays, or a `gc` that makes the same pack
\* again names it anew. An older Git that a person starts can delete it. "Only `repair --nothing-running` removes" one that
\* gets no index.
APackWithoutItsIndexStays ==
  [][\A x \in files : x.what = "pack" /\ x.by \in {Gone, "person"} =>
       \/ x.of \in packs' \/ \E y \in files' : y.what = "pack" /\ y.of = x.of
       \/ run.word # "no" \/ job'["person"] # job["person"]]_vars

\* 5. "A `gc` which was killed between its two names is healed without a person" (5.1): when a drain is about to pack and no
\* other Git is at work, nothing keeps it from it but what only the word of a person removes, and for 12 hours the `gc.pid` of a
\* `gc` that was killed and left such a pack (`AGcCanBeAtWork`). And where all that the refs need has a whole copy, no file that
\* is no object stops the `gc` that it has begun: it would stop there each time that the store is due (D96, point 9).
ADrainCanPack ==
  /\ /\ pc["drain"] = "pack" /\ \A q \in Cast \ {"drain"} : ~IsAtWork(q)
     /\ \A x \in files : ~OnlyTheWordRemoves(x) /\ (x.what = "pack" => GetsIndex("drain", x, broken))
     /\ MayPack \/ ~AGcCanBeAtWork
     => ENABLED (GiveIndexes \/ AsksFiles("drain") \/ (StartGc("drain") /\ job' # job))
  /\ IsAt("drain", "list") /\ Held \subseteq There => ~IsBeside("drain")

\* 2. Objects, then refs, then state (5.1): so a state file never says more than the store has.
TheStateSaysNoMoreThanTheStore == \A x \in captured : IsRecorded(x)

\* 5. When `repair` answers that all is in order, it is. Where a person can have a Git at work in the store, that is said of the
\* moment of the look only, and not claimed here (`Release`).
RepairSaysInOrderOnlyWhenItIs == ~mistaken

\* 5. And one `repair` is enough. When nobody else is at work, nobody is killed meanwhile, and every object that a ref needs has
\* a whole copy somewhere, all is in order after its first run, whatever other copies there are (proposed for D96, point 7).
\* Beside a ref that it cannot read it would say to delete that ref and to import the session again, and that loses what the
\* store has whole.
IsUndisturbed == w.cast = {"repair"} /\ w.unseen = "" /\ kills = w.kills
OneRepairIsEnough ==
  IsUndisturbed /\ ~here /\ ~w.full /\ Reached \cap w.nowhere = {} /\ said["repair"] # "" => said["repair"] = "in order"
\* 5. And whatever it says, nothing is left of a `git gc` that stopped (proposed for D96, point 7).
RepairLeavesNothingUnfinished == IsUndisturbed /\ w.locks /\ said["repair"] # "" => \A x \in files : x.what # "unfinished"

\* 5. A `repair` of a store that is in order and packed changes nothing in it and starts no Git that writes. So the second of
\* two runs with nobody else at work writes nothing. (Its second part is a drain, for the events that wait. Where others can be
\* at work, it can have planned to complete what one of them has completed since. The old values stop that write, so it is not
\* counted here: `PlanHolds`. And `repair --nothing-running` without locks takes every `.keep` file away.)
IsQuietAround(p) == \A q \in Cast \ {p} : ~IsAtWork(q)
PlanHolds(p) == plan[p].ledger = refs.ledger /\ plan[p].session = refs.session /\ plan[p].remote = refs.remote
RepairOfAnOrderedStoreWritesNothing ==
  [][(/\ pc'["repair"] # pc["repair"] /\ ~IsAtWork("repair") /\ run.part # 2 /\ aside = {}
      /\ IsMended /\ IsPacked /\ ~here /\ IsQuietAround("repair") /\ Mine(reflocks, "repair") = {}
      /\ (run.part = 0 => ~HasUnreached /\ Kept = {})
      /\ (pc["repair"] \in {"make", "move"} => PlanHolds("repair")))
     => UNCHANGED <<store, rest, guarded, events, job>>]_vars

\* 5. "Never an entry without its snapshot, which nobody can make from an entry": the half that a crash leaves is the one that
\* can be completed from the store. When a session is captured again, its older entry is the current one until the ledger has
\* the new one, and the snapshot of that is no longer in the tree. The new one is there, which continues it and names it.
AnEntryHasItsSnapshot ==
  /\ (refs.ledger.recs \cap WithSnapshot) \subseteq refs.session \cup Replaced(refs.session)
  /\ "p" \in refs.ledger.recs /\ "t" \notin refs.ledger.recs => refs.other # {} \/ w.fetches

\* 5.6: `here` leaves the file only when the removal here is finished, and then nothing of the purged session is in this store,
\* also not in a pack without its index, in an unfinished one or under the temporary ref of a killed writer.
IsNowhere == OfOther \cap (Listed \cup UNION {x.of : x \in files} \cup UNION {t.names : t \in temps}) = {}
FinishedHereIsGone == "t" \in refs.ledger.recs /\ ~here => IsNowhere

\* 5.5: a tree that `transcript --fetch` refuses "gets no ref, its objects are removed from the store before the command ends".
\* With locks nothing of it is there when the command says "refused", and it says anything else only when a kill or the Git of a
\* person got in its way. Without locks the command says that something remains, and nothing does when `repair
\* --nothing-running` has said that all is in order.
WhatIsRefusedIsGone ==
  w.refused =>
    /\ said["import"] = "refused" \/ (said["repair"] = "in order" /\ run.word = "was") => IsNowhere
    /\ w.locks /\ said["import"] \in {"something remains", "failed"} => kills # w.kills \/ "person" \in w.cast

\* D89, point 3: "two run at once" when somebody removes `gc.pid`. (A person's one too.)
NoTwoGcAtOnce == \A p, q \in Programs : job[p].does = "gc" /\ job[q].does = "gc" => p = q

\* "Nobody removes `gc.pid`, `repair --nothing-running` neither" (D89, point 3). It goes with the end of a `git gc`, and Git
\* takes over that of one that has ended.
GcPidIsLeftToGit ==
  [][\A x \in files : x.what = "gc.pid" /\ (\A y \in files' : y.what # "gc.pid")
       => \E p \in Programs : job[p].does = "gc" /\ job'[p] # job[p]]_vars

\* 5.9: "An event key without its command key stops every commit". With locks there is never one.
NoEventKeyWithoutItsCommand == w.locks /\ "event" \in keys => "command" \in keys

\* 3. Needs only that the hook itself runs.
AHookEnds == pc["hook"] \in {"begin", "queued"} ~> pc["hook"] \in {"over", "dead"}

\* 4. Needs that every program that has the lock goes on or ends, and that every Git ends.
TheLockComesFree == lock # Nobody ~> lock = Nobody

\* 5.
RepairEnds == IsAlive("repair") ~> ~IsAlive("repair")

\* 5, 6. Need that somebody writes later or runs `repair`, and without locks that nothing else runs any more and a person
\* says so.
NothingTemporaryStays == (temps # {} /\ "repair" \in w.cast) ~> temps = {}
NoLeftoverStays       == (~IsMended /\ "repair" \in w.cast) ~> IsMended

\* 4.3: "a superset of every remote ledger it has seen, once that merge has ended". Needs what the two above need. A next `sync`
\* or `fetch` with that remote ends it too, but nobody has to run one.
TheLedgerCatchesUp == (~IsMerged /\ "repair" \in w.cast) ~> IsMerged

\* 5.9; M7-5, item 67. Without locks `init` puts such a key right, which an `uninstall` beside it has left. Needs that `init`
\* goes on: one that is killed before it has read its section back leaves the key until the next `init` or `uninstall`.
AnEventKeyIsNotLeftAlone == ("event" \in keys /\ "command" \notin keys) ~> ("event" \in keys => "command" \in keys)

\* 5.6. A purge that was begun is finished here. Needs that somebody runs it again or, without locks, `repair
\* --nothing-running`.
APurgeIsFinished == here ~> ~here

\* 4. Under drains without an end a waiting command gets the lock. Needs no more than that it goes on asking.
AWaitingCommandGetsItsTurn == (w.endless /\ sign = "link") ~> (lock = "link" \/ pc["link"] = "dead")
\* 4. A command that is stopped while it waits does not keep the drains away.
AStoppedCommandKeepsNobodyAway == (w.endless /\ w.stopped # {} /\ pc["drain"] = "ask") ~> lock = "drain"

-----------------------------------------------------------------------------
\* The worlds. What the fields say whose names do not. packed: one pack has all that the refs reach. unreached: one more pack,
\* with what no ref reaches. guarded: the store has the two keys. late: `PersonComes`. later: who comes in the middle
\* (`Comes`). alone: the first `repair` has the person's word. other, here: what the store has of the session that is purged,
\* and whether the file of the purge has its mark. same: the `import` records that very session. fetches: it is `transcript
\* --fetch`, and the clone knows the entry of the session and has not its content. refused: the checks refuse what it brings.
\* ahead: see `OfRemote`. full, lost: the damage that D90 is about. broken, rotten: the damaged copies of single objects and in
\* the pack (D96). kept: these last are in a pack of their own, and it has a `.keep`. half: the captures that have no entry
\* yet, because their writer was killed between its two transactions. nowhere: the objects that have no whole copy from the
\* beginning. loosens: every `git gc` leaves what nothing reaches as single objects, as Git 2.34 does. mine: what a ref names
\* that is not gitregister's, or `HEAD`. unseen: a `git gc` whose command was killed before is still at work, and what it
\* drops.

World(cast) == [cast |-> cast, locks |-> TRUE, slept |-> FALSE, kills |-> 0, older |-> {}, aside |-> {}, temps |-> {},
                files |-> {}, packed |-> TRUE, unreached |-> {}, guarded |-> TRUE, late |-> FALSE, copies |-> FALSE,
                signs |-> FALSE, endless |-> FALSE, stopped |-> {}, later |-> {}, alone |-> FALSE, other |-> {}, here |-> FALSE,
                same |-> FALSE, fetches |-> FALSE, refused |-> FALSE, ahead |-> FALSE, full |-> FALSE, lost |-> FALSE,
                half |-> {}, broken |-> {}, rotten |-> {}, kept |-> FALSE, nowhere |-> {}, loosens |-> FALSE, mine |-> {},
                unseen |-> ""]

Crashes   == [World({"hook", "drain", "import", "repair"}) EXCEPT !.kills = 1, !.copies = TRUE]
\* This store was made before the two keys were (D72).
SetAside  == [World({"import", "repair"}) EXCEPT !.kills = 1, !.copies = TRUE, !.aside = {"a"}, !.guarded = FALSE]
Sharing   == [World({"hook", "drain", "sync", "repair"}) EXCEPT !.kills = 1]
\* The session was captured before, and each capture here continues that one.
Again     == [World({"hook", "drain", "import", "repair"}) EXCEPT !.kills = 1, !.older = {"o"}]
\* The same `import` was killed more than two weeks ago. What it had written is in a pack, and nothing reaches it.
Before    == OfSession({"i"})
APersonsGc == [World({"import", "person", "repair"}) EXCEPT !.kills = 1, !.unreached = Before]
\* A `gc` of ours dropped that pack, and was killed when it had deleted the index and not yet the pack. `repair` or a drain
\* gives it an index again. (Of "e" in the second world: see `AnOldStore`.)
HalfGone(x) == [what |-> "pack", of |-> x \cup {Times}, by |-> Gone, old |-> TRUE]
RepairRevives == [World({"import", "person", "repair"}) EXCEPT !.unreached = Before, !.files = {HalfGone(Before)}]
DrainRevives == [World({"hook", "drain", "import", "person"}) EXCEPT !.unreached = OfSession({"e", "i"}),
                   !.files = {HalfGone(OfSession({"e", "i"}))}]
\* What a `gc` over the store of the beginning leaves when it is killed between the names of its pack and of the index.
HalfAPack == [what |-> "pack", of |-> OfLedger(First) \cup OfSession({}), by |-> Gone, old |-> TRUE]
\* An older version made this store, so it does not have the two keys, and a `gc` was killed in it. A person's one comes when a
\* drain is about to pack. That drain has recorded "e", so with the one session ref of the model this is what the same `import`
\* left there before.
AnOldStore == [World({"hook", "drain", "import", "person"}) EXCEPT !.kills = 1, !.guarded = FALSE, !.late = TRUE,
                 !.packed = FALSE, !.files = {HalfAPack}, !.unreached = OfSession({"e", "i"})]
NoLocks   == [World({"hook", "drain", "link"}) EXCEPT !.locks = FALSE, !.kills = 1]
\* What nobody but a person's word removes: a temporary ref with a strange name, and a pack that gets no index.
Strange   == [by |-> Newer, old |-> TRUE, names |-> {}]
Spoilt    == [what |-> "pack", of |-> {}, by |-> Gone, old |-> TRUE]
Strangers == [World({"hook", "drain", "repair"}) EXCEPT !.temps = {Strange}, !.files = {Spoilt}, !.packed = FALSE]
NoLocksRepair == [World({"import", "repair"}) EXCEPT !.locks = FALSE, !.slept = TRUE, !.kills = 1,
                    !.packed = FALSE, !.temps = {Strange}, !.files = {HalfAPack}, !.unreached = Before]
Keys      == [World({"init", "uninstall"}) EXCEPT !.kills = 1]
KeysNoLocks == [World({"init", "uninstall"}) EXCEPT !.locks = FALSE]
Turn      == [World({"drain", "link"}) EXCEPT !.kills = 1, !.signs = TRUE, !.endless = TRUE]
Stopped   == [World({"drain", "import"}) EXCEPT !.signs = TRUE, !.endless = TRUE, !.stopped = {"import"}]

SmallWorlds == {Crashes, SetAside, Sharing, Again, APersonsGc, RepairRevives, DrainRevives, AnOldStore, NoLocks, Strangers,
                Keys, Turn, Stopped}
\* For the promises over time, which cost TLC much more.
ADrain    == [World({"hook", "drain", "repair"}) EXCEPT !.kills = 1, !.copies = TRUE]
ASync     == [World({"sync", "repair"}) EXCEPT !.kills = 1, !.guarded = FALSE]
ASyncNoLocks == [World({"sync", "repair"}) EXCEPT !.locks = FALSE, !.kills = 1]
AGc       == [World({"person", "repair"}) EXCEPT !.kills = 1, !.unreached = Before, !.files = {HalfGone(Before)}]
SmallestWorlds == {ADrain, ASync, ASyncNoLocks, AGc, Strangers, KeysNoLocks, Turn, Stopped}

\* For the full gate: two kills, five programs, a person's `gc` beside a hook and its drain, and without locks more pairs, a
\* person's `gc` and a machine that slept.
LargeWorlds ==
  {[x EXCEPT !.kills = 2] : x \in {Crashes, Sharing, Again, APersonsGc, AnOldStore, NoLocksRepair}} \cup
  {[x EXCEPT !.kills = 1] : x \in {RepairRevives, DrainRevives}} \cup
  {Strangers, Keys, Turn, Stopped, [AnOldStore EXCEPT !.cast = @ \cup {"repair"}]} \cup
  {[World({"hook", "drain", "import", "repair"}) EXCEPT !.kills = 1, !.aside = {"a"}, !.guarded = FALSE],
   [World({"hook", "drain", "import", "link", "repair"}) EXCEPT !.kills = 1],
   [World({"hook", "drain", "person", "repair"}) EXCEPT !.kills = 1, !.unreached = OfSession({"e"})],
   [World({"hook", "drain", "person", "repair"}) EXCEPT !.kills = 1, !.unreached = OfSession({"e"}),
      !.files = {HalfGone(OfSession({"e"}))}],
   [APersonsGc EXCEPT !.locks = FALSE],
   [NoLocks EXCEPT !.slept = TRUE],
   [World({"hook", "drain", "repair"}) EXCEPT !.locks = FALSE, !.kills = 1, !.guarded = FALSE, !.packed = FALSE,
      !.files = {HalfAPack}]} \cup
  {[World(x) EXCEPT !.locks = FALSE, !.kills = 1] :
     x \in {{"hook", "drain", "import"}, {"import", "sync"}, {"sync", "repair"}}}

\* The removal here of a purge (5.6), what `transcript --fetch` refuses (5.5), and `repair --nothing-running` without locks
\* (5.1; D89, D90, D94).
Removal(cast) == [World(cast) EXCEPT !.kills = 1, !.other = OfOther]
\* A writer had written the session and was killed before its refs moved: its temporary ref reaches it. Or a `gc` had
\* dropped it, and was killed when the index was gone and the pack not; one that was killed earlier left an unfinished file.
WriterLeft(x) == [x EXCEPT !.other = {}, !.unreached = OfOther, !.temps = {[by |-> Gone, old |-> FALSE, names |-> OfOther]}]
GcLeft(x)     == [x EXCEPT !.other = {}, !.unreached = OfOther,
                           !.files = {HalfGone(OfOther), File("unfinished", OfOther, Gone)}]

\* With locks: one hold of the lock, and the purge comes again until it is finished.
PurgeImport == [Removal({"import", "purge", "repair"}) EXCEPT !.unreached = Before]
PurgeSame   == [Removal({"import", "purge", "repair"}) EXCEPT !.other = {}, !.same = TRUE]
PurgeFetch  == [PurgeSame EXCEPT !.fetches = TRUE]
PurgeHook   == [Removal({"hook", "drain", "purge"}) EXCEPT !.unreached = OfSession({"e"})]
PurgePerson == Removal({"person", "purge", "repair"})
PurgeFull   == [Removal({"hook", "drain", "purge", "repair"}) EXCEPT !.packed = FALSE, !.full = TRUE]
PurgeLeft   == WriterLeft(Removal({"purge", "repair"}))
PurgeHalf   == GcLeft(Removal({"purge", "repair"}))
PurgeLost   == [World({"purge", "repair"}) EXCEPT !.kills = 1, !.lost = TRUE, !.full = TRUE, !.files = {HalfAPack}]
\* `transcript --fetch` brings a tree that it refuses.
Refused(cast) == [World(cast) EXCEPT !.kills = 1, !.same = TRUE, !.fetches = TRUE, !.refused = TRUE]
PurgeRefused  == Refused({"import", "purge", "repair"})
PersonRefused == Refused({"import", "person", "repair"})

\* Without locks: the purge without the person's word, others beside it, and `repair --nothing-running` at last.
Unlocked(x)    == [x EXCEPT !.locks = FALSE, !.later = {"repair"}]
NoLocksPurge   == [Unlocked(Removal({"purge", "repair"})) EXCEPT !.unreached = Before]
NoLocksImport  == Unlocked(Removal({"import", "purge", "repair"}))
NoLocksSame    == Unlocked(PurgeSame)
NoLocksFetch   == Unlocked(PurgeFetch)
NoLocksLeft    == Unlocked(PurgeLeft)
NoLocksHalf    == Unlocked(PurgeHalf)
\* The first `repair` is a plain one: its `gc` drops nothing, and puts the refused tree into the pack of the rest.
NoLocksRefused == [Refused({"import", "repair"}) EXCEPT !.locks = FALSE]
NoLocksBoth    == Unlocked(PurgeRefused)                                              \* the same beside a purge
\* No purge here: the `gc` of a drain whose command was killed, and that `repair`.
NoLocksFull    == [Unlocked(World({"hook", "drain", "repair"})) EXCEPT !.kills = 1, !.packed = FALSE, !.full = TRUE]
NoLocksDrainGc == [World({"hook", "drain", "import", "repair"}) EXCEPT !.locks = FALSE, !.kills = 1, !.packed = FALSE,
                     !.unreached = Before, !.later = {"import", "repair"}]

\* `repair --nothing-running` from the beginning, after a purge that left `here`. Another program comes while it works, or
\* later.
Word(cast, later) == [Removal(cast \cup {"repair"}) EXCEPT !.locks = FALSE, !.alone = TRUE, !.here = TRUE, !.later = later]
WordImport == [Word({"import"}, {"import"}) EXCEPT !.unreached = Before]
WordHook   == [Word({"hook", "drain"}, {"hook"}) EXCEPT !.unreached = OfSession({"e"})]
WordSync   == [Word({"sync"}, {"sync"}) EXCEPT !.unreached = {[of |-> "ledger", set |-> {"r"}]}, !.ahead = TRUE]
WordLink   == [Word({"link"}, {"link"}) EXCEPT !.unreached = Before]
\* No purge: only the tree that an earlier `transcript --fetch` left, in the pack of the rest. The next one brings it again.
WordFetch  == [Word({"import"}, {"import"}) EXCEPT !.here = FALSE, !.other = {}, !.same = TRUE, !.fetches = TRUE,
                 !.unreached = OfOther]
\* The same beside a `git gc` that nobody sees. That of a killed drain drops nothing. That of a killed `repair
\* --nothing-running` drops all that nothing reaches, whether a purge was open or not.
UnseenHere    == [WordImport EXCEPT !.unseen = "all"]
UnseenAll     == [UnseenHere EXCEPT !.here = FALSE, !.other = {}]
UnseenNothing == [UnseenAll EXCEPT !.unseen = "nothing"]
UnseenHalf    == [UnseenNothing EXCEPT !.files = {HalfGone(Before)}]
UnseenFull    == [World({"repair"}) EXCEPT !.locks = FALSE, !.kills = 1, !.alone = TRUE, !.packed = FALSE, !.full = TRUE,
                    !.unseen = "nothing"]
\* The one pack of the store has lost its index.
LostPack      == [World({"repair"}) EXCEPT !.locks = FALSE, !.kills = 1, !.lost = TRUE, !.files = {HalfAPack}]
LostPackFull  == [LostPack EXCEPT !.full = TRUE, !.files = @ \cup {File("gc.pid", {}, Gone)}]
\* That pack beside another copy of each object, and one of these is a single one and damaged (D96, points 1 and 2).
DamagedCopy     == [World({"repair"}) EXCEPT !.kills = 1, !.lost = TRUE, !.packed = FALSE, !.files = {HalfAPack},
                      !.broken = Damaged(OfSession({}), "cut")]
DamagedCopyFull == [DamagedCopy EXCEPT !.full = TRUE]
DamagedBytes    == [DamagedCopy EXCEPT !.broken = Damaged(OfSession({}), "nothing")]
\* A pack from which no index can be made, and one ref alone needs it: one that is not gitregister's, or a temporary one of a
\* killed writer (D96, point 3).
OfSomebody      == {[of |-> "mine", set |-> {}]}
SomebodysPack   == [World({"repair"}) EXCEPT !.kills = 1, !.full = TRUE, !.mine = OfSomebody,
                      !.files = {File("pack", OfSomebody, Gone)}]
WritersPack     == [World({"repair"}) EXCEPT !.kills = 1, !.full = TRUE, !.lost = TRUE, !.files = {File("pack", OfOther, Gone)},
                      !.temps = {[by |-> Gone, old |-> FALSE, names |-> OfOther]}]
\* A ref that is not gitregister's reaches the session that is purged: the removal here never ends, and `repair` says so (5.6).
SomebodyKeeps   == [Word({}, {}) EXCEPT !.mine = OfOther]
\* Damage that the `git gc` of `repair` puts right (proposed for D96, point 7). A pack with its index has the session, and there
\* is a file of its name that is no object, and another one of an `import` that was killed. Or that file was cut, and `repair`
\* has to read it to complete the capture. Or the copy in the pack is the damaged one. Or an `import` finds what it wants to
\* write in an old pack, beside a file that was cut. Or no copy is whole, and nothing puts that right: what is left is a file
\* that was cut, an empty one, one that is no object, or the damaged copy in the pack.
RepairAlone == [World({"repair"}) EXCEPT !.kills = 1]
EmptyCopy   == [RepairAlone EXCEPT !.broken = Damaged(OfSession({}) \cup Before, "nothing")]
CutCopy     == [RepairAlone EXCEPT !.half = {"i"}, !.broken = Damaged(Before, "cut")]
RottenPack  == [RepairAlone EXCEPT !.packed = FALSE, !.rotten = OfSession({})]
CutImport   == [World({"import", "repair"}) EXCEPT !.kills = 1, !.unreached = Before, !.broken = Damaged(Before, "cut")]
LostCopy    == [CutCopy EXCEPT !.packed = FALSE, !.lost = TRUE, !.nowhere = Before]
LostEmpty   == [LostCopy EXCEPT !.broken = Damaged(Before, "empty")]
LostBytes   == [LostCopy EXCEPT !.broken = Damaged(Before, "nothing")]
\* `repair` writes a commit of the ledger again, of which a part is a file of zeros: it wrote it before, and the power went.
ZerosHalf   == [RepairAlone EXCEPT !.half = {"i"}, !.broken = Damaged({[of |-> "ledger", set |-> {"i"}]}, "nothing")]
LostRotten  == [RottenPack EXCEPT !.lost = TRUE, !.nowhere = OfSession({}), !.files = {File("gc.pid", {}, Gone)}]
NoLocksDamage == {[x EXCEPT !.locks = FALSE] : x \in {EmptyCopy, CutCopy, RottenPack}}
\* The `git gc` of a drain beside such files, and that of a person who has the older Git.
DrainDamaged  == [World({"hook", "drain", "repair"}) EXCEPT !.broken = Damaged(OfSession({}) \cup Before, "nothing")]
OlderGit      == [World({"import", "person", "repair"}) EXCEPT !.unreached = Before, !.loosens = TRUE]
\* What a `git gc` that goes by names would lose (`Forms`): a single object is whole, and the copy in a pack is not. A drain
\* packs beside it. Or that pack has a `.keep`, and a `sync` fetches, a purge takes objects away, or a person packs.
Rotten(cast) == [World(cast) EXCEPT !.kills = 1, !.packed = FALSE, !.rotten = OfSession({})]
RottenDrain  == Rotten({"hook", "drain", "repair"})
RottenKept(cast) == [Rotten(cast) EXCEPT !.kept = TRUE]
RottenSync   == RottenKept({"sync", "repair"})
RottenPurge  == [RottenKept({"purge", "repair"}) EXCEPT !.other = OfOther]
RottenPerson == RottenKept({"person", "repair"})
RottenWorlds == {RottenDrain, RottenSync, RottenPurge, RottenPerson}
\* An empty file has the name of what is written next: by an `import`, by a hook's drain, by that of `repair`, by `repair`
\* itself, by a purge, by a `git fetch`, and by `repair --nothing-running` without locks (D96, point 10).
Empty(x, S)  == [x EXCEPT !.kills = 1, !.broken = Damaged(S, "empty")]
LedgerOf(x)  == {[of |-> "ledger", set |-> x]}
EmptyImport  == Empty(World({"import", "repair"}), OfSession({"i"}))
EmptyDrain   == Empty(World({"hook", "drain", "repair"}), OfSession({"e"}))
EmptyAside   == Empty([RepairAlone EXCEPT !.aside = {"a"}], OfSession({"a"}))
EmptyHalf    == Empty([RepairAlone EXCEPT !.half = {"i"}], LedgerOf({"i"}))
EmptyPurge   == Empty(Removal({"purge", "repair"}), LedgerOf({"p", "t"}))
EmptySync    == Empty(World({"sync", "repair"}), LedgerOf({"r"}))
EmptyWord    == Empty(Word({}, {}), LedgerOf({"p", "t"}))
EmptyWorlds  == {EmptyImport, EmptyDrain, EmptyAside, EmptyHalf, EmptyPurge, EmptySync, EmptyWord}
\* A removal beside such a file, and one of the purged session is cut: the purge, `transcript --fetch`, the person's word. In
\* `PurgeNeedsRepair` the pack has lost its index, and beside a damaged copy only `repair` can give it one (D96, point 6).
OneOther       == {[of |-> "other", set |-> {}]}
Beside(x)      == [x EXCEPT !.broken = Damaged(Before, "nothing") \cup Damaged(OneOther, "cut")]
PurgeDamaged   == Beside(Removal({"purge", "repair"}))
RefusedDamaged == [Refused({"import", "repair"}) EXCEPT !.broken = Damaged(Before, "nothing")]
WordDamaged    == Beside(Word({}, {}))
PurgeNeedsRepair == {[PurgeHalf EXCEPT !.broken = Damaged(OneOther, how)] : how \in {"cut", "nothing"}}
\* A damaged file is all that there is of a part of the session that is purged. Until its ref is gone nothing may take it away.
PurgeRuined == {[Removal({"purge", "repair"}) EXCEPT !.lost = TRUE, !.nowhere = OneOther, !.broken = Damaged(OneOther, how)] :
                  how \in {"cut", "nothing"}}
NothingWhole  == {LostCopy, LostEmpty, LostBytes, LostRotten} \cup PurgeRuined
DamagedWorlds == {EmptyCopy, CutCopy, RottenPack, CutImport, DrainDamaged, OlderGit, PurgeDamaged, RefusedDamaged,
                  WordDamaged, DamagedBytes, ZerosHalf} \cup PurgeNeedsRepair \cup NoLocksDamage \cup NothingWhole
                 \cup RottenWorlds \cup EmptyWorlds

SmallRemovals == {PurgeImport, PurgeSame, PurgeFetch, PurgeRefused, PersonRefused, PurgeLeft, PurgeLost, NoLocksSame,
                  NoLocksFetch, NoLocksRefused, NoLocksLeft, NoLocksFull, WordImport, WordSync, WordFetch, UnseenHere,
                  UnseenHalf, UnseenFull, LostPackFull, DamagedCopy, DamagedCopyFull, SomebodysPack, WritersPack,
                  SomebodyKeeps} \cup DamagedWorlds
LargeRemovals ==
  {[x EXCEPT !.kills = 2] : x \in SmallRemovals \cup {PurgeHook, PurgePerson, PurgeFull, PurgeHalf, NoLocksPurge,
                              NoLocksImport, NoLocksBoth, NoLocksHalf, WordHook, WordLink, UnseenAll, UnseenNothing, LostPack}}
  \cup {NoLocksDrainGc}
\* Over time. Not where a pack gets no index and is needed: it stays, and `repair` says so. Nor `SomebodyKeeps`, nor where a
\* needed object has no whole copy, but for a purge alone and without a kill, which takes the ref of that object away.
SmallestRemovals == {PurgeLeft, NoLocksPurge, NoLocksRefused, DamagedCopy, EmptyCopy, CutCopy, WordDamaged}
LongRemovals == SmallestRemovals \cup (DamagedWorlds \ NothingWhole) \cup
                {[x EXCEPT !.cast = {"purge"}, !.kills = 0] : x \in PurgeRuined} \cup
                {PurgeImport, PurgeSame, PurgeHalf, PurgeRefused, NoLocksImport, NoLocksSame, NoLocksFetch, NoLocksBoth,
                 NoLocksLeft, NoLocksHalf, NoLocksFull, WordImport, WordSync, WordLink, WordFetch, UnseenHere, UnseenAll,
                 UnseenHalf, UnseenFull, LostPack}

LongWorlds == SmallWorlds \cup {NoLocksRepair, ASyncNoLocks} \cup {[x EXCEPT !.kills = 2] : x \in {ADrain, ASync, AGc}}

\* Those of the two configurations for the promises over time.
SmallestOfAll == SmallestWorlds \cup SmallestRemovals
LongOfAll     == LongWorlds \cup LongRemovals


Tried == RottenWorlds \cup EmptyWorlds \cup {ZerosHalf, DrainDamaged}
=============================================================================
