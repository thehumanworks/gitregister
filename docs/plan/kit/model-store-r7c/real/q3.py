"""Many young single objects that nothing reaches (28 of them under objects/17, as Git counts), and what the refs reach. A drain that packs everything, by Git's measure: is the store due again right after it? With the arguments of `repair`'s gc (gc.cruftPacks=true)."""
src = open("q2.py").read(); exec(src[:src.index("try:\n")])
def due(s): return sum(len(f) == 38 for f in (os.listdir(f"{s}/objects/17") if os.path.isdir(f"{s}/objects/17") else [])) * 256 > 6700
FULL = "-c repack.packKeptObjects=true -c gc.cruftPacks=true -c rerere.enabled=false -c gc.writeCommitGraph=false gc --quiet --prune=2.weeks.ago".split()
AUTO = "-c gc.auto=6700 -c gc.autoPackLimit=50 -c gc.autoDetach=false -c gc.pruneExpire=2.weeks.ago gc --auto --quiet".split()
try:
    for g in GITS:
        for form, args in (("everything", FULL), ("--auto, as today", AUTO)):
            s = f"{T}/s"; G = new(g, s); ids = session(g, G, os.urandom(3000)); out = []
            for x, data in MANY: write(s, x, data)
            for turn in range(3):
                was = due(s); r = git(g, G, *args, ok=False); out.append(f"due {was}, status {r.returncode}{', says ' + r.stderr.decode().strip()[:60] if r.stderr else ''}, due after {due(s)}")
            print(g, "|", form, "|", " || ".join(out))
finally: shutil.rmtree(T, ignore_errors=True)
