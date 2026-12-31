//! A transcript needed only to run the redaction. Simulate the ledger merge so that failure to obtain another
//! transcript leaves the refs as they were (D57). Hold the lock through both looks, as for transcript --fetch (D93).

use super::get::Read;
use crate::advice;
use crate::machine::Machine;
use crate::place::open;
use crate::sync::{
    left,
    receive::{Asked, Steps},
};
use register_core::event::RemoteName;
use register_core::sync::demand::{self, Judgment};
use register_core::sync::transport::RemoteRef;
use register_host::transport::{Fetched, Transport};
use register_host::{Locked, SessionManifests, Store};

impl Read<'_> {
    pub(super) fn fetch(
        &self,
        machine: &mut impl Machine,
        remote: &RemoteName,
        lock: Locked,
    ) -> Result<Option<SessionManifests>, String> {
        let limits = self.limits();
        let session = self.state.session();
        let asked = Asked {
            accept: false,
            with_heads: false,
            with_sessions: false,
            is_dry: true,
            limits,
            program: self.program,
            before: None,
        };
        let Some(name) = RemoteRef::session(session.id()) else {
            return Ok(None);
        };
        let steps = Steps::begin(machine, self.layout, remote, &asked).map_err(|e| e.problem)?;
        for _ in 0..5 {
            let first = steps.look(machine, &name).map_err(|e| e.problem)?;
            let Some(mut done) = steps.take(machine, &first, lock).map_err(|e| e.problem)? else {
                continue;
            };
            let Some(commit) = first.seen.at(&name) else {
                return Ok(None);
            };
            let ledger = done.merge.as_ref().map_or(self.ledger, |m| &m.merged);
            if ledger.session(session).is_some_and(|state| state.purged()) {
                return Err(super::purged(session, self.program));
            }

            let mut transport = Transport::new(machine, self.layout);
            let fetched = transport.fetch_commit(remote, (&name, commit), lock, limits);
            match fetched.map_err(|_| "The session could not be fetched.")? {
                Fetched::Moved | Fetched::Missing => continue,
                Fetched::Whole => {}
            }
            let second = steps.look(machine, &name).map_err(|e| e.problem)?;
            if second.seen.at(&name) != Some(commit) {
                continue;
            }
            if second.seen.at(&RemoteRef::ledger()) != first.seen.at(&RemoteRef::ledger()) {
                let Some(later) = steps.take(machine, &second, lock).map_err(|e| e.problem)? else {
                    continue;
                };
                done = later;
            }
            let ledger = done.merge.as_ref().map_or(self.ledger, |m| &m.merged);
            let mut store = Store::new(machine, self.layout, limits);
            let of_store = |error| advice::of_store(&error, self.program);
            let tree = store.read_session_at(session, commit).map_err(of_store)?;
            let manifests = tree
                .snapshots()
                .into_iter()
                .filter_map(|id| tree.manifest(id));
            match demand::judge(ledger, session, manifests) {
                Judgment::Keep => {
                    store.read_content(tree.clone(), None).map_err(of_store)?;
                    return Ok(Some(tree));
                }
                Judgment::Purged => return Err(super::purged(session, self.program)),
                Judgment::NotDescribed(why) | Judgment::Refused(why) => {
                    return Err(why.as_str().to_string());
                }
            }
        }
        Err("The session kept moving. Try again.".to_string())
    }

    pub(super) fn remove(&self, machine: &mut impl Machine, lock: Locked) -> Result<(), String> {
        let mut store = open(machine, self.layout);
        let removed = store
            .remove_unreferenced(lock)
            .and_then(|()| store.unreached());
        if let Some(left) = removed.map_err(|e| advice::of_store(&e, self.program))? {
            return Err(left::kept_by(self.layout, &left));
        }
        Ok(())
    }
}
