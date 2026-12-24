"""Writes thousand.jsonl and what FORMATS 5.1 and 5.2 say about it. Shares no code with the product.

Run it in this directory. No test runs it: the tests read the files.
"""

import json
from datetime import datetime, timedelta, timezone

START = datetime(2026, 9, 29, 17, 38, 18, tzinfo=timezone.utc)
LINKS = [
    "3f786850e387550fdab836ed7e6dc881de23001b",
    "89e6c98d92887913cadf06b2adb97f26cde4849b89e6c98d92887913cadf06b2",
]


def seconds(at):
    return int(at.timestamp())


def text(at):
    return at.strftime("%Y-%m-%dT%H:%M:%SZ")


lines = [{"gitregister": "transcript", "v": 1, "provider": "a", "session": "s", "cwd": "/w"}]
shown, edits, calls = [], [], []
counts = {"prompt": 0, "tool": 0, "response": 0, "step": 0}
tokens = 0
last = None
for number in range(2, 1001):
    at = START + timedelta(seconds=10 * number)
    kind = ["prompt", "tool", "tool", "response"][number % 4]
    if number % 100 == 99:
        kind = "step"
    counts[kind] += 1
    line = {"kind": kind, "at": text(at)}
    seen = {"id": str(number), "kind": kind, "at": text(at), "actor": None, "text": "", "tool": None, "subType": None}
    if kind == "tool" and number % 4 == 1:
        end = at + timedelta(seconds=3)
        command, result = f"make {number}", f"made {number}"
        line |= {"end": text(end), "tool": {"name": "Bash", "args": {"command": command}, "result": result, "status": "success"}, "shell": True}
        seen["tool"] = {"name": "Bash", "args": {"command": command}, "summary": None, "result": result, "status": "success"}
        calls.append({"start": seconds(at), "end": seconds(end), "cwd": "/w", "command": command, "output": []})
    elif kind == "tool":
        path = f"/w/{number % 7}.rs"
        line |= {"tool": {"name": "Edit", "status": "failure"}, "files": [path], "cwd": f"/w/{number % 3}"}
        seen["tool"] = {"name": "Edit", "args": None, "summary": None, "result": None, "status": "failure"}
        edits.append({"at": seconds(at), "path": path})
    else:
        line["text"] = seen["text"] = f"{kind} {number}"
        if kind != "prompt":
            line["tokens"] = number
        if kind == "response":
            tokens += number
    lines.append(line)
    if kind != "step":
        shown.append(seen)
        last = at

facts = {
    "session": "a:s",
    "parent": None,
    "provider": {"kind": "a", "agent": None, "client": None, "model": None, "version": None},
    "cwd": "/w",
    "started": seconds(START) + 20,
    "ended": seconds(last),
    "prompts": counts["prompt"],
    "responses": counts["response"],
    "tools": counts["tool"],
    "tokens": tokens,
    "otherLines": counts["step"],
    "edits": edits,
    "calls": calls,
    "directories": ["/w", "/w/0", "/w/1", "/w/2"],
    "partial": False,
    "title": "prompt 4",
    "prompt": {"start": "prompt 4", "bytes": 8},
}
view = {
    "contractVersion": 1,
    "id": "cf9f558cb6723c0b6f7851928e82ee8bcc33fc6467200384c7ae86e91eccabd0",
    "title": "prompt 4",
    "status": "finished",
    "statusLabel": "Finished",
    "provider": {"kind": "a", "label": "a", "agent": None, "model": None, "client": None, "version": None},
    "actor": None,
    "startedAt": text(START + timedelta(seconds=20)),
    "endedAt": text(last),
    "summary": None,
    "links": [{"type": "commit", "ref": ref, "title": None, "url": None} for ref in LINKS],
    # No gap is over 300 seconds, those over a hidden line too, so it is all of the time from first to last.
    "metrics": {"steps": len(shown), "tokens": tokens, "costUsd": None, "activeDurationMs": (seconds(last) - seconds(START) - 20) * 1000},
    "transcript": shown,
    "access": {"level": "full", "reason": "local", "transcriptAvailable": True, "redacted": []},
    "origin": {"adapter": "gitregister", "nativeId": "s", "url": None},
}
with open("thousand.jsonl", "w", encoding="utf-8", newline="\n") as out:
    out.writelines(json.dumps(line, separators=(",", ":")) + "\n" for line in lines)
for name, value in [("facts", facts), ("view", view)]:
    with open(f"thousand.{name}.json", "w", encoding="utf-8", newline="\n") as out:
        out.write(json.dumps(value).replace("}, {", "},\n{") + "\n")
