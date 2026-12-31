# Builds a demo world for gitregister in an empty directory: a small repository, two made-up Claude Code sessions (one with a
# sub-agent) that are recorded through the hooks that `gitregister init` installs, a commit by hand, a bare remote and a place
# for a teammate's clone. Nothing outside the directory is touched: HOME is <dir>/home.
#
#   python3 -I setup_demo.py <gitregister binary> <empty directory>
#
# Every transcript here is invented. The token in it is made up, so that the redaction has something to find.
import datetime, json, os, shlex, subprocess, sys, time

binary, world = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
if os.path.exists(world) and os.listdir(world):
    sys.exit("the directory must be empty: " + world)
home, repo = os.path.join(world, "home"), os.path.join(world, "tinycache")
projects = os.path.join(home, ".claude", "projects", "tinycache")
os.makedirs(projects)
os.mkdir(os.path.join(world, "tmp"), 0o700)
open(os.path.join(home, "gitconfig"), "w").close()
env = {
    "PATH": os.environ["PATH"], "HOME": home, "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.path.join(home, "gitconfig"),
    "GIT_ALLOW_PROTOCOL": "file", "TMPDIR": os.path.join(world, "tmp"), "LC_ALL": "C", "TZ": "UTC",
    "GIT_CEILING_DIRECTORIES": world, "XDG_CONFIG_HOME": os.path.join(home, ".config"),
    "GIT_TERMINAL_PROMPT": "0", "GIT_EDITOR": "true", "GIT_AUTHOR_NAME": "Sam Demo", "GIT_AUTHOR_EMAIL": "sam@example.com",
    "GIT_COMMITTER_NAME": "Sam Demo", "GIT_COMMITTER_EMAIL": "sam@example.com",
}


def run(*args, cwd=None, stdin=None, check=True):
    done = subprocess.run(args, cwd=cwd or repo, env=env, input=stdin, capture_output=True, text=True, timeout=180)
    if check and done.returncode != 0:
        sys.exit("failed: %s\n%s%s" % (" ".join(args), done.stdout, done.stderr))
    return done.stdout.strip()


def git(*args, **kw):
    return run("git", *args, **kw)


def write(name, text):
    with open(os.path.join(repo, name), "w") as f:
        f.write(text)


class Session:
    """A Claude Code transcript that grows line by line, as the agent writes it."""

    def __init__(self, sid, path, agent=None):
        self.sid, self.path, self.agent, self.n = sid, path, agent, 0
        os.makedirs(os.path.dirname(path), exist_ok=True)

    def line(self, kind, message, extra=None):
        self.n += 1
        uuid = lambda n: "%s-%012d" % (self.sid[:23], n) if not self.agent else "%s-%012d" % (self.agent[:8] + self.sid[8:23], n)
        d = {"parentUuid": None if self.n == 1 else uuid(self.n - 1), "isSidechain": bool(self.agent), "type": kind,
             "message": message, "uuid": uuid(self.n),
             "timestamp": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z",
             "userType": "external", "entrypoint": "cli", "cwd": repo, "sessionId": self.sid, "version": "2.1.356", "gitBranch": "main"}
        if self.agent:
            d["agentId"] = self.agent
        d.update(extra or {})
        with open(self.path, "a") as f:
            f.write(json.dumps(d) + "\n")
        time.sleep(0.8)  # a session takes time; without this every step has the same second

    def assistant(self, content):
        self.line("assistant", {"model": "claude-opus-5-6", "id": "msg_%s_%d" % (self.sid[:8], self.n), "type": "message",
                                "role": "assistant", "content": content, "stop_reason": None,
                                "usage": {"input_tokens": 900 + 37 * self.n, "cache_creation_input_tokens": 0,
                                          "cache_read_input_tokens": 4000, "output_tokens": 60 + 11 * self.n}})

    def user(self, text):
        self.line("user", {"role": "user", "content": text})

    def say(self, text):
        self.assistant([{"type": "text", "text": text}])

    def tool(self, name, tool_input, result, extra=None):
        tid = "toolu_%s_%d" % (self.sid[:6], self.n)
        self.assistant([{"type": "tool_use", "id": tid, "name": name, "input": tool_input}])
        self.line("user", {"role": "user", "content": [{"tool_use_id": tid, "type": "tool_result", "content": result}]},
                  {"toolUseResult": extra or {"stdout": result, "stderr": "", "interrupted": False, "isImage": False}})

    def read(self, name):
        text = open(os.path.join(repo, name)).read()
        self.tool("Read", {"file_path": os.path.join(repo, name)}, text,
                  {"type": "text", "file": {"filePath": os.path.join(repo, name), "content": text}})

    def edit(self, name, text):
        old = open(os.path.join(repo, name)).read() if os.path.exists(os.path.join(repo, name)) else ""
        write(name, text)
        path = os.path.join(repo, name)
        if old:
            self.tool("Edit", {"file_path": path, "old_string": old, "new_string": text}, "The file %s has been updated." % path,
                      {"filePath": path, "oldString": old, "newString": text, "structuredPatch": []})
        else:
            self.tool("Write", {"file_path": path, "content": text}, "File created.",
                      {"type": "create", "filePath": path, "content": text, "structuredPatch": []})

    def bash(self, command, output, description="Run"):
        self.tool("Bash", {"command": command, "description": description}, output)

    def commit(self, message):
        """The agent commits: the call is in the transcript before Git runs, the answer after."""
        tid = "toolu_%s_c%d" % (self.sid[:6], self.n)
        command = "git add -A && git commit -m %s" % json.dumps(message)
        self.assistant([{"type": "tool_use", "id": tid, "name": "Bash", "input": {"command": command, "description": "Commit"}}])
        git("add", "-A")
        git("commit", "-q", "-m", message)
        out = "[main %s] %s" % (git("rev-parse", "--short", "HEAD"), message)
        self.line("user", {"role": "user", "content": [{"tool_use_id": tid, "type": "tool_result", "content": out, "is_error": False}]},
                  {"toolUseResult": {"stdout": out, "stderr": "", "interrupted": False, "isImage": False}})


