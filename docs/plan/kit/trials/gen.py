# Writes or extends a synthetic Claude Code transcript. gen.py <file> <session id> <cwd> <step> [arg]
import json, sys, datetime
path, sid, cwd, step = sys.argv[1:5]
arg = sys.argv[5] if len(sys.argv) > 5 else ""
def now():
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"
try:
    n = sum(1 for _ in open(path))
except FileNotFoundError:
    n = 0
def line(kind, message, extra=None):
    global n
    n += 1
    d = {"parentUuid": None if n == 1 else "00000000-0000-4000-8000-%012d" % (n - 1), "isSidechain": False, "type": kind,
         "message": message, "uuid": "00000000-0000-4000-8000-%012d" % n, "timestamp": now(), "userType": "external",
         "entrypoint": "cli", "cwd": cwd, "sessionId": sid, "version": "2.1.356", "gitBranch": "main"}
    d.update(extra or {})
    open(path, "a").write(json.dumps(d) + "\n")
def assistant(content):
    return {"model": "claude-opus-5-6", "id": "msg_%d" % n, "type": "message", "role": "assistant", "content": content,
            "stop_reason": None, "usage": {"input_tokens": 5, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0, "output_tokens": 20}}
if step == "prompt":
    line("user", {"role": "user", "content": arg})
    line("assistant", assistant([{"type": "text", "text": "I will do that."}]))
elif step == "write":
    line("assistant", assistant([{"type": "tool_use", "id": "toolu_w%d" % n, "name": "Write", "input": {"file_path": arg, "content": "x\n"}}]))
    line("user", {"role": "user", "content": [{"tool_use_id": "toolu_w%d" % (n - 1), "type": "tool_result", "content": "File created."}]},
         {"toolUseResult": {"type": "create", "filePath": arg, "content": "x\n", "structuredPatch": []}})
elif step == "bash-open":
    line("assistant", assistant([{"type": "tool_use", "id": "toolu_b", "name": "Bash", "input": {"command": arg, "description": "Commit"}}]))
elif step == "bash-close":
    line("user", {"role": "user", "content": [{"tool_use_id": "toolu_b", "type": "tool_result", "content": arg, "is_error": False}]},
         {"toolUseResult": {"stdout": arg, "stderr": "", "interrupted": False, "isImage": False}})
    line("assistant", assistant([{"type": "text", "text": "Done."}]))
