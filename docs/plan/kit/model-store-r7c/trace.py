"""A counterexample, one line for each state: what changed. usage: trace.py <variant> [<first state>]"""
import re, sys
log = open(f"variants/{sys.argv[1]}/log").read()
first = int(sys.argv[2]) if len(sys.argv) > 2 else 1
parts = re.split(r"^State (\d+):([^\n]*)\n", log, flags=re.M)
before = {}
for n, title, body in zip(parts[1::3], parts[2::3], parts[3::3]):
    body = body.split("\n\n")[0]
    now = {}
    for m in re.finditer(r"^/\\ (\w+) = (.*?)(?=^/\\ |\Z)", body, re.M | re.S):
        now[m.group(1)] = re.sub(r"\s+", " ", m.group(2)).strip()
    diff = {k: v for k, v in now.items() if before.get(k) != v}
    if int(n) >= first:
        print(f"{n}:{re.sub(r' line .*', '', title)}")
        for k, v in diff.items():
            if k == "w": continue
            if k in ("pc", "job", "plan", "said"):       # only the programs that changed
                a = dict(re.findall(r"(\w+) \|-> (\"[^\"]*\"|\[(?:[^\[\]]|\[(?:[^\[\]]|\[[^\[\]]*\])*\])*\])", before.get(k, "")))
                b = dict(re.findall(r"(\w+) \|-> (\"[^\"]*\"|\[(?:[^\[\]]|\[(?:[^\[\]]|\[[^\[\]]*\])*\])*\])", v))
                v = ", ".join(f"{q}: {x}" for q, x in b.items() if a.get(q) != x)
            print(f"      {k} = {v[:420]}")
    before = now
tail = re.search(r"(Back to state[^\n]*|State \d+: Stuttering)", log)
print(tail.group(0) if tail else "")
