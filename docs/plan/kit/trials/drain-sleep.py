"""M3-22, trial 4. In the pinned shell run python3 -I docs/plan/kit/trials/drain-sleep.py."""

import json
import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory
import time


HERE = Path(__file__).resolve().parent
ROOT = Path.cwd()
FIXTURE = ROOT / "crates/adapters/tests/fixtures/claude-code/2.1.356/main.jsonl"
SESSION = "5b1e6f0a-1c2d-4e3f-8a9b-0c1d2e3f4a5b"


def adapter():
    """Forward today's RealHost methods, changing only locks, the clock and the Git barrier."""
    helpers = (ROOT / "crates/cli/tests/cli/machines.rs").read_text()
    for name in ("unsupported", "of_lock"):
        yield re.search(r"(?ms)^(?:pub )?fn " + name + r"\(.*?^}", helpers).group()
    for trait, path in (("Host", "host/src/real.rs"), ("Machine", "cli/src/machine.rs")):
        code = (ROOT / "crates" / path).read_text()
        methods = code.split(f"impl {trait} for RealHost {{")[1].split("\n}")[0]
        yield f"impl {trait} for Trial {{"
        for signature, name, params in re.findall(
            r"(?ms)^    (fn (\w+)\((.*?)\)[^{]*?)\{", methods
        ):
            args = ", ".join(re.findall(r"(\w+): ", params))
            body = f"self.real.{name}({args})"
            if name == "try_lock":
                body = (
                    'if path.ends_with(".wait") { self.real.try_lock(path) } '
                    "else { unsupported(&mut self.real, path) }"
                )
            if name == "now":
                body += " + self.offset"
            if name in ("git", "git_with_a_person", "git_into"):
                body = "self.before_git(args); " + body
            yield signature + "{ " + body + " }"
        yield "}"


def build(directory):
    # Use Cargo's actual output paths even if another build left libraries in target.
    messages = subprocess.check_output([
        "cargo", "build", "-p", "gitregister", "--bin", "gitregister",
        "--locked", "--offline", "--message-format=json-render-diagnostics",
    ])
    libraries = {}
    binary = None
    for message in map(json.loads, messages.splitlines()):
        if message["reason"] != "compiler-artifact":
            continue
        name = message["target"]["name"]
        if name == "gitregister":
            binary = message["executable"]
        if name in ("register_cli", "register_host"):
            libraries[name], = (p for p in message["filenames"] if p.endswith(".rlib"))
    assert binary and len(libraries) == 2
    shim = directory / "adapter.rs"
    shim.write_text("\n".join(adapter()))
    driver = directory / "trial"
    args = ["rustc", "--edition=2024", "-C", "panic=abort", "-C", "codegen-units=1",
            "-L", "dependency=" + str(Path(libraries["register_cli"]).parent)]
    for name, library in libraries.items():
        args.extend(["--extern", f"{name}={library}"])
    subprocess.run([*args, HERE / "drain-sleep.rs", "-o", driver], check=True,
                   env={**os.environ, "TRIAL_ADAPTER": str(shim)})
    return binary, driver


def run_pair(directory, binary, driver, minutes):
    repo = directory / "repo"
    repo.mkdir()
    home = directory / "home"
    transcript = home / ".claude/projects/p/s.jsonl"
    transcript.parent.mkdir(parents=True)
    transcript.write_bytes(FIXTURE.read_bytes())
    register = repo / ".git/register"
    state = register / "state"
    env = dict(PATH=os.environ["PATH"], HOME=str(home), LC_ALL="C",
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
               TRIAL_DIR=str(directory))

    def command(*args, data=b"", **extra):
        result = subprocess.run(args, cwd=repo, input=data, env={**env, **extra},
                                capture_output=True, check=True, timeout=30)
        return result.stdout

    def hook(name, offset):
        event = dict(session_id=SESSION, transcript_path=str(transcript),
                     cwd=str(repo), hook_event_name=name)
        output = command(driver, "hook", "agent", "claude-code",
                         data=json.dumps(event).encode(), TRIAL_FIRST=str(int(name == "Stop")),
                         TRIAL_OFFSET_NS=str(offset * 60 * 10**9))
        assert not output

    def wait(name):
        deadline = time.monotonic() + 30
        path = directory / name
        while time.monotonic() < deadline:
            if path.is_file():
                return tuple(map(int, path.read_text().split()))
            time.sleep(0.01)
        raise TimeoutError(f"waiting for {name}")

    def snapshot():
        sessions = list((state / "sessions").glob("*"))
        assert len(sessions) <= 1
        phase = json.loads(sessions[0].read_text())["phase"] if sessions else None
        assert not any((register / "events/failed").glob("*"))
        queued = sum(path.is_file() for path in (register / "events").glob("*"))
        announcements = list((state / "drains").glob("*"))
        assert all(path.is_dir() for path in announcements)
        return phase, queued, len(announcements)

    command("git", "init", "-q", "-b", "main")
    command(binary, "init")
    hook("Stop", 0)
    pid, = wait("held")
    try:
        assert snapshot() == (None, 1, 1)
        old, = (state / "drains").glob("*")
        hook("SessionEnd", minutes)
        second, skew, status = wait("second")
        assert pid != second and skew == minutes * 60 * 10**9 and status == 0
        assert not (directory / "first").exists()
        assert snapshot() == (("end", 0, 0) if minutes else (None, 2, 1))
        assert old.exists() == (minutes == 0)
        if minutes:
            saved, = (state / "sessions").glob("*")
            picture = saved.read_bytes(), saved.stat().st_ino
    finally:
        (directory / "resume").touch()

    assert wait("first") == (pid, 0, 0)
    assert snapshot() == ("end", 0, 0)
    if minutes:
        assert picture == (saved.read_bytes(), saved.stat().st_ino)
    refs = command("git", "--git-dir=" + str(register / "store.git"), "for-each-ref",
                   "--format=%(refname)", "refs/register/sessions")
    assert len(refs.splitlines()) == 1
    log = register / "log"
    if minutes:
        assert "drain-write" in log.read_text()
    else:
        assert not log.exists() or not log.read_bytes()
    saved, = (state / "sessions").glob("*")
    session = json.loads(saved.read_text())
    assert session["native"] == SESSION and session["provider"] == "claude-code"
    assert minutes * 60 <= session["last"] - session["first"] <= minutes * 60 + 60


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Python assertions must be enabled")
    with TemporaryDirectory(prefix="gitregister-driver-") as work:
        binary, driver = build(Path(work))
        for minutes in (61, 0):
            for _ in range(20):
                with TemporaryDirectory(prefix="gitregister-sleep-") as trial:
                    run_pair(Path(trial), binary, driver, minutes)
            print(f"PASS {minutes} minutes, 20 rounds", flush=True)
