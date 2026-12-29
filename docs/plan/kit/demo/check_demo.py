"""Exercise the installed CLI, hooks and local Git transport with invented data only."""
import argparse
from contextlib import closing
import hashlib
import http.client
import json
import os
from pathlib import Path
import selectors
import shlex
import shutil
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit

PRIVATE = "claude-code:3f2a9c1e-7b64-4d10-9a55-0c1d2e3f4a5b"
SHARED = "claude-code:8d4e2b7a-1c93-4f08-b6a1-5e6f7a8b9c0d"
CHILD = SHARED + ".a1b2c3d4e5f60718"
MASK = b"[REDACTED:gitlab-token]"


def require(condition, message):
    if not condition:
        raise SystemExit("demo failed: " + message)


class Clone:
    def __init__(self, world, directory, home, tools, captures):
        self.repo = world / directory
        self.home = world / home
        self.home.mkdir(exist_ok=True)
        self.tools = tools
        self.captures = captures
        # No credentials, global hooks, Git directory overrides or configuration
        # inherited from the caller. Only a file transport can move objects.
        self.env = {
            "HOME": str(self.home), "TMPDIR": str(world / "tmp"),
            "PATH": str(tools) + os.pathsep + os.environ["PATH"],
            "GIT_CONFIG_GLOBAL": str(self.home / "gitconfig"), "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_ALLOW_PROTOCOL": "file", "GIT_TERMINAL_PROMPT": "0",
            "GIT_CEILING_DIRECTORIES": str(world), "LC_ALL": "C", "TZ": "UTC",
            "GIT_AUTHOR_NAME": "Sam Demo", "GIT_AUTHOR_EMAIL": "sam@example.com",
            "GIT_COMMITTER_NAME": "Sam Demo", "GIT_COMMITTER_EMAIL": "sam@example.com",
        }
        (self.home / "gitconfig").touch()

    def run(self, *args, expect=(0,), cwd=None, env=None, record=None):
        done = subprocess.run(args, cwd=cwd or self.repo, env=env or self.env,
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=180)
        if done.returncode not in expect:
            # Never echo a transcript or viewer key from a failed command.
            reason = done.stderr.decode(errors="replace").strip()[:300]
            raise SystemExit(f"demo failed: {' '.join(args)} returned {done.returncode}: {reason}")
        if record and self.captures:
            screen = self.captures / (record + ".txt")
            output = (done.stdout + done.stderr).decode(errors="replace").rstrip()
            screen.write_text(f"$ {shlex.join(args)}\n" +
                              output.replace(str(self.tools) + "/", "<bin>/") +
                              f"\n[status {done.returncode}]\n")
        return done.stdout

    def git(self, *args, **kwargs):
        return self.run("git", *args, **kwargs)

    def cli(self, *args, **kwargs):
        return self.git("register", *args, **kwargs)

    def read(self, *args, **kwargs):
        return json.loads(self.cli(*args, "--json", **kwargs))

    def show(self, rev):
        page = self.read("show", rev)
        require(not page["queueNotRead"], "unfinished drain")
        return page["commits"][0]

    def store(self, *args, **kwargs):
        return self.git("--git-dir=.git/register/store.git", *args, **kwargs)

    def unavailable(self, session, *args, record=None):
        page = self.cli("transcript", session, *args, expect=(2,), record=record)
        require(not page, "unexpected transcript on stdout")

    def session(self, session_id):
        refs = self.store("for-each-ref", "--format=%(refname)", "refs/register")
        names = [ref for ref in refs.decode().splitlines() if ref.endswith("/" + session_id)]
        require(names, "no stored session tree")
        return names[0]


def evidence(commit, key):
    session = next((s for s in commit["sessions"] if s["key"] == key), None)
    require(session, "missing link to " + key)
    tags = {tag for link in session["links"] for tag in link["evidence"]}
    require(tags, "missing link evidence")
    print(f'{commit["id"][:10]}  {key}  {", ".join(sorted(tags))}', flush=True)
    return session, tags


