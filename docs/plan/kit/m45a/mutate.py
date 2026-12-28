"""Breaks one rule at a time in the copy, runs the named tests, and restores the file. mutate.py [number ...]"""
import hashlib, subprocess, sys, re
R='/Users/tomas/experiments/gitregister/.work/m45a/'
CLI=['cargo','test','-p','gitregister','--test','cli','--']
B='crates/cli/src/transcript/bring.rs'; F='crates/host/src/transport/fetch.rs'
HOST=['cargo','test','-p','register-host','--test','transport','--','fetch_by_id']
T=CLI+['transcript::crossed','transcript::purged','transcript::schedules','transcript::refused','transcript::fetched','transcript::said','transcript::steps']
M=[
 ('1 the second look is not used: the first counts',B,'                last = match look_of(&second, name) {\n','                let _ = second;\n                let second = Looked { ..second_of(first) };\n                last = match look_of(&second, name) {\n',None),
 ('2 the second look asks the ledger only (a moved or missing ref is kept)',B,'                    Some(last) if last.session == *commit => last,\n                    _ => return Ok(Held::Moved),','                    Some(last) => Look { session: commit.clone(), ..last },\n                    None => look.clone(),',T),
 ('3 the second look asks the ref only (the ledger is not taken)',B,'                is_same = last == look;','                is_same = true;',T),
 ('4 a moved ledger costs a try',B,'                if !is_same {\n                    if let Some(held)','                if !is_same {\n                    if true {\n                        return Ok(Held::Moved);\n                    }\n                    if let Some(held)',T),
 ('5 no question for the purge after the second look',B,'                    *known = self.known(machine)?;\n                    if self.is_purged(known) {','                    *known = self.known(machine)?;\n                    if false {',T),
 ('6 the ledger of before judges',B,'                    *known = self.known(machine)?;\n','',T),
 ('7 the store is not asked again after a taken ledger',B,'                        Ok(false) => return Ok(Held::Moved),','                        Ok(false) => {}',T),
 ('8 nothing is removed',B,'        if !is_all_kept || is_scrubbed {','        if is_scrubbed {',T),
 ('9 nothing is removed when the ref left another state',B,'has_replaced: old.is_some_and(|old| old != commit),','has_replaced: false,',T),
 ('10 nothing is removed when the ledger was not taken',B,'            brought.left.extend(self.remove(machine, holding.lock));\n            return Ok(held);','            return Ok(held);',T),
 ('11 no question for the purge before the fetch',B,'        let mut known = self.known(machine)?;\n        if self.is_purged(&known) {','        let mut known = self.known(machine)?;\n        if false {',T),
 ('12 a failed fetch ends the remote, whatever the ref has',F,'            return ended.ok_or(TransportError::NotFetched { commit, words });','            let _ = ended;\n            return Err(TransportError::NotFetched { commit, words });',T),
 ('13 the fetch names the ref',F,'            true => What::FetchCommit {\n                commit: wanted.commit.clone(),\n                is_alone: offer == Offer::Alone,\n            },','            true => What::Fetch(wanted.name.clone(), offer),',T),
 ('14 the same, in the host tests',F,'            true => What::FetchCommit {\n                commit: wanted.commit.clone(),\n                is_alone: offer == Offer::Alone,\n            },','            true => What::Fetch(wanted.name.clone(), offer),',HOST),
 ('15 a part among the code is not fetched alone',F,'is_alone: offer == Offer::Alone,','is_alone: false,',HOST),
 ('16 what the store has whole is fetched',B,'        if transport.has(holding.name, commit)? {','        if false {',T),
 ('17 tries without an end (100)',B,'const TRIES: usize = 5;','const TRIES: usize = 100;',T),
 ('18 refused at the first look',B,'Ok(Checked::NotDescribed(why)) if is_same => return','Ok(Checked::NotDescribed(why)) if true => return',T),
]
want=[int(a) for a in sys.argv[1:]] or [i for i in range(len(M))]
for n in want:
    what,f,old,new,cmd=M[n]
    if cmd is None: continue
    p=R+f; src=open(p).read(); before=hashlib.sha256(src.encode()).hexdigest()
    assert src.count(old)==1,(what,src.count(old))
    try:
        open(p,'w').write(src.replace(old,new))
        r=subprocess.run(['nix','develop','-c']+cmd,cwd=R,capture_output=True,text=True)
        out=r.stdout+r.stderr
    finally:
        open(p,'w').write(src)
    after=hashlib.sha256(open(p).read().encode()).hexdigest()
    red=re.findall(r'^test (\S+) \.\.\. FAILED',out,re.M)
    err=re.findall(r'^error.*',out,re.M)
    res=re.findall(r'^test result.*',out,re.M)
    print('##',what,'| restored',before==after,'|',res or err[:4],flush=True)
    for one in red: print('   RED',one,flush=True)
