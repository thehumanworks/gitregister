"""q1, and a pack of the store has the object whole beside the damaged single file: does the fetch get through then?"""
src = open("q1.py").read(); exec(src[:src.index("try:\n")])
try:
    for g in GITS:
        for how in ("empty", "nothing", "cut"):
            for which in ("blob", "tree", "commit"):
                R = new(g, f"{T}/there"); ids = session(g, R, os.urandom(3000)); x = ids[which]; whole = open(loose(f"{T}/there", x), "rb").read()
                S = new(g, f"{T}/s"); session(g, S, b"ours", "refs/register/ledger")
                pack = git(g, R, "pack-objects", "--stdout", data="".join(y + "\n" for y in ids.values()).encode()).stdout; git(g, S, "index-pack", "--stdin", data=pack)
                write(f"{T}/s", x, damaged(whole, how))
                r = git(g, S, *FETCH, f"{T}/there", "refs/register/a", ok=False)
                print(g, "|", how, "|", which, "| status", r.returncode, "| can be read", reads(g, S, which, x), "|", r.stderr.decode().strip().split("\n")[0][:110])
finally: shutil.rmtree(T, ignore_errors=True)
