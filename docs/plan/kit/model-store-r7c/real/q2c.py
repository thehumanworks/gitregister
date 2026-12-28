"""Does a person's `git maintenance run` pack the refs in a store with `gc.packRefs=false` (D72, rule 4)? 40 refs, and enough single objects."""
src = open("q2.py").read(); exec(src[:src.index("try:\n")])
try:
    for g in GITS:
        for more in ([], ["gc.auto=0"], ["gc.auto=0", "maintenance.strategy=gc"]):
            for what in ("gc", "gc --auto", "maintenance run --auto", "maintenance run"):
                G, x = store(g, "blob", FOUR + more); c = text(git(g, G, "rev-parse", "refs/register/a"))
                git(g, G, "update-ref", "--stdin", data="".join(f"create refs/register/s{i} {c}\n" for i in range(40)).encode())
                extra = ["-c", "gc.autoDetach=false", "-c", "maintenance.autoDetach=false"] if "--auto" in what else []
                r = git(g, G, *extra, *what.split(), ok=False)
                print(g, "|", what, "| more keys:", " ".join(more) or "none", "| status", r.returncode, "| the refs were packed:", os.path.exists(f"{T}/s/packed-refs"))
finally: shutil.rmtree(T, ignore_errors=True)
