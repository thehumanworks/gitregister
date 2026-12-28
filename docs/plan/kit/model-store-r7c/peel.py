"""For a change and a world: which promises fail, and after how many states each. Runs with all promises, takes the one that fails out,
and runs again until none is left. usage: peel.py <file with PEEL>.py <out> [<name>...]"""
import contextlib, importlib.util, io, re, sys
import run as running
spec = importlib.util.spec_from_file_location("peels", sys.argv[1]); m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
out = sys.argv[2]
for name in sys.argv[3:] or list(m.PEEL):
    x = m.PEEL[name]; inv, props = list(x["inv"]), list(x["props"]); found = []; states = "?"
    base = x.get("base", "Store.b.tla")
    while inv or props:
        said = io.StringIO()
        with contextlib.redirect_stdout(said):
            log = running.run("P-" + name, base=base, module=x.get("module", "Store"), worlds=x["worlds"], change=x["change"], inv=inv, props=props, extra=x.get("extra", ""), deadlock=x.get("deadlock", True))
        line = said.getvalue().strip()
        hit = re.search(r"Invariant (\w+) is violated|Action property (\w+) is violated", line)
        if not hit:
            states = re.search(r"([\d,]+) states", line); states = states.group(1) if states else line
            if "No error" not in line: found.append("?? " + line)
            break
        promise = hit.group(1) or hit.group(2)
        found.append(f"{promise} {re.search(r'trace (\d+)', line).group(1)}")
        (inv if promise in inv else props).remove(promise)
    with open(out, "a") as f: f.write(f"{name}: {', '.join(found) or 'NOTHING FAILS'} | the others hold in {states}\n")
with open(out, "a") as f: f.write("== end\n")
