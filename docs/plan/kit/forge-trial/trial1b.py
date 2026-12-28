# The forge trial, part 1 continued after the fetch without a credential helper stopped it: step 4 and the facts.
import sys
source = open(sys.argv[0].replace("trial1b.py", "trial1.py")).read()
exec(source.split("\nfacts = {")[0])

def fetch(*args):
    return git("-c", "credential.helper=", "-c", "credential.helper=!glab auth git-credential", "fetch", "-q", "gitlab", *args)

facts = {"start": git("merge-base", "main", "feat-stats")}
for name, branch in (("m", "feat-stats"), ("s", "feat-clear"), ("r", "feat-peek")):
    facts[name + "1"], facts[name + "2"] = git("rev-parse", branch + "~1"), git("rev-parse", branch)
for name, iid in (("merge", 1), ("squash", 2), ("rebase", 3)):
    got = api("GET", "merge_requests/%d" % iid)
    facts["request_" + name] = iid
    facts[name + "_request_says"] = {k: got.get(k) for k in ("state", "sha", "merge_commit_sha", "squash_commit_sha")}

fetch("main")
git("checkout", "-q", "-b", "feat-len", "FETCH_HEAD")
facts["f1"] = commit("length.py", "def length(cache):\n    return 0\n", "How many entries", A)
settle()
push("feat-len")
facts["request_ff"] = request("feat-len", "How many entries")
got = merge(facts["request_ff"])
facts["ff_request_says"] = {k: got.get(k) for k in ("state", "sha", "merge_commit_sha", "squash_commit_sha")}

git("checkout", "-q", "main")
fetch()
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