def hook_command(event):
    settings = json.load(open(os.path.join(home, ".claude", "settings.json")))
    return settings["hooks"][event][0]["hooks"][0]["command"]


def event(name, session, **more):
    d = {"session_id": session.sid, "transcript_path": session.path, "cwd": repo, "hook_event_name": name}
    d.update(more)
    run("sh", "-c", hook_command(name), stdin=json.dumps(d))


def settle():
    # Hooks may have started a background drain. Make the next read a barrier,
    # including after an amend, before writing any more synthetic events.
    deadline = time.monotonic() + 180
    while True:
        run(binary, "drain")
        if not json.loads(run(binary, "show", "HEAD", "--json"))["queueNotRead"]:
            return
        if time.monotonic() >= deadline:
            sys.exit("the event queue did not settle")
        time.sleep(0.25)


CACHE_1 = '''"""A small cache that forgets the entry used least recently."""
from collections import OrderedDict


class Cache:
    def __init__(self, size):
        self.size = size
        self.items = OrderedDict()

    def get(self, key):
        if key not in self.items:
            return None
        self.items.move_to_end(key)
        return self.items[key]

    def put(self, key, value):
        self.items[key] = value
        self.items.move_to_end(key)
        if len(self.items) >= self.size:
            self.items.popitem(last=False)
'''
CACHE_2 = CACHE_1.replace("if len(self.items) >= self.size:", "if len(self.items) > self.size:")
TEST_2 = '''from cache import Cache


def test_a_full_cache_keeps_as_many_entries_as_its_size():
    cache = Cache(2)
    cache.put("a", 1)
    cache.put("b", 2)
    assert cache.get("a") == 1
    assert cache.get("b") == 2


def test_the_entry_used_least_recently_goes_first():
    cache = Cache(2)
    cache.put("a", 1)
    cache.put("b", 2)
    cache.get("a")
    cache.put("c", 3)
    assert cache.get("b") is None
    assert cache.get("a") == 1
'''
CACHE_3 = '''"""A small cache that forgets the entry used least recently, and every entry after a time."""
import time
from collections import OrderedDict


class Cache:
    def __init__(self, size, ttl=None, clock=time.monotonic):
        self.size = size
        self.ttl = ttl
        self.clock = clock
        self.items = OrderedDict()

    def get(self, key):
        if key not in self.items:
            return None
        value, stored = self.items[key]
        if self.ttl is not None and self.clock() - stored > self.ttl:
            del self.items[key]
            return None
        self.items.move_to_end(key)
        return value

    def put(self, key, value):
        self.items[key] = (value, self.clock())
        self.items.move_to_end(key)
        if len(self.items) > self.size:
            self.items.popitem(last=False)
'''
TEST_TTL = '''from cache import Cache


def test_an_entry_is_gone_after_its_time():
    now = [0.0]
    cache = Cache(2, ttl=10, clock=lambda: now[0])
    cache.put("a", 1)
    now[0] = 9.0
    assert cache.get("a") == 1
    now[0] = 11.0
    assert cache.get("a") is None


def test_without_a_time_nothing_expires():
    now = [0.0]
    cache = Cache(2, clock=lambda: now[0])
    cache.put("a", 1)
    now[0] = 1e9
    assert cache.get("a") == 1
'''

# 1. The repository, with a first commit by hand, a bare remote, and gitregister.
os.makedirs(repo)
remote = os.path.join(world, "remote.git")
git("init", "-q", "--bare", "-b", "main", remote, cwd=world)
git("init", "-q", "-b", "main", repo, cwd=world)
repo = os.path.realpath(repo)
git("remote", "add", "origin", remote)
write("cache.py", CACHE_1)
write("README.md", "# tinycache\n\nA small cache.\n")
git("add", "-A")
git("commit", "-q", "-m", "A cache that forgets the entry used least recently")
print(run(binary, "init"))

