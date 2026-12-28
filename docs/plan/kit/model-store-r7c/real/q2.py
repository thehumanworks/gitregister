"""A person in the store: `git gc --auto`, `git maintenance run`, `git maintenance run --auto`, and a `git fetch` of their own that ends with one. The store has the four keys (D72, D96 point 10), and then also `gc.auto=0`.
A pack has one object damaged, which lies whole as a single file, and there are enough single objects that Git finds the store due (28 of them under objects/17)."""
import sys; sys.path.insert(0, "."); from common import *
FOUR = ["gc.pruneExpire=never", "gc.packRefs=false", "repack.packKeptObjects=true", "gc.bigPackThreshold=0"]
MANY, i = [], 0
while len(MANY) < 40:
    d = b"many %d" % i; h = b"blob %d\0" % len(d) + d; x = hashlib.sha1(h).hexdigest(); i += 1
    if x.startswith("17"): MANY.append((x, zlib.compress(h)))
def store(g, which, keys):
    s = f"{T}/s"; G = new(g, s); ids = session(g, G, b"a" * 5000 + os.urandom(3000)); x = ids[which]
    for k in keys: git(g, G, "config", *k.split("="))
    name = text(git(g, G, "pack-objects", "-q", f"{s}/objects/pack/pack", data="".join(y + "\n" for y in ids.values()).encode()))
    at = next(int(l.split()[0]) for l in git(g, G, "show-index", data=open(f"{s}/objects/pack/pack-{name}.idx", "rb").read()).stdout.decode().split("\n") if x in l); q = f"{s}/objects/pack/pack-{name}.pack"; os.chmod(q, 0o644)
    with open(q, "r+b") as f: f.seek(at + 6); f.write(b"\xff\xff\xff\xff")
    for y, data in MANY: write(s, y, data)
    return G, x
try:
    for g in GITS:
        for keys in (FOUR, FOUR + ["gc.auto=0"], FOUR + ["gc.auto=0", "maintenance.auto=false"]):
            for what in ("gc --auto", "gc", "maintenance run --auto", "maintenance run", "fetch"):
                sums, words = {}, set()
                for which in ("blob", "tree", "commit"):
                    G, x = store(g, which, keys)
                    if not reads(g, G, which, x): raise SystemExit("not whole before")
                    if what == "fetch":
                        R = new(g, f"{T}/r"); session(g, R, b"theirs"); r = git(g, G, "fetch", "-q", f"{T}/r", "refs/register/a", ok=False, GIT_TRACE="1")
                        t = r.stderr.decode(); words.add(" ".join(sorted({w for w in ("maintenance run --auto", "gc --auto") if w in t})))
                        time.sleep(1.5)      # it can go on in the background
                    else:
                        extra = ["-c", "gc.autoDetach=false", "-c", "maintenance.autoDetach=false"] if "--auto" in what else []
                        r = git(g, G, *extra, *what.split(), ok=False)
                    k = "read" if reads(g, G, which, x) else "LOST"; sums[k] = sums.get(k, 0) + 1
                print(g, "|", what, "| more keys:", " ".join(keys[4:]) or "none", "|", sums, "|", words or "")
finally: shutil.rmtree(T, ignore_errors=True)
