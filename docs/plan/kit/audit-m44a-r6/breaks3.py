import subprocess, sys, re, time, os
ROOT = os.path.dirname(os.path.abspath(__file__)) + "/tree/"
LOGS = ROOT + "../breaks3/"; os.makedirs(LOGS, exist_ok=True)
H="crates/host/src/"; C="crates/cli/src/"
IX=H+"store_io/index.rs"; LO=H+"store_io/leftovers.rs"; RF=H+"store_io/refs.rs"; RE=H+"real.rs"; ER=H+"store_io/error.rs"; UR=H+"store_io/unreferenced.rs"
RP=C+"repair.rs"; RL=C+"repair/leftovers.rs"; CA=C+"repair/caches.rs"; CP=C+"repair/captures.rs"; DC=C+"doctor/checks.rs"
B = {
 "last-object-only": (IX, "is_whole &= content.is_some()", "is_whole = content.is_some()"),
 "content-unread": (IX, "        self.each(&objects, &mut |_, content| is_whole &= content.is_some())?;\n", "        let _ = &objects; is_whole &= true;\n"),
 "missing-passes": (IX, "let objects: Option<Vec<Object>> = self.measure(&ids)?.into_iter().collect();", "let objects: Option<Vec<Object>> = Some(self.measure(&ids)?.into_iter().flatten().collect());"),
 "walk-status": (IX, ".filter(|_| output.status == 0)\n        else {\n            return Ok(false);", ".filter(|_| true)\n        else {\n            return Ok(false);"),
 "named-fails-passes": (IX, "            Some(named) => self.can_read_all(&named)?,\n            None => false,\n        };\n        if is_whole", "            Some(named) => self.can_read_all(&named)?,\n            None => true,\n        };\n        if is_whole"),
 "first-words": (IX, "        self.git(&args, b\"\")\n    }", "        let second = self.git(&args, b\"\")?;\n        Ok(if second.status == 0 { second } else { output })\n    }"),
 "failed-is-no-wait": (RL, "let has_unindexed = !tidied.without_index.is_empty();", "let has_unindexed = tidied.without_index.iter().any(|pack| !matches!(pack.why, WhyNot::Failed));"),
 "refused-no-wait": (RL, "let has_unindexed = !tidied.without_index.is_empty();", "let has_unindexed = tidied.without_index.iter().any(|pack| !matches!(pack.why, WhyNot::Refused(_)));"),
 "any-error-waits": (RP, "self.has_unindexed && is_missing", "{ let _ = is_missing; self.has_unindexed }"),
 "named-twice": (RP, "        Err(StoreError::PackWaits { .. }) if place.has_unindexed => {}\n", ""),
 "sessions-not-ours": (RF, "let named = ledger.into_iter().chain(sessions.into_values());", "let _ = &sessions; let named = ledger.into_iter();"),
 "ledger-not-ours": (RF, "let named = ledger.into_iter().chain(sessions.into_values());", "let _ = &ledger; let named = sessions.into_values();"),
 "own-too-large-advice": (CP, "        Fault::Lost(_) if place.has_unindexed => {\n            found.is_broken = true;\n            PACK_FIRST.to_string()\n        }\n", ""),
 "gc-lock-again": (RP, "if !place.has_unindexed && machine.metadata(&path).is_ok()", "if machine.metadata(&path).is_ok()"),
 "ledger-missing": (CP, "if place.has_unindexed && heads.ledger == Err(Lost::Missing)", "if false && heads.ledger == Err(Lost::Missing)"),
 "says-verify": (RL, "Some(Needed::ByOthers) => \"\",", "Some(Needed::ByOthers) => \", which then says what is lost, if anything is\","),
}
HO="cargo test -p register-host --test store -- index leftovers unreferenced commands"
LK="cargo test -p register-host --test host -- lock"
CL="cargo test -p gitregister --test cli -- repair:: doctor:: purge::left"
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
