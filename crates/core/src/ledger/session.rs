//! Which snapshots of a session are current (FORMATS sections 3.3 and 3.4).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use register_kernel::names::{self, LedgerPath};

use super::family::stated;
use super::{Ledger, Stored};
use crate::ids::{SessionId, SessionKey, SnapshotId};
use crate::record::{Body, Record, SessionEntry};

/// What a ledger says about the snapshots of a session.
///
/// A purge leaves no snapshot current and none to show. The scrubbed snapshots and those in conflict are listed
/// all the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionState {
    session: SessionKey,
    purged: bool,
    scrubbed: Vec<SnapshotId>,
    current: Vec<SnapshotId>,
    conflicts: Vec<SnapshotId>,
    entries: BTreeMap<SnapshotId, Vec<SessionEntry>>,
}

impl SessionState {
    /// The session.
    pub fn session(&self) -> &SessionKey {
        &self.session
    }

    /// True when a tombstone removes the whole session.
    pub fn purged(&self) -> bool {
        self.purged
    }

    /// The snapshots that a tombstone names, sorted. They need not have an entry.
    pub fn scrubbed(&self) -> &[SnapshotId] {
        &self.scrubbed
    }

    /// The snapshots that no other replaces and no tombstone removes, sorted.
    pub fn current(&self) -> &[SnapshotId] {
        &self.current
    }

    /// The snapshots that have more than one entry, sorted. At least one of the entries of each is false.
    pub fn conflicts(&self) -> &[SnapshotId] {
        &self.conflicts
    }

    /// The current snapshot that a reader shows: the one with the most transcript bytes, then the one with the
    /// smallest ID. One in conflict comes after all others, by its ID alone.
    pub fn shown(&self) -> Option<&SnapshotId> {
        self.current.iter().min_by_key(|id| {
            let bytes = match self.entries(id) {
                [entry] => Some(entry.body().transcript().bytes()),
                _ => None,
            };
            // `None` is less than any size, so it comes last.
            (Reverse(bytes), *id)
        })
    }

    /// True when more than one snapshot is current.
    pub fn diverged(&self) -> bool {
        self.current.len() > 1
    }

    /// The entries of a snapshot by record ID: one normally, more when it is in conflict, none when the ledger
    /// has none.
    pub fn entries(&self, snapshot: &SnapshotId) -> &[SessionEntry] {
        self.entries.get(snapshot).map_or(&[], Vec::as_slice)
    }

    /// The session that started this one, by what the entries of the shown snapshot state, or all entries when none is
    /// shown. Entries that disagree are settled as for the family of a session, so there is one answer (FORMATS sections 3.3
    /// and 8).
    pub fn parent(&self) -> Option<&SessionKey> {
        let shown = self.shown();
        let snapshots = self.entries.iter();
        let counted = snapshots.filter(|(id, _)| shown.is_none_or(|shown| shown == *id));
        let entries = counted.flat_map(|(_, entries)| entries);
        // All of them are of this session, so there is one at most.
        stated(entries).pop_first().and_then(|(_, parent)| parent)
    }
}

/// The state of each session that has an entry or a tombstone among the records, by session ID. The records
/// come in path order.
fn states<'a>(records: impl Iterator<Item = &'a Record>) -> Vec<SessionState> {
    let mut sessions: BTreeMap<&SessionId, SessionRecords<'a>> = BTreeMap::new();
    for record in records {
        let session = match record.body() {
            Body::Session(entry) => entry.body().session(),
            Body::Tombstone(tombstone) => tombstone.session(),
            Body::Link(_) | Body::Void(_) => continue,
        };
        let of_session = sessions.entry(session.id());
        let of_session = of_session.or_insert_with(|| SessionRecords::new(session));
        of_session.add(record);
    }
    sessions.into_values().map(SessionRecords::state).collect()
}

/// The records of one session.
struct SessionRecords<'a> {
    session: &'a SessionKey,
    entries: BTreeMap<&'a SnapshotId, Vec<&'a SessionEntry>>,
    replaced: BTreeSet<&'a SnapshotId>,
    scrubbed: BTreeSet<&'a SnapshotId>,
    purged: bool,
}

impl<'a> SessionRecords<'a> {
    fn new(session: &'a SessionKey) -> Self {
        SessionRecords {
            session,
            entries: BTreeMap::new(),
            replaced: BTreeSet::new(),
            scrubbed: BTreeSet::new(),
            purged: false,
        }
    }

    fn add(&mut self, record: &'a Record) {
        match record.body() {
            Body::Session(entry) => {
                // Also when another entry of the same snapshot says something else.
                self.replaced.extend(entry.body().replaces());
                self.entries
                    .entry(entry.snapshot())
                    .or_default()
                    .push(entry);
            }
            Body::Tombstone(tombstone) => match tombstone.snapshot() {
                Some(snapshot) => {
                    self.scrubbed.insert(snapshot);
                }
                None => self.purged = true,
            },
            Body::Link(_) | Body::Void(_) => {}
        }
    }

    fn state(self) -> SessionState {
        let is_current = |id: &&&SnapshotId| {
            !self.purged && !self.replaced.contains(*id) && !self.scrubbed.contains(*id)
        };
        let ids = self.entries.keys().filter(is_current);
        let current = ids.map(|id| SnapshotId::clone(id)).collect();
        let in_conflict = self.entries.iter().filter(|(_, entries)| entries.len() > 1);
        let conflicts = in_conflict.map(|(id, _)| SnapshotId::clone(id)).collect();
        let owned = |(id, entries): (&SnapshotId, Vec<&SessionEntry>)| {
            (id.clone(), entries.into_iter().cloned().collect())
        };
        SessionState {
            session: self.session.clone(),
            purged: self.purged,
            scrubbed: self.scrubbed.into_iter().cloned().collect(),
            current,
            conflicts,
            entries: self.entries.into_iter().map(owned).collect(),
        }
    }
}

impl Ledger {
    /// What the ledger says about a session, or `None` when it has neither an entry nor a tombstone of it.
    pub fn session(&self, session: &SessionKey) -> Option<SessionState> {
        let session = session.id().as_str();
        let entries =
            self.directory(|record| names::ledger_path(LedgerPath::Session { session, record }));
        let tombstones =
            self.directory(|record| names::ledger_path(LedgerPath::Tombstone { session, record }));
        // All of them are of this session, so there is one state at most.
        states(entries.chain(tombstones)).pop()
    }

    /// Every session that has an entry or a tombstone, by session ID.
    pub fn sessions(&self) -> Vec<SessionState> {
        states(self.records.values().filter_map(Stored::known))
    }
}
