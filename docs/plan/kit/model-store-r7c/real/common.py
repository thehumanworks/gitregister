import hashlib, os, shutil, subprocess, tempfile, time, zlib
GITS = {"2.56.1": "/nix/store/348mivsp9dx5q2mxc1244ah7gqzd3mkk-git-2.56.1/bin/git", "2.34.8": "/nix/store/7qg5a4lb86f22gn0aan6fbdbxc6z3g5w-git-old-2.34.8/bin/git"}
T = tempfile.mkdtemp(prefix="r7c-", dir="/private/tmp/claude-501/s/316734722964/scratchpad")
def git(g, *a, data=None, ok=True, **more):
    r = subprocess.run([GITS[g], *a], input=data, capture_output=True, env=dict(PATH=os.path.dirname(GITS[g]) + ":/usr/bin:/bin", HOME=T, LC_ALL="C", GIT_CONFIG_NOSYSTEM="1", GIT_AUTHOR_NAME="a", GIT_AUTHOR_EMAIL="a@a", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@a", **more))
    if ok and r.returncode: raise SystemExit(f"git {a}: {r.returncode} {r.stderr.decode()}")
    return r
def loose(s, x): return f"{s}/objects/{x[:2]}/{x[2:]}"
def text(r): return r.stdout.decode().strip()
def new(g, s): shutil.rmtree(s, ignore_errors=True); git(g, "init", "-q", "--bare", s); return f"--git-dir={s}"
def session(g, G, words, ref="refs/register/a"):
    """a blob, a tree and a commit as single objects, and a ref to them"""
    b = text(git(g, G, "hash-object", "-w", "--stdin", data=words)); t = text(git(g, G, "mktree", data=f"100644 blob {b}\tf\n".encode()))
    c = text(git(g, G, "commit-tree", t, "-m", "a", )); git(g, G, "update-ref", ref, c); return dict(blob=b, tree=t, commit=c)
def write(s, x, data):
    p = loose(s, x); os.makedirs(os.path.dirname(p), exist_ok=True)
    if os.path.exists(p): os.chmod(p, 0o644)
    open(p, "wb").write(data)
def damaged(whole, how): return dict(empty=b"", nothing=b"\0" * len(whole), cut=whole[:len(whole) * 2 // 3])[how]
def reads(g, G, kind, x): return git(g, G, "cat-file", kind, x, ok=False).returncode == 0
