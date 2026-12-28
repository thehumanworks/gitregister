"""Variants of round 7c on the bodies in this directory."""
exec(open("/Users/tomas/experiments/gitregister/.work/_scratch/model-store/round7b/w1.py").read()); ALL.clear()
NEWINV = ["OneRepairIsEnough", "RepairLeavesNothingUnfinished", "TheLastTraceStays", "ACommandFailsForAReason"]
INVARIANTS = INVARIANTS + NEWINV
STEPS = STEPS + ["GcPidIsLeftToGit"]
import os
BODY = os.environ.get("BODY", "body.b.tla")
def v(name, worlds, change=(), inv=INVARIANTS, props=STEPS, extra="", base=None, **more):
    ALL[name] = dict(base=base or BODY, module="Store", worlds=worlds, change=list(change), inv=inv, props=props, extra=extra, **more)
NEW = ("RottenDrain", "RottenSync", "RottenPurge", "RottenPerson", "EmptyImport", "EmptyDrain", "EmptyAside", "EmptyHalf", "EmptyPurge", "EmptySync", "EmptyWord", "ZerosHalf", "DrainDamaged")
for w in NEW:
    v("n-" + w, "{%s}" % w); v("n2-" + w, "{[%s EXCEPT !.kills = 2]}" % w); v("e-" + w, "{%s}" % w, inv=["TypeOK"], props=LIVE)
v("n-new", "RottenWorlds \\cup EmptyWorlds \\cup {ZerosHalf, DrainDamaged}")
v("n2-new", "{[x EXCEPT !.kills = 2] : x \\in RottenWorlds \\cup EmptyWorlds \\cup {ZerosHalf, DrainDamaged}}")
v("e-new", "RottenWorlds \\cup EmptyWorlds \\cup {ZerosHalf, DrainDamaged}", inv=["TypeOK"], props=LIVE)
v("s-worlds", "SmallWorlds"); v("s-removals", "SmallRemovals"); v("s-ends", "SmallestOfAll", inv=["TypeOK"], props=LIVE)
v("l-worlds", "LargeWorlds", timeout=3000); v("l-removals", "LargeRemovals", timeout=3000); v("l-ends", "LongOfAll", inv=["TypeOK"], props=LIVE, timeout=3400)
if __name__ == "__main__":
    print(len(ALL), " ".join(ALL))
