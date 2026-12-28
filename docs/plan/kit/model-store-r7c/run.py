"""Runs TLC on a changed copy of a model, in this scratch directory. One at a time.
usage: run.py <file with variants>.py <variant>...
A variant: dict(base=<file>, module=<name>, worlds=<TLA+>, change=[(old, new)], check=[names of invariants], steps=[...], live=[...], extra=<TLA+>, deadlock=bool)
"""
import fcntl, importlib.util, os, re, shutil, signal, subprocess, sys, tempfile, time
HERE = os.path.dirname(os.path.abspath(__file__))
COPY = "/Users/tomas/experiments/gitregister/.work/model-store"
MARK = "\n============================================================================="

def run(name, base, module="Announce", worlds=None, change=(), inv=(), props=(), extra="", deadlock=True, constants="", timeout=1800, show=False):
    text = open(f"{HERE}/{base}").read()
    if "MODULE" not in text:
        text = f"------------------------------ MODULE {module} ------------------------------\n" + text
    for old, new in change:
        if text.count(old) != 1:
            raise SystemExit(f"{name}: found {text.count(old)} times: {old!r}")
        text = text.replace(old, new)
    if text.count(MARK) != 1:
        raise SystemExit("no end")
    if worlds is not None:
        extra += f"\nTried == {worlds}"
    text = text.replace(MARK, f"\n{extra}{MARK}", 1)
    place = f"{HERE}/variants/{name}"
    os.makedirs(place, exist_ok=True)
    open(f"{place}/{module}.tla", "w").write(text)
    cfg = ("CONSTANTS\n  Worlds <- Tried\n" if worlds is not None else "") + constants + "SPECIFICATION Spec\n"
    cfg += "".join(f"INVARIANT {x}\n" for x in inv) + "".join(f"PROPERTY {x}\n" for x in props)
    if not deadlock:
        cfg += "CHECK_DEADLOCK FALSE\n"          # only here
    open(f"{place}/{module}.cfg", "w").write(cfg)
    turn = open("/Users/tomas/experiments/gitregister/.work/_scratch/model-store/round7b/tlc.lock", "w"); fcntl.flock(turn, fcntl.LOCK_EX)
    while True:                                   # one TLC of this copy at a time
        ps = subprocess.run(["ps", "-axo", "command="], capture_output=True, text=True).stdout
        if "model-store/scripts/qa/tla.sh" not in ps:
            break
        time.sleep(3)
    if shutil.disk_usage(HERE).free < 5 * 2**30:      # TLC writes its states to disk: with a full one a run is no evidence
        raise SystemExit(f"{name}: less than 5 GB free, not run")
    start = time.time()
    java = tempfile.mkdtemp(prefix="tlc-java-", dir="/private/tmp/claude-501/s/316734722964/scratchpad")
    child = subprocess.Popen(["scripts/qa/tla.sh", "one", f"{place}/{module}.tla", f"{module}.cfg"], cwd=COPY, stdout=subprocess.PIPE,
                             env={**os.environ, "JAVA_TOOL_OPTIONS": f"-Djava.io.tmpdir={java}"},
                             stderr=subprocess.STDOUT, text=True, start_new_session=True)
    def stop(*_):
        tree, below = {}, [child.pid]
        for line in subprocess.run(["ps", "-axo", "pid=,ppid="], capture_output=True, text=True).stdout.splitlines():
            pid, parent = map(int, line.split())
            tree.setdefault(parent, []).append(pid)
        for pid in below:
            below += tree.get(pid, [])
        for pid in reversed(below):
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
        shutil.rmtree(java, ignore_errors=True)
        raise SystemExit(f"{name}: stopped")
    signal.signal(signal.SIGTERM, stop); signal.signal(signal.SIGALRM, stop); signal.alarm(timeout)
    out = child.communicate()[0]
    signal.alarm(0)
    shutil.rmtree(java, ignore_errors=True)
    open(f"{place}/log", "w").write(out)
    what = re.findall(r"^(?:Error: )?(Invariant \w+ is violated|Action property \w+ is violated|Temporal propert[^\n]* violated|Deadlock reached)", out, re.M)
    what += re.findall(r"No error has been found", out)
    if not what:
        what = [x for x in re.findall(r"Error: [^\n]*", out) if not re.match(r"Error: The (behavior|following behavior)", x)][:3]
    trace = len(re.findall(r"^State \d+:", out, re.M))
    states = re.findall(r"([\d,]+) distinct states found", out)
    depth = re.findall(r"depth of the complete state graph search is (\d+)", out)
    end = " (goes back)" if "Back to state" in out else " (stays)" if "Stuttering" in out else ""
    print(f"{name}: {'; '.join(what) or 'exit ' + str(child.returncode)}; trace {trace}{end}; {states[-1] if states else '?'} states, depth {depth[-1] if depth else '-'}, {time.time() - start:.0f} s", flush=True)
    return out

if __name__ == "__main__":
    spec = importlib.util.spec_from_file_location("variants", os.path.abspath(sys.argv[1]))
    variants = importlib.util.module_from_spec(spec); spec.loader.exec_module(variants)
    names = sys.argv[2:] or list(variants.ALL)
    for name in names:
        run(name, **variants.ALL[name])
