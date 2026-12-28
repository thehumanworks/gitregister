//! What is written to the refs of sessions on a remote, after its ledger was published (ARCHITECTURE section 5.5,
//! step 7).

use std::collections::{BTreeMap, BTreeSet};

use super::view::{entries, has_unknown_format};
use super::{Level, Selection};
use crate::ids::{SessionId, SessionKey, SnapshotId};
use crate::ledger::{Ledger, SessionState};
use crate::record::SessionEntry;
use crate::session_tree::MAX_SNAPSHOTS;

/// What the ref of a session holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tree {
    /// There is no ref.
    Absent,
    /// A tree of a newer format.
    Newer,
    /// A tree that is not valid, and not newer.
    Invalid,
    /// A valid tree with these snapshots.
    Holds(BTreeSet<SnapshotId>),
    /// There is a ref, and this run does not look at what it holds ([`sessions_to_read`]).
    Unread,
}

/// What the push of one session depends on.
#[derive(Debug, Clone, Copy)]
pub struct SessionPush<'a> {
    pub session: &'a SessionKey,
    /// The remote's ledger, after the selected records were published.
    pub ledger: &'a Ledger,
    /// The local ledger, merged with the remote's in this run. It can have records of unknown format that the remote lacks.
    pub known: &'a Ledger,
    /// The ref of the session on the remote.
    pub tree: &'a Tree,
    /// The snapshots selected for the session.
    pub selected: &'a BTreeSet<SnapshotId>,
    /// True when the remote's ledger was looked at again after the tree was read, and had not moved.
    pub not_moved: bool,
}

/// What to do with the ref of a session on a remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Push {
    /// The ref is as it should be.
    Nothing,
    /// The ref gets exactly these snapshots.
    Write {
        /// All of them, sorted.
        snapshots: Vec<SnapshotId>,
        /// Those that the remote does not hold yet, sorted.
        new: Vec<SnapshotId>,
        /// True when the tree on the remote is invalid. That is to be reported.
        over_invalid: bool,
    },
    /// The ref is deleted.
    Delete,
    /// The tree has a snapshot without an entry, so the remote's ledger has moved: start again from it. When it has not
    /// moved, ask again and say so.
    LookAgain,
    /// The ref stays as it is, and the reason is to be reported.
    Leave(Left),
}

/// Why the ref of a session on a remote is left as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// The session has an entry or a tombstone of unknown format.
    UnknownFormat,
    /// The tree is of a newer format.
    NewerTree,
    /// The tree is invalid, and there is nothing to write in its place.
    InvalidTree,
    /// What was selected has conflicting entries by now, and nothing else is to be written.
    Conflict,
}

/// Decides what to do with the ref of a session on a remote. The ledger of the remote alone decides what stays there: that
/// the user keeps a session private now does not take back what was shared before, and does not keep there what a tombstone
/// removes. Nothing is selected for such a session, so nothing new joins its ref.
pub fn session_push(input: &SessionPush<'_>) -> Push {
    let state = input.ledger.session(input.session);
    let state = state.as_ref();
    if input.tree == &Tree::Absent && input.selected.is_empty() {
        return Push::Nothing;
    }
    // Before all else, because whatever a newer version may have added, purged content goes.
    if state.is_some_and(SessionState::purged) {
        return match input.tree {
            Tree::Absent => Push::Nothing,
            Tree::Newer | Tree::Invalid | Tree::Holds(_) | Tree::Unread => Push::Delete,
        };
    }
    if is_unknown(input.ledger, input.known, input.session) {
        return Push::Leave(Left::UnknownFormat);
    }
    let nothing = BTreeSet::new();
    let held = match input.tree {
        Tree::Newer => return Push::Leave(Left::NewerTree),
        // Nothing is decided about what nobody looked at, and nothing is selected for it.
        Tree::Unread => return Push::Nothing,
        Tree::Absent | Tree::Invalid => &nothing,
        Tree::Holds(held) => held,
    };
    let entries = |id: &SnapshotId| state.map_or(0, |state| state.entries(id).len());
    if !input.not_moved && held.iter().any(|id| entries(id) == 0) {
        return Push::LookAgain;
    }
    let current: BTreeSet<&SnapshotId> = state.iter().flat_map(|one| one.current()).collect();
    let is_missing = |id: &&SnapshotId| current.contains(*id) && !held.contains(*id);
    let missing: Vec<&SnapshotId> = input.selected.iter().filter(is_missing).collect();
    let has_conflict = missing.iter().any(|id| entries(id) > 1);
    let new = missing.into_iter().filter(|id| entries(id) == 1);
    let kept = held.iter().filter(|id| current.contains(*id));
    let snapshots: Vec<SnapshotId> = tree_of(kept, new).into_iter().cloned().collect();
    let is_changed = !snapshots.iter().eq(held);
    if !snapshots.is_empty() && is_changed {
        let new = snapshots.iter().filter(|id| !held.contains(*id));
        return Push::Write {
            new: new.cloned().collect(),
            over_invalid: input.tree == &Tree::Invalid,
            snapshots,
        };
    }
    match input.tree {
        Tree::Holds(_) if snapshots.is_empty() => Push::Delete,
        Tree::Invalid => Push::Leave(Left::InvalidTree),
        _ if has_conflict => Push::Leave(Left::Conflict),
        _ => Push::Nothing,
    }
}

