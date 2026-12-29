//! What the store knows of the remotes: the copy of the ledger of each, and its refs of the sessions (ARCHITECTURE section
//! 5.6). It says where something of a session can be.

use std::collections::BTreeMap;

use register_core::event::{EventName, RemoteName};
use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::{Ledger, SessionState};
use register_core::sync::purge::{Waiting, brings, waiting};
use register_host::{Host, OfRemote, Store};

/// Each remote, with its ledger as the store has it.
pub struct Copies(Vec<Copy>);

struct Copy {
    remote: RemoteName,
    /// None for one that cannot be read: it may name any session.
    ledger: Option<Ledger>,
    sessions: BTreeMap<SessionId, CommitId>,
}

impl Copies {
    /// Reads the ledgers of what an overview found.
    pub fn read<H: Host>(store: &mut Store<'_, H>, kept: &BTreeMap<String, OfRemote>) -> Copies {
        let copies = kept.iter().filter_map(|(name, kept)| {
            Some(Copy {
                remote: RemoteName::new(name)?,
                ledger: match &kept.ledger {
                    Some(commit) => store.read_ledger(commit).ok(),
                    None => Some(Ledger::new()),
                },
                sessions: kept.sessions.clone(),
            })
        });
        Copies(copies.collect())
    }

    /// The remotes that may hold something of the session, with a stamp for each of them that is put into a file.
    pub fn may_hold(&self, session: &SessionKey, noted: EventName) -> Vec<Waiting> {
        let waiting = self.0.iter().filter_map(|copy| {
            let commit = copy.sessions.get(session.id()).cloned();
            waiting(session, &copy.remote, copy.ledger.as_ref(), commit, noted)
        });
        waiting.collect()
    }

    /// Whether `theirs`, the ledger that the remote has now, has records of the session that it had not before.
    pub fn brings(&self, remote: &RemoteName, session: &SessionKey, theirs: &Ledger) -> bool {
        let nothing = Ledger::new();
        let copy = self.0.iter().find(|copy| &copy.remote == remote);
        let before = copy.map_or(Some(&nothing), |copy| copy.ledger.as_ref());
        brings(session, theirs, before)
    }

    /// Did this remote bring back an entry whose snapshot has a tombstone here?
    pub(super) fn brings_scrubbed(
        &self,
        remote: &RemoteName,
        state: &SessionState,
        theirs: &Ledger,
    ) -> bool {
        let copy = self.0.iter().find(|copy| &copy.remote == remote);
        register_core::sync::scrub::brings(
            state,
            theirs,
            copy.and_then(|copy| copy.ledger.as_ref()),
        )
    }
}
