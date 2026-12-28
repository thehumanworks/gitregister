"""q2 with one more key: does `maintenance.strategy=gc` make a person's `git maintenance run` read what it keeps, and does the older Git take it?"""
src = open("q2.py").read(); exec(src[:src.index("try:\n")])
try:
    for g in GITS:
        for more in (["gc.auto=0", "maintenance.strategy=gc"], ["gc.auto=0", "maintenance.strategy=none"], ["gc.auto=0", "maintenance.geometric-repack.enabled=false"]):
            for what in ("maintenance run --auto", "maintenance run"):
                sums, words = {}, set()
                for which in ("blob", "tree", "commit"):
                    G, x = store(g, which, FOUR + more); extra = ["-c", "gc.autoDetach=false", "-c", "maintenance.autoDetach=false"] if "--auto" in what else []
                    r = git(g, G, *extra, *what.split(), ok=False, GIT_TRACE="1"); t = r.stderr.decode()
                    words.add(str(r.returncode) + " " + ", ".join(sorted({l.split("built-in: git ")[1].split(" ")[0] for l in t.split("\n") if "built-in: git " in l})))
                    k = "read" if reads(g, G, which, x) else "LOST"; sums[k] = sums.get(k, 0) + 1
                print(g, "|", what, "| more keys:", " ".join(more), "|", sums, "|", words)
finally: shutil.rmtree(T, ignore_errors=True)
