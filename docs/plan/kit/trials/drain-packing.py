"""M3-23, acceptance 2 and 3. Run once per Git, with and without --damage."""

import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import random
import shlex
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import time


MIB = 1024 * 1024
SESSION = "5f0c2a9e-7b1d-4c3a-9e2f-000000000001"
OTHER = "5f0c2a9e-7b1d-4c3a-9e2f-000000000002"


def measure(root, git):
    """Forward Git unchanged. Keep the weights that a drain saw and the duration of gc."""
    helper = root / "measure.py"
    helper.write_text("""
import json, subprocess, sys, time
args = sys.argv[2:]
started = time.monotonic()
run = subprocess.run(args, stdout=subprocess.PIPE)
result = dict(seconds=round(time.monotonic() - started, 3), code=run.returncode)
if "count-objects" in args:
    result["counts"] = run.stdout.decode()
else:
    result["auto"] = "--auto" in args
with open(sys.argv[1], "a") as record:
    print(json.dumps(result), file=record)
sys.stdout.buffer.write(run.stdout)
sys.exit(run.returncode)
""")
    wrapper = root / "git"
    trace = root / "calls"
    trace.touch()
    forward = shlex.join([sys.executable, "-I", str(helper), str(trace), git])
    wrapper.write_text(f"""#!/bin/sh
case " $* " in
  *" count-objects "*|*" gc "*) exec {forward} "$@" ;;
  *) exec {shlex.quote(git)} "$@" ;;
esac
""")
    wrapper.chmod(0o700)
    return trace


def grow(transcript, repo, session, count, size):
    """Make different, short words so a repeated string cannot compress away the test."""
    rng = random.Random(count)
    letters = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 ."
    table = letters * 4
    with transcript.open("ab") as out:
        while out.tell() < size:
            words = bytearray(rng.randbytes(16384).translate(table))
            words[7::8] = b" " * 2048
            row = dict(type="user", sessionId=session, cwd=str(repo),
                       timestamp="2026-12-25T00:00:00.000Z", uuid=f"line-{out.tell()}",
                       message=dict(role="user", content=words.decode()))
            # Capture strips JSON whitespace. Measure the compact form from the start.
            out.write((json.dumps(row, separators=(",", ":")) + "\n").encode())


def weight(text):
    counts = dict(line.split(": ", 1) for line in text.splitlines() if ": " in line)
    return (int(counts["size"]) + int(counts["size-pack"])
            + 12 * int(counts["count"]) + 2048 * int(counts["packs"]))


