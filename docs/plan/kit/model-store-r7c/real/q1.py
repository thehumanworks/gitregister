"""`git fetch` with gitregister's arguments, beside a damaged single file of an object that it brings (blob, tree, commit). Does it get through? And when an empty one was removed before?"""
import sys; sys.path.insert(0, "."); from common import *
FETCH = "-c core.hooksPath=/dev/null -c maintenance.auto=false -c gc.auto=0 -c fetch.unpackLimit=1 -c fetch.writeCommitGraph=false -c fetch.bundleURI= -c core.alternateRefsCommand=true -c fetch.negotiationAlgorithm=noop fetch --no-write-fetch-head --no-tags --no-recurse-submodules --refmap= --no-filter".split()
try:
    for g in GITS:
        for how in ("none", "empty", "nothing", "cut", "empty, removed before"):
            for which in ("blob", "tree", "commit"):
                R = new(g, f"{T}/there"); ids = session(g, R, os.urandom(3000)); x = ids[which]; whole = open(loose(f"{T}/there", x), "rb").read()
                S = new(g, f"{T}/s"); session(g, S, b"ours", "refs/register/ledger")
                if how != "none": write(f"{T}/s", x, damaged(whole, how.split(",")[0]))
                if "removed" in how: os.remove(loose(f"{T}/s", x))
                r = git(g, S, *FETCH, f"{T}/there", "refs/register/a", ok=False)
                left = [f for f in os.listdir(f"{T}/s/objects/pack")]
                print(g, "|", how, "|", which, "| status", r.returncode, "| packs", sum(f.endswith(".pack") and f.startswith("pack-") for f in left), "| left", sorted({f.split("_")[0] + "_" + f.split("_")[1] if f.startswith("tmp_") else f.split(".")[-1] for f in left}),
                      "| can be read", reads(g, S, which, x), "|", r.stderr.decode().strip().split("\n")[0][:110])
finally: shutil.rmtree(T, ignore_errors=True)
