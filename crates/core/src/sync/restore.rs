//! What may go back to a remote that lost its ledger (`sync --restore`, ARCHITECTURE section 5.5). The remote had all of it
//! before, and it is sent again all the same: so what the selection holds back stays here too.

use std::collections::{BTreeMap, BTreeSet};

use super::ancestry::Ancestry;
use super::push::Tree;
use super::receive::Last;
use super::select::{Selection, Trees, session_of};
use super::sharing::{Sharings, State, States};
use crate::ids::{CommitId, SessionId, SessionKey, SnapshotId};
use crate::ledger::{Ledger, SessionState, Stored};

/// Why the commit of a ledger may not go to a remote that lacks it. A commit goes whole, so one record is enough.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Barred {
    /// The sessions with a record in it of which nothing may be sent now, by themselves or by a session above them, sorted by
    /// key: the user keeps them private, or they are of mixed scope and the user did not allow them.
    pub sessions: Vec<SessionKey>,
    /// How many of its records a newer version wrote. This version cannot know whom such a record is about, so what it names
    /// is not looked at. They are counted only while there is a session of which nothing may be sent: it can be that one.
    pub unknown: usize,
    /// Which sessions those records could concern. The name is from a readable record here,
    /// or the ID from a private setting when no record here names the session.
    pub possible: Vec<String>,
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
    let mut possible = BTreeMap::new();
    if unknown > 0 {
        // A private setting can be all that is known about a session. Never infer a name
        // from a newer record. The local ledger gives names to the IDs it does know.
        for (id, state) in states {
            if *state == State::Never {
                possible.insert(id.clone(), id.as_str().to_string());
            }
        }
        for local in local.sessions() {
            let one = local.session();
            if is_held(one) {
                possible.insert(one.id().clone(), one.as_str().to_string());
            }
        }
    }
    let mut possible: Vec<_> = possible.into_values().collect();
    possible.sort();
    Barred {
        sessions: sessions
            .into_iter()
            .filter(|one| is_held(one))
            .cloned()
            .collect(),
        unknown: if possible.is_empty() { 0 } else { unknown },
        possible,
    }
}

/// What `--restore` does with the ledger of a remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Back {
    /// Nothing was accepted from the remote before, so there is nothing to put back.
    Nothing,
    /// What was accepted last cannot be told.
    Unknown,
    /// The remote has it: its ledger is the accepted one or goes on from it.
    IsThere,
    /// The remote has no ledger. This commit goes there as it is.
    Whole(CommitId),
    /// Somebody made a new start there. What goes is a commit with `theirs` and `last` as its parents and the union of both as its
    /// tree.
    Join { theirs: CommitId, last: CommitId },
}

/// Decides that, given what was accepted last, the ledger commit that the remote has now, and whether that one is the accepted one
/// or has it in its history.
pub fn put_back(last: &Last, seen: Option<&CommitId>, continues: bool) -> Back {
    match (last, seen) {
        (Last::Nothing, _) => Back::Nothing,
        (Last::Unreadable, _) => Back::Unknown,
        (Last::Commit(last), None) => Back::Whole(last.clone()),
        (Last::Commit(last), Some(seen)) if continues || last == seen => Back::IsThere,
        (Last::Commit(last), Some(seen)) => Back::Join {
            theirs: seen.clone(),
            last: last.clone(),
        },
    }
}

/// Of the session refs that a remote lost, those that may go back as they were: every snapshot in them was selected, and `there`,
/// the ledger that the remote has now, describes it and calls it current. The selection is the one for a remote that has that
/// ledger and none of these refs, with these refs as what is here.
pub fn whole(lost: &Trees, there: &Ledger, selection: &Selection) -> BTreeSet<SessionId> {
    let states = there.sessions();
    let states: BTreeMap<&SessionId, &SessionState> = states
        .iter()
        .map(|state| (state.session().id(), state))
        .collect();
    let is_current = |id: &SessionId, one: &SnapshotId| {
        let state = states.get(id);
        state.is_some_and(|state| state.current().contains(one))
    };
    let mut selected: BTreeMap<&SessionId, BTreeSet<&SnapshotId>> = BTreeMap::new();
    for one in &selection.snapshots {
        let of_session = selected.entry(one.session.id()).or_default();
        of_session.insert(&one.snapshot);
    }
    let is_whole = |(id, tree): &(&SessionId, &Tree)| match (tree, selected.get(id)) {
        (Tree::Holds(held), Some(selected)) => {
            let mut held = held.iter();
            held.all(|one| selected.contains(one) && is_current(id, one))
        }
        _ => false,
    };
    let whole = lost.iter().filter(is_whole);
    whole.map(|(id, _)| id.clone()).collect()
}