def cut(root, store, oid):
    """Only the loose transcript blob of the other synthetic session in this fresh store."""
    objects = store / "objects"
    path = objects / oid[:2] / oid[2:]
    if (not path.is_relative_to(root) or path.resolve() != path
            or path.stat().st_uid != os.getuid() or path.stat().st_nlink != 1
            or any((objects / "pack").glob("*.pack"))
            or (objects / "info/alternates").exists()):
        raise RuntimeError("expected a single loose object in the temporary repository")
    # Git normally writes a loose object read-only, even for its creator.
    path.chmod(0o600)
    with path.open("r+b") as blob:
        blob.truncate(path.stat().st_size // 2)


def trial(root, binary, git, damage):
    repo = root / "repo"
    home = root / "home"
    project = home / ".claude/projects/p"
    repo.mkdir()
    project.mkdir(parents=True)
    register = repo / ".git/register"
    store = register / "store.git"
    note = register / "state/packed"
    log = register / "log"
    trace = measure(root, git)
    env = dict(HOME=str(home), LC_ALL="C", PATH=f"{root}:{os.environ['PATH']}",
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_ALLOW_PROTOCOL="file")

    def call(*args, data=b""):
        return subprocess.run(args, input=data, cwd=repo, env=env, stdout=subprocess.PIPE,
                              check=True, timeout=900).stdout.decode()

    def ask(*args):
        return call(git, "--git-dir", store, *args)

    def stop(session, turn, size):
        file = project / (session + ".jsonl")
        grow(file, repo, session, turn, size)
        event = dict(session_id=session, transcript_path=str(file), cwd=str(repo),
                     hook_event_name="Stop", stop_hook_active=False)
        trace.write_text("")
        call(binary, "hook", "agent", "claude-code", data=json.dumps(event).encode())
        # The detached drain holds the store lock across both measurements and gc.
        end = time.monotonic() + 900
        while time.monotonic() < end:
            time.sleep(0.2)
            if trace.stat().st_size:
                with (register / "lock").open("rb") as lock:
                    try:
                        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    except BlockingIOError:
                        continue
                    if not any(p.is_file() for p in (register / "events").rglob("*")):
                        return list(map(json.loads, trace.read_text().splitlines()))
        raise TimeoutError(f"drain did not settle after capture {turn}")

    def heads():
        refs = ask("for-each-ref", "--format=%(refname) %(objectname)", "refs/register/sessions")
        return dict(line.split() for line in refs.splitlines())

    print(call(git, "--version").strip(), "damage", damage,
          "binary", hashlib.sha256(binary.read_bytes()).hexdigest(), flush=True)
    call(git, "init", "-q", "-b", "main")
    call(binary, "init")
    # A needed object that no future event replaces. Only this blob is damaged.
    stop(OTHER, 0, 4096)
    ((other, protected),) = heads().items()
    (oid,) = [line.split()[2] for line in ask("ls-tree", "-r", other).splitlines()
              if line.endswith("/transcript")]
    assert int(ask("cat-file", "-s", oid)) > 4096
    last, previous, errors, attempts = 0, None, 0, 0
    print("turn store_KiB before_KiB after_KiB note_KiB gc_seconds gc_exit errors", flush=True)
    for turn in range(1, 11):
        calls = stop(SESSION, turn, 30 * MIB + (turn - 1) * 160 * 1024)
        current = heads()
        assert current.pop(other) == protected
        (head,) = current.values()
        assert head != previous
        previous = head
        sizes = [int(line.split()[3]) for line in ask("ls-tree", "-rl", head).splitlines()
                 if line.endswith("/transcript")]
        assert max(sizes) >= 30 * MIB + (turn - 1) * 160 * 1024
        looks = [weight(row["counts"]) for row in calls if "counts" in row]
        packs = [row for row in calls if "auto" in row]
        due = looks[0] - last > max(102400, last // 4)
        now = weight(ask("count-objects", "-v"))
        packed = json.loads(note.read_text())["kib"] if note.exists() else 0
        lines = log.read_text().splitlines() if log.exists() else []
        disk = int(call("du", "-sk", store).split()[0])
        gc = packs[0] if packs else {}
        print(turn, disk, looks[0], now, packed, gc.get("seconds", "-"),
              gc.get("code", "-"), len(lines), flush=True)
        assert looks[-1] == now and len(packs) == int(due)
        assert len(looks) == (3 if due else 1)
        assert packed == (now if due else min(now, last))
        if due:
            attempts += 1
            assert not gc["auto"] and (gc["code"] != 0) == damage
            errors += int(damage)
        assert len(lines) == errors and all(" drain-pack " in line for line in lines)
        last = packed
        if turn == 2 and damage:
            cut(root, store, oid)
    assert attempts and not any((register / "events/failed").glob("*"))
    if not damage:
        ask("fsck", "--full", "--no-dangling")
    print("completed", attempts, "pack attempts,", errors, "expected errors", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--damage", action="store_true")
    options = parser.parse_args()
    if not __debug__:
        raise RuntimeError("run without -O so that trial assertions are active")
    with TemporaryDirectory(prefix="packing-") as directory:
        trial(Path(directory).resolve(), options.binary.resolve(strict=True),
              shutil.which("git"), options.damage)