def check_viewer(author):
    with subprocess.Popen([author.tools / "gitregister", "serve", "--port", "0"],
                          cwd=author.repo, env=author.env, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as server:
        try:
            with selectors.DefaultSelector() as ready:
                ready.register(server.stdout, selectors.EVENT_READ)
                require(ready.select(timeout=60), "viewer failed to start")
                line = server.stdout.readline().decode().split()
            require(line, "viewer did not print its address")
            url = urlsplit(line[0])
            require(url.hostname == "127.0.0.1" and url.path != "/", "unexpected viewer address")
            for path in ["/", url.path]:
                with closing(http.client.HTTPConnection(url.hostname, url.port, timeout=60)) as client:
                    client.request("GET", path)
                    reply = client.getresponse()
                    body = reply.read()
                    if path == "/":
                        require(reply.status in (401, 403, 404), "viewer served an unkeyed request")
                    else:
                        require(reply.status == 200 and reply.getheader("Content-Type", "").startswith("text/html")
                                and b"Commits with sessions" in body and b"Entries expire after a time" in body,
                                f"viewer did not list the amended commit (HTTP {reply.status})")
        finally:
            server.terminate()
            try:
                server.wait(timeout=10)
            except subprocess.TimeoutExpired:
                server.kill()
    print("Viewer accepted its loopback key and refused an unkeyed request.", flush=True)


def check_comment(author, commit, private_id, shared_id):
    # The only API client on this PATH is a read-only fixture. The stand-in
    # rejects writes, Git cannot use HTTP, and the demo has no tokens.
    standins = author.home / "standins"
    standins.mkdir()
    for program in ("git", "git-register", "sh"):
        (standins / program).symlink_to(shutil.which(program, path=author.env["PATH"]))
    glab = standins / "glab"
    glab.write_text(f"#!{sys.executable} -I\ncommit = {commit!r}\n" + r'''
import json, sys
from pathlib import Path
from urllib.parse import unquote
if sys.argv[1:7] != ["api", "--hostname", "gitlab.invalid", "--method", "GET", "--include"]:
    sys.exit(1)
path = unquote(sys.argv[7].split("?")[0]).lstrip("/")
request = "projects/demo/tinycache/merge_requests/7"
pages = {
    "user": {"id": 23}, request: {"number": 7, "commits": 1},
    request + "/commits": [{"id": commit, "message": "Entries expire"}],
    request + "/notes": [],
}
with Path(__file__).with_suffix(".calls").open("a") as log:
    print(path, file=log)
print("HTTP/2.0 200 OK\r\nServer: offline\r\n\r\n" + json.dumps(pages[path]))
''')
    glab.chmod(0o700)
    author.git("remote", "add", "demo", "https://gitlab.invalid/demo/tinycache.git")
    try:
        author.git("config", "--local", "register.demo.forge", "gitlab")
        command = ("forge", "comment", "7", "--remote", "demo", "--dry-run")
        fixture = {**author.env, "PATH": str(standins)}
        reply = author.read(*command, env=fixture)
        require(reply["isDryRun"] and reply["action"] == "created", "comment preview")
        require(shared_id[:12] in reply["body"] and private_id[:12] not in reply["body"], "comment metadata")
        require("Entries should expire" not in reply["body"], "comment contained prompt text")
        require(any(p.endswith("/notes") for p in glab.with_suffix(".calls").read_text().splitlines()),
                "comment did not consult the stand-in")
        if author.captures:
            author.cli(*command, env=fixture, record="comment")
    finally:
        author.git("config", "--local", "--unset", "register.demo.forge")
        author.git("remote", "remove", "demo")
    print("forge comment --dry-run proposed one comment using the read-only GitLab stand-in.", flush=True)


def walk(world, tools, page):
    binary = tools / "gitregister"
    require(binary.is_file() and (tools / "git-register").is_file(), "both entry points are needed")
    setup = Path(__file__).with_name("setup_demo.py")
    subprocess.run([sys.executable, "-I", setup, binary, world], check=True,
                   stdout=subprocess.DEVNULL, timeout=900)
    captures = world / "screens" if page else None
    if captures:
        captures.mkdir()
    author = Clone(world, "tinycache", "home", tools, captures)
    peer = Clone(world, "teammate", "other-home", tools, captures)
    version = author.cli("--version", record="version")
    require(version == author.run(str(binary), "--version"), "entry points disagree")
    git_version = author.git("--version", record="git-version").decode().strip()
    print(version.decode().strip(), git_version, flush=True)
    with binary.open("rb") as program:
        digest = hashlib.file_digest(program, "sha256").hexdigest()
    print("gitregister binary SHA-256 " + digest, flush=True)
    if captures:
        (captures / "binary.sha256").write_text(digest)
    require(len(author.read("log")["commits"]) == 4, "expected four commits")
    first, tags = evidence(author.show("HEAD~2"), PRIVATE)
    require("tool-commit" in tags or any(t.startswith("files:") for t in tags), "commit evidence")
    amended = author.show("HEAD~1")
    second, tags = evidence(amended, SHARED)
    require("rewrite:amend" in tags, "amend lost its origin")
    require(not author.show("HEAD")["sessions"], "manual commit acquired an agent link")
    require(len(author.read("sessions")["sessions"]) >= 3, "sub-agent was not captured")
    author.cli("blame", "cache.py", record="blame")
    why = author.read("why", "cache.py:7")
    require(why["result"] in ("exact", "candidate"), "no attribution for line 7")
    print(f"Manual commit has no session. why cache.py:7 returned {why['result']}.", flush=True)
    check_viewer(author)
    transcript = author.read("transcript", SHARED)["transcript"]
    require(transcript, "expected a recorded transcript")
    snapshot = second["transcript"]["snapshot"]
    path = f"snapshots/{snapshot}/transcript"
    raw = author.store("cat-file", "blob", f"{author.session(second['id'])}:{path}")
    require(MASK in raw and b"glpat-" not in raw, "synthetic token was not redacted")
    private_path = f"snapshots/{first['transcript']['snapshot']}/transcript"
    private_obj = author.store("rev-parse", f"{author.session(first['id'])}:{private_path}").decode().strip()
    require(author.read("share", "origin")["level"] == "none", "sharing was on by default")
    if captures:
        author.git("log", "--oneline", record="commits")
        author.cli("log", record="log")
        author.cli("show", "HEAD~1", record="show")
        author.cli("why", "cache.py:7", record="why")
        author.cli("transcript", SHARED, record="text")
        (captures / "transcript.html").write_bytes(author.cli("transcript", SHARED, "--format", "html"))
    author.cli("private", PRIVATE, record="private")
    author.cli("private", CHILD, record="child")
    author.git("push", "-q", "origin", "main", record="push")
    author.cli("share", "origin", "ledger", record="ledger")
    author.cli("sync", "origin", record="sync")
    remote = world / "remote.git"
    peer.git("clone", "-q", "--no-local", str(remote), str(peer.repo), cwd=world, record="clone")
    peer.cli("init", "--no-agents", record="init")
    peer.cli("fetch", "origin", record="fetch")
    require(not peer.show("HEAD~2")["sessions"], "private session reached the peer")
    evidence(peer.show("HEAD~1"), SHARED)
    if captures:
        peer.cli("show", "HEAD~1", record="peer")
    peer.unavailable(PRIVATE, "--fetch", record="refused")
    peer.unavailable(SHARED, "--fetch", record="metadata")
    require(not author.git("ls-remote", "origin", "refs/register/sessions/*"), "ledger sent content")
    print("Ledger only. Peer sees the public link and can fetch neither transcript.", flush=True)
    author.cli("allow", SHARED, record="allow")
    author.cli("share", "origin", "all", record="all")
    require(author.read("sync", "origin", "--dry-run")["isDryRun"], "sync preview")
    author.cli("sync", "origin", record="send")
    refs = author.git("ls-remote", "origin", "refs/register/sessions/*", record="refs").decode()
    require(len(refs.splitlines()) == 1 and refs.strip().endswith("/" + second["id"]),
            "only the explicitly allowed parent may have a remote session ref")
    author.git("--git-dir=" + str(remote), "cat-file", "-e", private_obj, expect=(1,))
    peer.cli("fetch", "origin")
    peer.unavailable(PRIVATE, "--fetch", record="still-private")
    peer.unavailable(CHILD, "--fetch")
    peer.unavailable(SHARED)
    peer.cli("transcript", SHARED, "--fetch", record="received")
    received = peer.read("transcript", SHARED)["transcript"]
    require(received == transcript, "fetched transcript entries differ")
    peer_bytes = peer.store("cat-file", "blob", f"{peer.session(second['id'])}:{path}")
    require(raw == peer_bytes, "fetched transcript bytes differ")
    matched = (f"Private blob absent on remote. Peer fetched {len(raw)} matching redacted bytes "
               f"(SHA-256 {hashlib.sha256(raw).hexdigest()}).")
    print(matched, flush=True)
    if captures:
        (captures / "matched.txt").write_text(matched)
    result = peer.read("check", "--policy", "linked", "--policy", "transcripts", "HEAD~2..HEAD~1",
                       expect=(0, 1, 2))
    require(result["result"] == "holds" and result["policies"][1]["checked"] == 1,
            "linked + transcripts policies: " + str(result["policies"]))
    if captures:
        peer.cli("check", "--policy", "linked", "--policy", "transcripts", "HEAD~2..HEAD~1", record="check")
        peer.cli("verify", "--full", record="verify")
    for clone in [author, peer]:
        verify = clone.read("verify", "--full")
        require(all(verify[k]["result"] == "pass" for k in ("structure", "history")),
                "full verification failed for " + clone.repo.name)
        content = verify["content"]
        if clone is author:
            require(content["result"] == "pass" and content["transcripts"] >= 3, "author content")
        else:
            # A fetch keeps the remote session under its own remote ref. verify
            # checks local session heads. check --policy transcripts uses both.
            require(content["result"] == "not checked" and content["reason"] == "there is no transcript here"
                    and content["transcripts"] == 0 and content["problemCount"] == 0,
                    "unexpected verification of the peer's local session heads: " + str(content))
        clone.cli("status")
        clone.cli("doctor")
    print("Both ledgers passed structure and history. The author verified local transcripts. "
          "The peer's linked and transcripts policies hold for the remote copy.", flush=True)
    check_comment(author, amended["id"], first["id"], second["id"])
    require(author.read("purge", SHARED, "--dry-run")["isDryRun"], "purge preview")
    if captures:
        author.cli("purge", SHARED, "--dry-run", record="preview")
    purged = author.read("purge", SHARED, record="purged")
    require(purged["here"]["isRemoved"] and purged["remotes"][0]["result"] == "done", "purge")
    peer.cli("sync", "origin", record="tombstone")
    peer.unavailable(SHARED, "--fetch", record="gone")
    require(second["id"] not in author.git("ls-remote", "origin", "refs/register/sessions/*").decode(),
            "the purged ref survived")
    for clone in [author, peer]:
        clone.store("fsck", "--full", "--no-dangling")
    author.git("--git-dir=" + str(remote), "fsck", "--full", "--no-dangling")
    print("Purge removed the shared ref. Peer refused a new fetch. All three Git stores passed fsck.")
    if page:
        subprocess.run([sys.executable, "-I", Path(__file__).with_name("build_page.py"),
                        world, captures, page], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tools", type=Path, help="directory with gitregister and git-register")
    parser.add_argument("--page", type=Path, help="write a local walk-through to a new directory")
    args = parser.parse_args()
    if args.page and args.page.exists():
        parser.error("choose a new directory for the page")
    with tempfile.TemporaryDirectory(prefix="gitregister-demo-") as directory:
        walk(Path(directory).resolve(), args.tools.resolve(), args.page)
