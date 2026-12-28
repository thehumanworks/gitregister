import subprocess, sys, re, time, os
ROOT = os.path.dirname(os.path.abspath(__file__)) + "/tree/"
LOGS = ROOT + "../breaks/"; os.makedirs(LOGS, exist_ok=True)
H="crates/host/src/"; C="crates/cli/src/"
IX=H+"store_io/index.rs"; LO=H+"store_io/leftovers.rs"; RF=H+"store_io/refs.rs"; RE=H+"real.rs"; ER=H+"store_io/error.rs"; UR=H+"store_io/unreferenced.rs"
RP=C+"repair.rs"; RL=C+"repair/leftovers.rs"; CA=C+"repair/caches.rs"; CP=C+"repair/captures.rs"; DC=C+"doctor/checks.rs"
B = {
 "repair-tries-once": (LO, "self.with_indexes(swept, others, Giver::Repair)", "self.with_indexes(swept, others, Giver::Other)"),
 "content-unread": (IX, "        self.each(&objects, &mut |_, content| is_whole &= content.is_some())?;\n", "        let _ = &objects; is_whole &= true;\n"),
 "missing-passes": (IX, "let objects: Option<Vec<Object>> = self.measure(&ids)?.into_iter().collect();", "let objects: Option<Vec<Object>> = Some(self.measure(&ids)?.into_iter().flatten().collect());"),
 "walk-status": (IX, ".filter(|_| output.status == 0)\n        else {\n            return Ok(false);", ".filter(|_| true)\n        else {\n            return Ok(false);"),
 "second-in-store": (IX, "[&[NOWHERE, command, &format], &rest[..]]", "[&[command, &format], &rest[..]]"),
 "no-format": (IX, "[&[NOWHERE, command, &format], &rest[..]]", "[&[NOWHERE, command], { let _ = &format; &rest[..] }]"),
 "second-look": (IX, "Ok(output) if output.status == 0 => match self.gc_beside(others) {", "Ok(output) if output.status == 0 => match Ok::<Option<String>, StoreError>(None) {"),
 "first-look": (IX, "        if let Some(file) = self.gc_beside(others)? {\n            return Ok(Made::Not(WhyNot::GcAtWork(file)));\n        }\n", ""),
 "failed-goes": (IX, "|pack: &Unindexed| matches!(pack.why, WhyNot::Refused(_));", "|pack: &Unindexed| !matches!(pack.why, WhyNot::GcAtWork(_));"),
 "temporary-stays": (IX, "        let _ = self.host.remove_file(&temporary);\n", ""),
 "head-any": (RF, "            None => return Ok(None),\n        }\n        Ok((!is_broken)", "            None => {}\n        }\n        Ok((!is_broken)"),
 "doctor-more": (DC, "count => format!(\" (and {} more)\", count.saturating_sub(1)),\n        };\n        named.push_str(&format!(\n            \"; the pack", "_ => String::new(),\n        };\n        named.push_str(&format!(\n            \"; the pack"),
}
HO="cargo test -p register-host --test store -- index leftovers unreferenced commands"
LK="cargo test -p register-host --test host -- lock"
CL="cargo test -p gitregister --test cli -- repair:: doctor:: purge::left purge::gc purge::lockless"
def tests(p): return {RE:LK+" && "+HO+" && "+CL}.get(p, CL if p.startswith(C) else HO+" && "+CL)
def run(cmd): return subprocess.run(["env","-u","TMPDIR","nix","develop","-c","sh","-c",cmd], cwd=ROOT, capture_output=True, text=True)
def say(name, done, start):
    out = done.stdout + done.stderr; open(f"{LOGS}{name}.log","w").write(out)
    failed = sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED", out, re.M)))
    kind = "NO BUILD" if "could not compile" in out else ("caught" if failed else ("NOT CAUGHT" if done.returncode == 0 else f"ENDED {done.returncode}"))
    res = re.findall(r"^test result: .*", out, re.M)
    print(f"{name}: {kind} {len(failed)} {failed[:4]} {int(time.time()-start)}s {[r[13:45] for r in res]}", flush=True)
names=sys.argv[1:] or ["base"]+list(B)
for name in names:
    if os.path.exists(ROOT+"../stop"): print("stopped"); break
    start=time.time()
    if name=="base": say(name, run(LK+" && "+HO+" && "+CL), start); continue
    path, old, new = B[name]; text=open(ROOT+path).read()
    if text.count(old)!=1: print(f"{name}: PATTERN {text.count(old)}", flush=True); continue
    open(ROOT+path,"w").write(text.replace(old,new))
    try: done=run(tests(path))
    finally: open(ROOT+path,"w").write(text)
    say(name, done, start)
print("exit done", flush=True)