# 2. A session that finds a bug, fixes it and commits.
A = Session("3f2a9c1e-7b64-4d10-9a55-0c1d2e3f4a5b", os.path.join(projects, "3f2a9c1e-7b64-4d10-9a55-0c1d2e3f4a5b.jsonl"))
A.user("The cache loses an entry too early: with size 2 it only ever keeps one. Find the bug, fix it, add tests and commit.")
event("SessionStart", A, source="startup")
A.say("I'll read the cache first.")
A.read("cache.py")
A.say("`put` evicts when the number of entries is equal to the size, so a cache of size 2 drops to one entry on the second "
      "`put`. The comparison should be `>`. I'll fix it and add two tests: one for the size, one for the order of eviction.")
A.edit("cache.py", CACHE_2)
A.edit("test_cache.py", TEST_2)
A.bash("python3 -m pytest -q", "..                                                                       [100%]\n2 passed in 0.01s", "Run the tests")
A.commit("Keep as many entries as the size says")
A.say("Fixed: `put` compared with `>=` and evicted one entry too early. Two tests cover the size and the eviction order; both pass.")
event("Stop", A, stop_hook_active=False)
event("SessionEnd", A, reason="prompt_input_exit")
settle()

# 3. A session that gives the tests to a sub-agent, and whose output holds a token.
B = Session("8d4e2b7a-1c93-4f08-b6a1-5e6f7a8b9c0d", os.path.join(projects, "8d4e2b7a-1c93-4f08-b6a1-5e6f7a8b9c0d.jsonl"))
B.user("Entries should expire after a time that the caller chooses. Add that, let a sub-agent write the tests, and push when it is green.")
event("SessionStart", B, source="startup")
B.say("I'll add an optional `ttl` and a clock that tests can replace, and hand the tests to a sub-agent.")
B.read("cache.py")
B.edit("cache.py", CACHE_3)
agent = "a1b2c3d4e5f60718"
S = Session(B.sid, os.path.join(projects, B.sid, "subagents", "agent-%s.jsonl" % agent), agent)
S.user("Write tests for the new `ttl` of `Cache` in test_ttl.py. Use the `clock` argument; do not sleep.")
S.say("I'll read the cache and write two tests with a clock that the test moves.")
S.read("cache.py")
S.edit("test_ttl.py", TEST_TTL)
S.bash("python3 -m pytest -q test_ttl.py", "..                                                                       [100%]\n2 passed in 0.01s", "Run the tests")
S.say("Two tests in test_ttl.py: an entry is gone after its time, and nothing expires without one. Both pass.")
event("SubagentStop", B, stop_hook_active=False, agent_id=agent, agent_type="general-purpose", agent_transcript_path=S.path)
B.tool("Agent", {"description": "Tests for the ttl", "subagent_type": "general-purpose", "prompt": "Write tests for the new `ttl` of `Cache` in test_ttl.py."},
       "Two tests in test_ttl.py; both pass.")
B.bash("python3 -m pytest -q", "....                                                                     [100%]\n4 passed in 0.02s", "Run all tests")
token = "glpat-" + "Dem0Only" + "N0tARealT0ken" + "x7"
B.bash("git remote -v", "origin\thttps://oauth2:%s@gitlab.example.com/sam/tinycache.git (fetch)\norigin\thttps://oauth2:%s@gitlab.example.com/sam/tinycache.git (push)" % (token, token),
       "Where does a push go")
B.commit("Entries expire after a time")
B.say("Done: `Cache(size, ttl=...)` forgets an entry after `ttl` seconds; the sub-agent's two tests and the two older ones pass. "
      "The remote's URL holds a token in clear text; you may want a credential helper instead.")
event("Stop", B, stop_hook_active=False)
event("SessionEnd", B, reason="prompt_input_exit")
settle()

# 4. The person rewords the agent's commit, and adds one by hand.
git("commit", "-q", "--amend", "-m", "Entries expire after a time that the caller chooses")
settle()
write("README.md", "# tinycache\n\nA small cache.\n\n    cache = Cache(100, ttl=60)\n")
git("add", "-A")
git("commit", "-q", "-m", "README: how to make a cache")
settle()

with open(os.path.join(world, "env.sh"), "w") as f:
    f.write("# source this file: the demo's own HOME and Git settings, so that nothing of yours is read or changed\n")
    for key in sorted(env):
        if key != "PATH":
            f.write("export %s=%s\n" % (key, shlex.quote(env[key])))
    f.write("export PATH=%s:\"$PATH\"\n" % shlex.quote(os.path.dirname(binary)))
    f.write("cd %s\n" % shlex.quote(repo))
print("\nready: . %s" % shlex.quote(os.path.join(world, "env.sh")))
