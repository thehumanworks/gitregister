import subprocess, sys, re, time, os
ROOT = os.path.dirname(os.path.abspath(__file__)) + "/tree/"
LOGS = ROOT + "../breaks/"; os.makedirs(LOGS, exist_ok=True)
H="crates/host/src/"; C="crates/cli/src/"
IX=H+"store_io/index.rs"; LO=H+"store_io/leftovers.rs"; RF=H+"store_io/refs.rs"; RE=H+"real.rs"; ER=H+"store_io/error.rs"; UR=H+"store_io/unreferenced.rs"
RP=C+"repair.rs"; RL=C+"repair/leftovers.rs"; CA=C+"repair/caches.rs"; CP=C+"repair/captures.rs"; DC=C+"doctor/checks.rs"
B = {
 "first-words": (IX, "        self.git(&args, b\"\")\n    }", "        let second = self.git(&args, b\"\")?;\n        Ok(if second.status == 0 { second } else { output })\n    }"),
 "person-tries-once": (LO, "self.with_indexes(swept, Others::Nobody, Giver::Repair)", "self.with_indexes(swept, Others::Nobody, Giver::Other)"),
 "last-object-only": (IX, "is_whole &= content.is_some()", "is_whole = content.is_some()"),
 "head-missing-passes": (IX, "        let Some(named) = self.everything_named()? else {\n            return Ok(false);", "        let Some(named) = self.everything_named()? else {\n            return Ok(true);"),
 "tags-left-out": (RF, "let ids = lines(&output).map(|line| Some(read_ref(line)?.1));\n        let ids: Option<Vec<CommitId>> = ids.collect();\n        let mut ids", "let ids = lines(&output).filter(|line| !line.starts_with(b\"refs/tags/\")).map(|line| Some(read_ref(line)?.1));\n        let ids: Option<Vec<CommitId>> = ids.collect();\n        let mut ids"),
 "broken-own-only": (RF, "name.starts_with(ALL_REFS));\n        let ids = lines(&output).map(|line| Some(read_ref(line)?.1));\n        let ids: Option<Vec<CommitId>> = ids.collect();\n        let mut", "name.starts_with(REFS));\n        let ids = lines(&output).map(|line| Some(read_ref(line)?.1));\n        let ids: Option<Vec<CommitId>> = ids.collect();\n        let mut"),
 "lock-not-lent": (RE, "true => Lent::Input(lock),\n                            false", "true => { drop(lock); Lent::Nothing }\n                            false"),
 "all-as-input": (RE, 'match args.contains(&"index-pack") && stdin.is_empty() {', "match stdin.is_empty() {"),
 "first-line": (IX, "    line.or(first).map(str::to_string)", "    let _ = line; first.map(str::to_string)"),
 "raw-words": (RL, "            cut_words(said)\n", "            said\n"),
 "failed-is-no-wait": (RL, "!matches!(pack.why, WhyNot::Refused(_));", "matches!(pack.why, WhyNot::GcAtWork(_));"),
 "refused-is-wait": (RL, "!matches!(pack.why, WhyNot::Refused(_));", "matches!(pack.why, _);"),
 "any-error-waits": (RP, "self.has_waiting && is_missing", "{ let _ = is_missing; self.has_waiting }"),
 "cache-goes": (CA, "                Ok(false) if place.has_waiting => {}\n", ""),
 "events-tried": (RP, "place.has_waiting && !seen.is_whole;", "false && !seen.is_whole;"),
 "all-valid": (CP, '        0 if found.waiting > 0 => "none is known to be wrong".to_string(),\n', ""),
 "until-swapped": (RL, "let until = match file == GC_LOCK {", "let until = match file != GC_LOCK {"),
 "doctor-order": (DC, "path(Leftover::GcLock).or_else(|| path(Leftover::GcPid))", "path(Leftover::GcPid).or_else(|| path(Leftover::GcLock))"),
 "doctor-one": (DC, "count => format!(\" (and {} more)\", count.saturating_sub(1)),", "_ => String::new(),"),
 "purge-words": (ER, "Run `git register repair`, which tries it in another way too. If that does not help and no other", "If no other"),
 "named-twice": (RP, "        Err(StoreError::PackWaits { .. }) if place.has_waiting => {}\n", ""),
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
