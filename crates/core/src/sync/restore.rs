//! What may go back to a remote that lost its ledger (`sync --restore`, ARCHITECTURE section 5.5). The remote had all of it
//! before, and it is sent again all the same: so what the selection holds back stays here too.

use std::collections::{BTreeMap, BTreeSet};

use super::ancestry::Ancestry;
use super::push::Tree;
use super::select::{Selection, Trees, session_of};
use super::sharing::{Sharings, State, States};
use crate::ids::{SessionId, SessionKey, SnapshotId};
use crate::ledger::{Ledger, Stored};

/// Why the commit of a ledger may not go to a remote that lacks it. A commit goes whole, so one record is enough.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Barred {
    /// The sessions with a record in it of which nothing may be sent now, by themselves or by a session above them, sorted by
    /// key: the user keeps them private, or they are of mixed scope and the user did not allow them.
    pub sessions: Vec<SessionKey>,
    /// How many of its records a newer version wrote. This version cannot know whom such a record is about, so what it names
    /// is not looked at. They are counted only while there is a session of which nothing may be sent: it can be that one.
    pub unknown: usize,
}

impl Barred {
    /// Whether nothing keeps the commit here.
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty() && self.unknown == 0
    }
}

/// What keeps the ledger `lost` here, given the local ledger with all of it, `local`, and what the user set.
pub fn barred(lost: &Ledger, local: &Ledger, states: &States) -> Barred {
    let ancestry = Ancestry::new(local);
    let sharings = Sharings::new(local, &ancestry, states);
    let mut sessions = BTreeSet::new();
    let mut unknown = 0_usize;
    for (_, stored) in lost.records_under("") {
        match stored {
            Stored::Known(_) => sessions.extend(session_of(stored)),
            Stored::Unknown { .. } => unknown = unknown.saturating_add(1),
        }
    }
    let is_held = |session: &SessionKey| sharings.of(session).is_held();
    // The user can have set it for a session that the ledger has nothing of.
    let has_held = states.values().any(|state| *state == State::Never)
        || local.sessions().iter().any(|one| is_held(one.session()));
    Barred {
        sessions: sessions
            .into_iter()
            .filter(|one| is_held(one))
            .cloned()
            .collect(),
        unknown: if has_held { unknown } else { 0 },
    }
}

/// Of the session refs that a remote lost, those that may go back as they were: every snapshot in them was selected. The
/// selection is the one for a remote that has the lost ledger and none of these refs, with these refs as what is here.
pub fn whole(lost: &Trees, selection: &Selection) -> BTreeSet<SessionId> {
    let mut selected: BTreeMap<&SessionId, BTreeSet<&SnapshotId>> = BTreeMap::new();
    for one in &selection.snapshots {
        let of_session = selected.entry(one.session.id()).or_default();
        of_session.insert(&one.snapshot);
    }
    let is_whole = |(id, tree): &(&SessionId, &Tree)| match (tree, selected.get(id)) {
        (Tree::Holds(held), Some(selected)) => held.iter().all(|one| selected.contains(one)),
        _ => false,
    };
    let whole = lost.iter().filter(is_whole);
    whole.map(|(id, _)| id.clone()).collect()
}
