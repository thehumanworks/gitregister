"""body.a.tla -> body.b.tla: the worlds of round 7c."""
R = "/Users/tomas/experiments/gitregister/.work/_scratch/model-store/round7c/"
s = open(R + "body.a.tla").read()
def sub(a, b, n=1):
    global s
    assert s.count(a) == n, (s.count(a), a[:130]); s = s.replace(a, b)

sub("""                         /\\ job[p].drops \\in {"nothing", "old", "all"}
""", """                         /\\ job[p].drops \\in {"nothing", "old", "all"} /\\ job[p].form \\in {"all", "usual", "big", "auto"}
""")
# A `repair` that writes over a file with other bytes: an empty one goes before every write now.
sub("""\\* `repair` writes a commit of the ledger again, of which a part is an empty file: it wrote it before, and the power went.
EmptyHalf   == [RepairAlone EXCEPT !.half = {"i"}, !.broken = Damaged({[of |-> "ledger", set |-> {"i"}]}, "empty")]
""", """\\* `repair` writes a commit of the ledger again, of which a part is a file of zeros: it wrote it before, and the power went.
ZerosHalf   == [RepairAlone EXCEPT !.half = {"i"}, !.broken = Damaged({[of |-> "ledger", set |-> {"i"}]}, "nothing")]
""")
sub("""                  WordDamaged, DamagedBytes, EmptyHalf} \\cup PurgeNeedsRepair \\cup NoLocksDamage \\cup NothingWhole
""", """                  WordDamaged, DamagedBytes, ZerosHalf} \\cup PurgeNeedsRepair \\cup NoLocksDamage \\cup NothingWhole
                 \\cup RottenWorlds \\cup EmptyWorlds
""")
sub("""\\* The `git gc` of a drain beside such files, and that of a person who has the older Git.
DrainDamaged  == [World({"hook", "drain", "repair"}) EXCEPT !.broken = Damaged(Before, "nothing")]
""", """\\* The `git gc` of a drain beside such files, and that of a person who has the older Git.
DrainDamaged  == [World({"hook", "drain", "repair"}) EXCEPT !.broken = Damaged(OfSession({}) \\cup Before, "nothing")]
""")
sub("""\\* A removal beside such a file, and one of the purged session is cut:""", """\\* What a `git gc` that goes by names would lose (`Forms`): a single object is whole, and the copy in a pack is not. A drain
\\* packs beside it. Or that pack has a `.keep`, and a `sync` fetches, a purge takes objects away, or a person packs.
Rotten(cast) == [World(cast) EXCEPT !.kills = 1, !.packed = FALSE, !.rotten = OfSession({})]
RottenDrain  == Rotten({"hook", "drain", "repair"})
RottenKept(cast) == [Rotten(cast) EXCEPT !.kept = TRUE]
RottenSync   == RottenKept({"sync", "repair"})
RottenPurge  == [RottenKept({"purge", "repair"}) EXCEPT !.other = OfOther]
RottenPerson == RottenKept({"person", "repair"})
RottenWorlds == {RottenDrain, RottenSync, RottenPurge, RottenPerson}
\\* An empty file has the name of what is written next: by an `import`, by a hook's drain, by that of `repair`, by `repair`
\\* itself, by a purge, by a `git fetch`, and by `repair --nothing-running` without locks (D96, point 10).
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
\\* A removal beside such a file, and one of the purged session is cut:""")
open(R + "body.b.tla", "w").write(s)
print("body.b.tla", len(s.split("\n")), "lines; over 128:", [(i, len(x)) for i, x in enumerate(s.split("\n"), 1) if len(x) > 128])
