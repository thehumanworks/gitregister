import sys,subprocess,os,re,time
R="/Users/tomas/experiments/gitregister/.work/_scratch/audit-m321/repo/"
C=R+"crates/core/src/drain/"
def c(f): return C+f
T=R+"crates/core/tests/drain/"
L=R+"crates/cli/src/drain/"
CUREA="""                let failure = (Operation::Write, Kind::State, about);
                round.fail_session(queued.name, &event.session, failure);
"""
CUREB="""                round.carried.unread_states.insert(queued.name);
"""
GROW="""            let mut carried = Carried::default();
            for round in 1..100 {
                let ended = world.round(carried);
                if !ended.more { return held(&world, &told).is_empty(); }
                carried = ended.carried;
                for place in &busy { *world.transcripts.get_mut(place).unwrap() += &moment(400 + round); }
            }
            return false;"""
M={
"fresh_first":[(c("round/sessions.rs"),"        self.round.carried.settled.looked()\n","        static NONE: BTreeSet<SessionKey> = BTreeSet::new();\n        &NONE\n")],
"until_read":[(c("round/commits.rs"),"*looked == Looked::NoRoom && !had_room.contains(session)","*looked == Looked::NoRoom && (true || !had_room.contains(session))")],
"first_again":[(c("round/candidates.rs"),"unknown.chain(first.filter(has_no_room)).collect()","unknown.chain(first.filter(has_no_room).take(0)).collect()")],
"family_news":[(c("look.rs"),"        line.extend(&self.above);\n        let mut below = member;\n","        if line.len() < 100 { return line; }\n        line.extend(&self.above);\n        let mut below = member;\n")],
"last_capture":[(c("look.rs"),"            Looked::Failed(_) | Looked::Refused(_) => self.stored.get(session),","            Looked::Failed(_) | Looked::Refused(_) => self.stored.get(session).filter(|_| false),"),(c("round/candidates.rs"),"family.stored.get(session).is_some_and(is_past)","family.stored.get(session).is_some_and(is_past) && false")],
"gone_sub":[(c("look.rs"),"stored.filter(move |(session, _)| !is_member(session))","stored.filter(move |(session, _)| !is_member(session)).take(0)")],
"reach_past":[(c("round/candidates.rs"),"time.is_none_or(|time| last.is_some_and(|last| last > time))","time.is_none_or(|time| last.is_some_and(|last| last > time || last <= time))")],
"failed_whole_drain":[(c("round/candidates.rs"),"            let family = self.families.get(main)?;\n","            if let Some(kind) = self.carried.failed.get(main).copied().filter(|_| !is_waited_for(main)) {\n                return Some(kind);\n            }\n            let family = self.families.get(main)?;\n"),(c("round/decision.rs"),"                let is_unread = facts.is_none()\n                    && (","                let is_unread = self.carried.failed.contains_key(session) || facts.is_none()\n                    && (")],
"failed_dropped":[(c("round/candidates.rs"),"        let failed = self.carried.failed.keys();","        let failed = self.carried.failed.keys().take(0);")],
"third_place":[(c("round/candidates.rs"),"Looked::Failed(fault) if !family.stored.contains_key(&session) =>","Looked::Failed(fault) =>")],
"item90":[(c("round/rewrites.rs"),"self.carried.is_handled(event, self.tried.as_ref())","self.carried.has_waited(event)")],
"pause":[(c("round/candidates.rs"),"        let asked = self.to_store.iter().chain(failed).chain(told);","        let asked = self.to_store.iter().chain(failed).chain(told.take(0));")],
"pause_counts":[(c("round/candidates.rs"),"        match self.is_paused {\n            true => drop(self.fates.insert(case.name, Fate::Kept)),","        match self.is_paused && false {\n            true => drop(self.fates.insert(case.name, Fate::Kept)),")],
"had_room_failed":[(c("look.rs"),"            Looked::NoRoom | Looked::Remembered(_) | Looked::Failed(_)","            Looked::NoRoom | Looked::Remembered(_)")],
"none":[],
"item90_old":[(c("round/rewrites.rs"),"self.carried.is_handled(event, self.tried.as_ref())","self.carried.is_waiting(event) || self.tried.as_ref().is_some_and(|tried| tried.is_decided(event))")],
"no_exclusion":[(T+"overlooked.rs","    if has_unwritten_state(before, after) {","    if false && has_unwritten_state(before, after) {")],
"cure":[(c("round/finish.rs"),CUREA,CUREA+CUREB)],
"cure_no_exclusion":[(c("round/finish.rs"),CUREA,CUREA+CUREB),(T+"overlooked.rs","    if has_unwritten_state(before, after) {","    if false && has_unwritten_state(before, after) {")],
"no_extra":[(T+"held_up.rs","            world.drain();\n            return held(&world, &told).is_empty();","            return false;")],
"extra_grows":[(T+"held_up.rs","            world.drain();\n            return held(&world, &told).is_empty();",GROW)],
"cli_fresh":[(L+"family.rs",".filter(|one| !had_room.contains(&one.session));",".filter(|one| !had_room.contains(&one.session)).take(0);")],
"cli_early":[(L+"family.rs","            let looked = self.member(ask, relative);\n            let session","            if matches!(family.main, Looked::NoRoom) { break; }\n            let looked = self.member(ask, relative);\n            let session")],
"cli_news":[(L+"news.rs","            news.sessions.extend(above);","            news.sessions.extend(above.into_iter().take(0));")],
"cli_learn":[(L+"look.rs","true => view.learn_all(","true => view.learn(")],
"cli_haswork":[(L+"queue.rs","            let known = candidates(&queued.event, &news.states, &[]);","            let known = candidates(&queued.event, &BTreeMap::new(), &[]);")],
"cli_over":[(L+"view.rs","const AT_ONCE: usize = 10_000;","const AT_ONCE: usize = 1;")],
}
ENV=dict(os.environ)
def run(name,test):
    saved={}
    try:
        for f,a,b in M[name]:
            s=open(f).read(); saved.setdefault(f,s)
            assert s.count(a)==1,(name,f,s.count(a))
            open(f,"w").write(s.replace(a,b))
        t=time.time()
        p=subprocess.run(["nix","develop","-c","cargo"]+test,cwd=R,capture_output=True,text=True)
        o=p.stdout+p.stderr
        open(R+"../out/mut_%s_%s.txt"%(name,test[2]),"w").write(o)
        fails=sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED",o,re.M)))
        seeds=re.findall(r"(?:seed|case)[^\n]{0,160}",o)[:0]
        errs=re.findall(r"^error[^\n]*",o,re.M)[:3]
        res=re.findall(r"^test result[^\n]*",o,re.M)
        print("==",name,int(time.time()-t),"s",res,errs if not res else "")
        for x in fails: print("   ",x)
        for x in re.findall(r"the property fails for seed \d+, size \d+",o): print("      ",x)
        sys.stdout.flush()
    finally:
        for f,s in saved.items(): open(f,"w").write(s)
if __name__=="__main__":
    test=sys.argv[1].split()
    for n in sys.argv[2:]: run(n,test)
