//! What a merge of a remote's ledger changes locally (ARCHITECTURE section 5.5, step 4).

use std::collections::{BTreeMap, BTreeSet};

use super::Tree;
use super::push::gone;
use crate::ids::{SessionId, SessionKey, SnapshotId};
use crate::ledger::{Ledger, SessionState};
use crate::record::{Body, Record};

/// What to do with a session ref in the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cleanup {
    /// It stays as it is.
    Keep,
    /// It gets exactly these snapshots, a part of those it has, sorted.
    Rewrite(Vec<SnapshotId>),
    /// It is deleted.
    DeleteRef,
}

/// The records that a merge brought, by kind, for the messages of `fetch` and `sync`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Arrived {
    pub links: usize,
    pub sessions: usize,
    pub voids: usize,
    pub tombstones: usize,
    /// Those of a format that this version does not know.
    pub newer: usize,
}

/// What to do with each session ref in the store after a merge. Only a tombstone removes something here. A snapshot that an
/// entry replaced stays, because this clone may have no newer one. It goes when a current one is written to its tree.
pub fn local_cleanup(
    merged: &Ledger,
    refs: &BTreeMap<SessionId, Tree>,
) -> BTreeMap<SessionId, Cleanup> {
    let all = refs.keys().map(|id| (id.clone(), Cleanup::Keep));
    let mut cleanups: BTreeMap<SessionId, Cleanup> = all.collect();
    for state in merged.sessions() {
        if let Some(tree) = refs.get(state.session().id()) {
            cleanups.insert(state.session().id().clone(), clean(&state, tree));
        }
    }
    cleanups
}

fn clean(state: &SessionState, tree: &Tree) -> Cleanup {
    let held = match tree {
        Tree::Absent => return Cleanup::Keep,
        // Whatever the tree holds (FORMATS section 4).
        _ if state.purged() => return Cleanup::DeleteRef,
        Tree::Newer | Tree::Invalid | Tree::Unread => return Cleanup::Keep,
        Tree::Holds(held) => held,
    };
    let is_kept = |id: &&SnapshotId| !state.scrubbed().contains(*id);
    let kept: Vec<SnapshotId> = held.iter().filter(is_kept).cloned().collect();
    match kept.len() {
        same if same == held.len() => Cleanup::Keep,
        0 => Cleanup::DeleteRef,
        _ => Cleanup::Rewrite(kept),
    }
}

/// The snapshots of a session that an entry replaced in this merge, and that no tombstone removes.
fn replaced_now(before: &Ledger, merged: &Ledger, state: &SessionState) -> BTreeSet<SnapshotId> {
    if state.purged() {
        return BTreeSet::new();
    }
    let old = before.session(state.session());
    let known = old.map_or(BTreeSet::new(), |old| gone(before, &old));
    let now = gone(merged, state).into_iter();
    now.filter(|id| !known.contains(id) && !state.scrubbed().contains(id))
        .collect()
}

/// How many snapshots in these refs an entry replaced in this merge. They stay, and are older than what the ledger calls
/// current now.
pub fn kept_older(before: &Ledger, merged: &Ledger, refs: &BTreeMap<SessionId, Tree>) -> usize {
    let of = |state: &SessionState| match refs.get(state.session().id()) {
        Some(Tree::Holds(held)) => {
            let replaced = replaced_now(before, merged, state);
            replaced.intersection(held).count()
        }
        Some(Tree::Absent | Tree::Newer | Tree::Invalid | Tree::Unread) | None => 0,
    };
    merged.sessions().iter().map(of).sum()
}

/// The sessions among `here` whose refs can hold something that a tombstone removes, or that an entry replaced in this
/// merge. The trees of the others need no look.
pub fn to_look_at(
    before: &Ledger,
    merged: &Ledger,
    here: &BTreeSet<SessionId>,
) -> BTreeSet<SessionId> {
    let states = merged.sessions().into_iter();
    let states = states.filter(|state| here.contains(state.session().id()));
    states
        .filter(|state| {
            let has_tombstone = state.purged() || !state.scrubbed().is_empty();
            has_tombstone || !replaced_now(before, merged, state).is_empty()
        })
        .map(|state| state.session().id().clone())
        .collect()
}

/// How many snapshots in these refs a tombstone removes. A tree that cannot be read and goes whole counts as one.
pub fn removed_by_tombstones(merged: &Ledger, refs: &BTreeMap<SessionId, Tree>) -> usize {
    let of = |state: &SessionState| match refs.get(state.session().id()) {
        None | Some(Tree::Absent) => 0,
        Some(Tree::Holds(held)) if state.purged() => held.len(),
        Some(Tree::Holds(held)) => {
            let scrubbed = state.scrubbed().iter();
            scrubbed.filter(|id| held.contains(*id)).count()
        }
        Some(Tree::Newer | Tree::Invalid | Tree::Unread) => usize::from(state.purged()),
    };
    merged.sessions().iter().map(of).sum()
}

/// The records that `merged` has and `before` does not, by kind.
pub fn arrived(before: &Ledger, merged: &Ledger) -> Arrived {
    let records = merged.records_under("");
    let new = records.filter(|(path, _)| before.get(path).is_none());
    let bodies: Vec<Option<&Body>> = new
        .map(|(_, stored)| stored.known().map(Record::body))
        .collect();
    let count = |is: fn(&Body) -> bool| bodies.iter().flatten().filter(|body| is(body)).count();
    Arrived {
        links: count(|body| matches!(body, Body::Link(_))),
        sessions: count(|body| matches!(body, Body::Session(_))),
        voids: count(|body| matches!(body, Body::Void(_))),
        tombstones: count(|body| matches!(body, Body::Tombstone(_))),
        newer: bodies.iter().filter(|body| body.is_none()).count(),
    }
}

/// The snapshots for which `merged` has entries that disagree and `before` does not. The merge goes on all the same.
pub fn new_conflicts(before: &Ledger, merged: &Ledger) -> Vec<(SessionKey, SnapshotId)> {
    let mut found = Vec::new();
    for state in merged.sessions() {
        if state.conflicts().is_empty() {
            continue;
        }
        let known = before.session(state.session());
        let known = known.as_ref().map_or(&[][..], SessionState::conflicts);
        let new = state.conflicts().iter().filter(|id| !known.contains(id));
        found.extend(new.map(|id| (state.session().clone(), id.clone())));
    }
    found
}
