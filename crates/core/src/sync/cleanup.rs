//! What a merge of a remote's ledger changes locally (ARCHITECTURE section 5.5, step 4).

use std::collections::BTreeMap;

use super::Tree;
use super::push::gone;
use crate::ids::{SessionId, SnapshotId};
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

/// What a merge brought, for the message of `sync`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Arrived {
    pub voids: usize,
    pub tombstones: usize,
}

/// What to do with each session ref in the store after a merge. A ref is touched only for a snapshot that the ledger knows
/// and no longer calls current, and it then keeps what is current.
pub fn local_cleanup(
    merged: &Ledger,
    refs: &BTreeMap<SessionId, Tree>,
) -> BTreeMap<SessionId, Cleanup> {
    let all = refs.keys().map(|id| (id.clone(), Cleanup::Keep));
    let mut cleanups: BTreeMap<SessionId, Cleanup> = all.collect();
    for state in merged.sessions() {
        if let Some(tree) = refs.get(state.session().id()) {
            cleanups.insert(state.session().id().clone(), clean(merged, &state, tree));
        }
    }
    cleanups
}

fn clean(merged: &Ledger, state: &SessionState, tree: &Tree) -> Cleanup {
    let held = match tree {
        Tree::Absent => return Cleanup::Keep,
        // Whatever the tree holds (FORMATS section 4).
        _ if state.purged() => return Cleanup::DeleteRef,
        Tree::Newer | Tree::Invalid => return Cleanup::Keep,
        Tree::Holds(held) => held,
    };
    if gone(merged, state).is_disjoint(held) {
        return Cleanup::Keep;
    }
    let current = state.current().iter();
    let kept: Vec<SnapshotId> = current.filter(|id| held.contains(*id)).cloned().collect();
    match kept.is_empty() {
        true => Cleanup::DeleteRef,
        false => Cleanup::Rewrite(kept),
    }
}

/// The voids and the tombstones that `merged` has and `before` does not, without those of unknown format.
pub fn arrived(before: &Ledger, merged: &Ledger) -> Arrived {
    let records = merged.records_under("");
    let new = records.filter(|(path, _)| before.get(path).is_none());
    let bodies: Vec<&Body> = new
        .filter_map(|(_, stored)| stored.known().map(Record::body))
        .collect();
    let count = |is: fn(&Body) -> bool| bodies.iter().filter(|body| is(body)).count();
    Arrived {
        voids: count(|body| matches!(body, Body::Void(_))),
        tombstones: count(|body| matches!(body, Body::Tombstone(_))),
    }
}
