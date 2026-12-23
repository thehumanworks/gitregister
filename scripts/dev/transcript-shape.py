# Prints the shape of the JSONL files under a directory: key paths, JSON types, counts. Never a value,
# and of keys only those that look like field names (letters, digits, `_`, `-`, at most 40),
# except the values of the fields named in the second argument, which must be names of the format itself
# (line types, roles, versions), and tool names from a fixed list. Transcripts are private: this is the
# only way an agent of this project looks at real ones (DECISIONS D32).
#
#   python3 -I scripts/dev/transcript-shape.py ~/.claude/projects type,message.role,message.content[].type
#   DEPTH=3 MIN=20 MAXFILES=40 limit the depth of paths, the smallest count shown and the newest files read.
import json, sys, os, collections
ENUM = set(sys.argv[2].split(",")) if len(sys.argv) > 2 else set()
ALLOW_TOOLS = {"Bash","Edit","Write","Read","MultiEdit","NotebookEdit","Glob","Grep","Task","Agent","TodoWrite","WebFetch","WebSearch","shell","apply_patch","update_plan","exec_command","local_shell","container.exec","shell_command","write_stdin","view_image"}
paths = collections.Counter(); enums = collections.defaultdict(collections.Counter)
files = 0; lines = 0; bad = 0
def walk(v, p):
    t = type(v).__name__
    paths[(p, t)] += 1
    if isinstance(v, dict):
        for k, x in v.items():
            # A map can be keyed by private text (a file path, a question): only a key that looks like a
            # field name of the format is printed.
            if not (0 < len(k) <= 40 and k.isascii() and k.replace("_", "").replace("-", "").isalnum()):
                k = "<key>"
            walk(x, p + "." + k if p else k)
    elif isinstance(v, list):
        for x in v[:50]:
            walk(x, p + "[]")
    elif isinstance(v, str):
        if p in ENUM and len(v) < 40:
            enums[p][v] += 1
        if p.endswith(".name") or p.endswith("].name"):
            enums[p + " (allow-listed)"][v if v in ALLOW_TOOLS else "<other>"] += 1
root = sys.argv[1]
todo = []
for d, _, fs in os.walk(root):
    for f in fs:
        if f.endswith(".jsonl"):
            todo.append(os.path.join(d, f))
todo.sort(key=lambda p: os.path.getmtime(p), reverse=True)
for path in todo[:int(os.environ.get("MAXFILES", "40"))]:
    files += 1
    with open(path, "rb") as fh:
        for i, raw in enumerate(fh):
            if i > 3000: break
            lines += 1
            try: walk(json.loads(raw), "")
            except Exception: bad += 1
print(f"files={files} lines={lines} not-json={bad}")
for (p, t), n in sorted(paths.items()):
    if n >= int(os.environ.get("MIN", "3")) and p.count(".") <= int(os.environ.get("DEPTH", "4")):
        print(f"{n:7d} {t:8s} {p}")
for p, c in sorted(enums.items()):
    print("ENUM", p, dict(c.most_common(25)))
