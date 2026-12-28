# The forge trial, part 1: push the made-up demo repository to the scratch project and merge four requests there
# (a merge commit, a squash, a rebase by GitLab with fast-forward, a plain fast-forward).
# Made-up demo data only. Credentials come from glab's own login; nothing here reads or prints a token.
#   python3 -I trial1.py <trial directory> <project id> <https URL> <log file>
import json, os, subprocess, sys, time

trial, project, url, log_path = os.path.abspath(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]
world = os.path.join(trial, "world")
repo = os.path.realpath(os.path.join(world, "tinycache"))
home = os.path.join(world, "home")
GIT = "/nix/store/348mivsp9dx5q2mxc1244ah7gqzd3mkk-git-2.56.1/bin"
env = {
    "PATH": os.path.join(trial, "bin") + ":" + GIT + ":/usr/bin:/bin", "HOME": home, "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_CONFIG_GLOBAL": os.path.join(home, "gitconfig"), "GIT_TERMINAL_PROMPT": "0", "GIT_EDITOR": "true",
    "GIT_AUTHOR_NAME": "Sam Demo", "GIT_AUTHOR_EMAIL": "sam@example.com",
    "GIT_COMMITTER_NAME": "Sam Demo", "GIT_COMMITTER_EMAIL": "sam@example.com",
}
A = "claude-code:3f2a9c1e-7b64-4d10-9a55-0c1d2e3f4a5b"
B = "claude-code:8d4e2b7a-1c93-4f08-b6a1-5e6f7a8b9c0d"
log = open(log_path, "a")


def run(*args, check=True, quiet=False):
    done = subprocess.run(list(args), cwd=repo, env=env, capture_output=True, text=True)
    if not quiet:
        log.write("$ %s\n%s%s[status %d]\n\n" % (" ".join(args), done.stdout, done.stderr, done.returncode))
        log.flush()
    if check and done.returncode != 0:
        raise SystemExit("failed: %s\n%s%s" % (" ".join(args), done.stdout, done.stderr))
    return done.stdout.strip()


def git(*args, **kw):
    return run("git", *args, **kw)


def push(*args):
    return git("-c", "credential.helper=", "-c", "credential.helper=!glab auth git-credential", "push", "-q", "gitlab", *args)


def api(method, path, **fields):
    args = ["glab", "api", "--hostname", "gitlab.com", "-X", method, "projects/%s/%s" % (project, path) if path else "projects/%s" % project]
    for key, value in fields.items():
        args += ["-f", "%s=%s" % (key, value)]
    done = subprocess.run(args, cwd=trial, env=env, capture_output=True, text=True)
    try:
        return json.loads(done.stdout)
    except ValueError:
        raise SystemExit("no JSON from %s %s: status %d, %d bytes" % (method, path, done.returncode, len(done.stdout)))


def write(name, text):
    with open(os.path.join(repo, name), "w") as f:
        f.write(text)


def commit(name, text, message, session):
    write(name, text)
    git("add", "-A")
    git("commit", "-q", "-m", message)
    head = git("rev-parse", "HEAD")
    run("gitregister", "link", head, session)
    return head


def request(branch, title):
    made = api("POST", "merge_requests", source_branch=branch, target_branch="main", title=title)
    return made["iid"]


def merge(iid, **fields):
    for _ in range(40):
        got = api("PUT", "merge_requests/%d/merge" % iid, **fields)
        if got.get("state") == "merged":
            return got
        time.sleep(3)
    raise SystemExit("request %d was not merged: %s" % (iid, {k: got.get(k) for k in ("message", "state", "detailed_merge_status")}))


def settle():
    time.sleep(4)
    run("gitregister", "drain", check=False, quiet=True)


facts = {"start": git("rev-parse", "main")}
git("remote", "add", "gitlab", url)
push("main")

# 1. A request of two commits, merged with a merge commit.
git("checkout", "-q", "-b", "feat-stats", "main")
facts["m1"] = commit("stats.py", "hits = 0\n", "Count the hits", A)
facts["m2"] = commit("stats.py", "hits = 0\nmisses = 0\n", "Count the misses", B)
settle()
push("feat-stats")
facts["request_merge"] = request("feat-stats", "Count hits and misses")
got = merge(facts["request_merge"])
facts["merge_commit"] = got.get("merge_commit_sha")

# 2. A request of two commits, squashed.
git("checkout", "-q", "-b", "feat-clear", "main")
facts["s1"] = commit("clear.py", "def clear(cache):\n    pass\n", "A way to empty the cache", A)
facts["s2"] = commit("clear.py", "def clear(cache):\n    cache.clear()\n", "Empty it for real", B)
settle()
push("feat-clear")
facts["request_squash"] = request("feat-clear", "A way to empty the cache")
got = merge(facts["request_squash"], squash="true")
facts["squash_commit"] = got.get("squash_commit_sha")
facts["squash_merge_commit"] = got.get("merge_commit_sha")

# 3. Fast-forward only from here on. A request of two commits that GitLab has to rebase first.
api("PUT", "", merge_method="ff")
git("checkout", "-q", "-b", "feat-peek", "main")
facts["r1"] = commit("peek.py", "def peek(cache, key):\n    return None\n", "Look without touching", A)
facts["r2"] = commit("peek.py", "def peek(cache, key):\n    return cache.get(key)\n", "Look for real", B)
settle()
push("feat-peek")
facts["request_rebase"] = request("feat-peek", "Look at an entry without touching it")
time.sleep(5)
api("PUT", "merge_requests/%d/rebase" % facts["request_rebase"])
for _ in range(40):
    got = api("GET", "merge_requests/%d?include_rebase_in_progress=true" % facts["request_rebase"])
    if not got.get("rebase_in_progress") and got.get("sha") not in (None, facts["r2"]):
        break
    time.sleep(3)
facts["rebased_head"] = got.get("sha")
got = merge(facts["request_rebase"])
facts["rebase_merge_commit_sha"] = got.get("merge_commit_sha")

# 4. A request of one commit on top of the target: a plain fast-forward.
git("fetch", "-q", "gitlab", "main")
git("checkout", "-q", "-b", "feat-len", "FETCH_HEAD")
facts["f1"] = commit("length.py", "def length(cache):\n    return 0\n", "How many entries", A)
settle()
push("feat-len")
facts["request_ff"] = request("feat-len", "How many entries")
got = merge(facts["request_ff"])
facts["ff_merge_commit_sha"] = got.get("merge_commit_sha")

# The clone gets the target, and one commit that is never pushed.
git("checkout", "-q", "main")
git("-c", "credential.helper=", "-c", "credential.helper=!glab auth git-credential", "fetch", "-q", "gitlab")
git("merge", "-q", "--ff-only", "gitlab/main")
write("NOTES.md", "not pushed\n")
git("add", "-A")
git("commit", "-q", "-m", "A note that stays here")
facts["local_only"] = git("rev-parse", "HEAD")
settle()
facts["end"] = git("rev-parse", "gitlab/main")
with open(os.path.join(trial, "facts.json"), "w") as f:
    json.dump(facts, f, indent=1)
print(json.dumps(facts, indent=1))