/// The snapshots that the ref of a session on a remote gets, of those that stay there and those that are new. Of more than
/// a tree holds these are the ones with the smallest IDs, as in a merge of two trees (FORMATS section 4).
///
/// `select` asks this too, so that it announces no snapshot that `session_push` would then leave out.
pub(super) fn tree_of<'a>(
    kept: impl Iterator<Item = &'a SnapshotId>,
    new: impl Iterator<Item = &'a SnapshotId>,
) -> BTreeSet<&'a SnapshotId> {
    let all: BTreeSet<&SnapshotId> = kept.chain(new).collect();
    all.into_iter().take(MAX_SNAPSHOTS).collect()
}

/// The sessions whose refs on a remote a run fetches to see what they hold (ARCHITECTURE section 5.5, step 7): those that this
/// clone captured, which are the `captured` ones, and those of which a scrub removed something. The transcripts that only others
/// captured stay where they are. At the level `Ledger` only the refs that can hold something that is no longer current matter.
/// The ref of a purged session is not among them: it goes unseen.
pub fn sessions_to_read(
    known: &Ledger,
    captured: &BTreeSet<SessionId>,
    level: Level,
) -> BTreeSet<SessionId> {
    let is_read = |state: &SessionState| {
        let session = state.session();
        let is_ours = captured.contains(session.id()) || !state.scrubbed().is_empty();
        let matters = match level {
            Level::None => false,
            Level::Ledger => !gone(known, state).is_empty() && !has_unknown_format(known, session),
            Level::All => true,
        };
        is_ours && matters && !state.purged()
    };
    let states = known.sessions().into_iter().filter(is_read);
    states.map(|state| state.session().id().clone()).collect()
}

/// What `sessions_to_visit` depends on.
#[derive(Debug, Clone, Copy)]
pub struct Visit<'a> {
    /// The remote's ledger, after the selected records were published.
    pub ledger: &'a Ledger,
    /// The local ledger, merged with the remote's in this run. It can have records of unknown format that the remote lacks.
    pub known: &'a Ledger,
    pub selection: &'a Selection,
    /// The session refs on the remote that this run may look at, each with the snapshots it holds when that is known without
    /// fetching it. One that is [`Tree::Unread`] is not among them.
    pub refs: &'a BTreeMap<SessionId, Option<BTreeSet<SnapshotId>>>,
}

/// The sessions whose ref on the remote has to be looked at, sorted by key: those with something selected, and those whose
/// ref holds or may hold what the ledger no longer calls current. For any other, `session_push` would change nothing.
pub fn sessions_to_visit(input: &Visit<'_>) -> Vec<SessionKey> {
    let selected = input.selection.snapshots.iter();
    let mut sessions: BTreeSet<SessionKey> = selected.map(|one| one.session.clone()).collect();
    for state in input.ledger.sessions() {
        let session = state.session();
        let is_visited = match input.refs.get(session.id()) {
            None => false,
            Some(_) if state.purged() => true,
            Some(held) => {
                let gone = gone(input.ledger, &state);
                let is_there = match held {
                    Some(held) => !gone.is_disjoint(held),
                    None => !gone.is_empty(),
                };
                is_there && !is_unknown(input.ledger, input.known, session)
            }
        };
        if is_visited {
            sessions.insert(session.clone());
        }
    }
    sessions.into_iter().collect()
}

/// True when either ledger has an entry or a tombstone of unknown format for a session. One that only this clone has does
/// not go to the remote, and still nothing is decided over it (FORMATS section 3.0).
fn is_unknown(ledger: &Ledger, known: &Ledger, session: &SessionKey) -> bool {
    has_unknown_format(ledger, session) || has_unknown_format(known, session)
}

/// The snapshots that the ledger knows and does not call current. One without an entry or a tombstone is not among them:
/// it is described by nothing.
pub(super) fn gone(ledger: &Ledger, state: &SessionState) -> BTreeSet<SnapshotId> {
    let known = entries(ledger, state.session()).map(SessionEntry::snapshot);
    let known = known.chain(state.scrubbed());
    let is_gone = |id: &&SnapshotId| !state.current().contains(*id);
    known.filter(is_gone).cloned().collect()
}
