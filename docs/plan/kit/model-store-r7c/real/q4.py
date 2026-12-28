"""How long a `git gc` that packs everything holds the lock in a large store of transcripts: about 6,800 small single objects beside packs of <MB> megabytes. usage: q4.py <MB>...  (copies are clones of the file system)"""
import random, sys; sys.path.insert(0, "."); from common import *
FULL = "-c repack.packKeptObjects=true -c gc.cruftPacks=true -c gc.packRefs=false -c rerere.enabled=false -c gc.writeCommitGraph=false gc --quiet --prune=2.weeks.ago".split()
AUTO = "-c gc.auto=256 -c gc.autoDetach=false -c gc.packRefs=false -c rerere.enabled=false -c gc.writeCommitGraph=false gc --auto --quiet --prune=2.weeks.ago".split()
def imported(g, s, ref, blobs, singles):
    p = subprocess.Popen([GITS[g], f"--git-dir={s}", "-c", "fastimport.unpackLimit=" + ("100000" if singles else "1"), "fast-import", "--quiet"], stdin=subprocess.PIPE, env=dict(PATH=os.path.dirname(GITS[g]) + ":/usr/bin:/bin", HOME=T, LC_ALL="C", GIT_CONFIG_NOSYSTEM="1"))
    n = 0
    for b in blobs: n += 1; p.stdin.write(b"blob\nmark :%d\ndata %d\n" % (n, len(b)) + b + b"\n")
    p.stdin.write(b"commit %s\ncommitter r <r@r> 1700000000 +0000\ndata 1\nx\n" % ref.encode() + b"".join(b"M 100644 :%d %d/%d\n" % (i + 1, i % 200, i) for i in range(n)) + b"\n"); p.stdin.close()
    if p.wait(): raise SystemExit("fast-import")
try:
    rng = random.Random(1)
    for mb in map(int, sys.argv[1:]):
        for g in GITS:
            if shutil.disk_usage(T).free < 20 * 2**30: raise SystemExit("less than 20 GB free")
            base = f"{T}/base"; new(g, base)
            words = b'{"type":"message","text":"the same words again and again"}\n' * 8_000
            for part in range(4):       # four earlier packs, each of a quarter
                imported(g, base, f"refs/register/a{part}", (rng.randbytes(500_000).hex().encode()[:500_000] + words for _ in range(mb * 3 // 4)), False)
            imported(g, base, "refs/register/b", (b"small %d\n" % i for i in range(6_600)), True)
            size = sum(os.path.getsize(f"{base}/objects/pack/{f}") for f in os.listdir(f"{base}/objects/pack")) / 1e6
            for form, args in (("incremental", AUTO), ("full", FULL)):
                took = []
                for _ in range(3):
                    s = f"{T}/s"; shutil.rmtree(s, ignore_errors=True); subprocess.run(["/bin/cp", "-Rc", base, s], check=True); begin = time.time(); git(g, f"--git-dir={s}", *args); took.append(time.time() - begin)
                    packs = sum(f.endswith(".pack") for f in os.listdir(f"{s}/objects/pack"))
                print(f"{g}: packs of {size:.0f} MB, {form}: {min(took):.1f} to {max(took):.1f} s, packs after it {packs}", flush=True)
finally: shutil.rmtree(T, ignore_errors=True)
