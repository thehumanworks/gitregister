//! Which refs of the store are gitregister's, and which are of somebody else (ARCHITECTURE section 5.6).

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId};
use register_core::plan::TempRef;
use register_kernel::names::{LEDGER_REF, parse_session_ref};

use super::refs::Found;
use super::remotes::{OfRemote, place_of_remote};
use super::{Store, StoreError};
use crate::Host;

/// Where the refs of the register point, read at once. What they name was not looked at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Overview {
    pub ledger: Option<CommitId>,
    pub sessions: BTreeMap<SessionId, CommitId>,
    /// What is kept of each remote, by its name.
    pub remotes: BTreeMap<String, OfRemote>,
    /// The temporary refs of sessions: those of writers that were killed, or that are at work where there are no locks.
    pub drafts: Vec<(SessionId, CommitId)>,
}

impl Overview {
    /// Takes in a ref. False when it is none that this version makes.
    fn add(&mut self, name: &str, commit: &CommitId) -> bool {
        if name == LEDGER_REF {
            self.ledger = Some(commit.clone());
        } else if let Some(session) = parse_session_ref(name).and_then(SessionId::new) {
            self.sessions.insert(session, commit.clone());
        } else if let Some(place) = TempRef::parse(name) {
            let session = place.session().cloned();
            self.drafts
                .extend(session.map(|session| (session, commit.clone())));
        } else if let Some((remote, session)) = place_of_remote(name) {
            let of_remote = self.remotes.entry(remote.to_string()).or_default();
            match session {
                Some(session) => {
                    of_remote.sessions.insert(session, commit.clone());
                }
                None => of_remote.ledger = Some(commit.clone()),
            }
        } else {
            return false;
        }
        true
    }

    /// The commits of a session that temporary refs name.
    pub fn drafts_of(&self, session: &SessionId) -> impl Iterator<Item = CommitId> {
        let drafts = self.drafts.iter().filter(move |(of, _)| of == session);
        drafts.map(|(_, commit)| commit.clone())
    }

    /// The commits that hold content of a session, each with its session.
    pub fn of_sessions(&self) -> impl Iterator<Item = (&SessionId, &CommitId)> {
        let kept = self.remotes.values().flat_map(|kept| &kept.sessions);
        let drafts = self
            .drafts
            .iter()
            .map(|(session, commit)| (session, commit));
        self.sessions.iter().chain(kept).chain(drafts)
    }
}

impl Found {
    /// The names of the refs that this version neither reads nor deletes, with what they name, and the objects that the
    /// others name.
    pub(super) fn strangers(self) -> (Vec<(String, CommitId)>, Vec<CommitId>) {
        let (mut strangers, mut ours) = (Vec::new(), Vec::new());
        let mut known = Overview::default();
        for (name, id) in self.refs {
            match known.add(&name, &id) {
                true => ours.push(id),
                false => strangers.push((name, id)),
            }
        }
        let not_ours = self.strange.into_iter().chain(self.not_utf8);
        strangers
            .extend(not_ours.map(|(name, id)| (String::from_utf8_lossy(&name).into_owned(), id)));
        (strangers, ours)
    }
}

impl<H: Host> Store<'_, H> {
    /// Where every ref of the register points.
    pub fn overview(&mut self) -> Result<Overview, StoreError> {
        let mut overview = Overview::default();
        for (name, commit) in self.find(&super::refs::OF_REGISTER)?.refs {
            overview.add(&name, &commit);
        }
        Ok(overview)
    }
}
