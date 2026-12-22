//! The records that take something back: voids and tombstones (FORMATS sections 3.2 and 3.4).

use register_kernel::canonical::Value;

use super::RecordError;
use super::fields::{Fields, parsed, time, to_object, to_text};
use crate::ids::{CommitId, SessionKey, SnapshotId, Time};

/// Withdraws the links between a commit and a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Void {
    commit: CommitId,
    session: SessionKey,
    at: Time,
}

impl Void {
    /// The void. Any commit, session and time make a valid one.
    pub fn new(commit: CommitId, session: SessionKey, at: Time) -> Void {
        Void {
            commit,
            session,
            at,
        }
    }

    /// The commit.
    pub fn commit(&self) -> &CommitId {
        &self.commit
    }

    /// The session.
    pub fn session(&self) -> &SessionKey {
        &self.session
    }

    /// When the links were withdrawn.
    pub fn at(&self) -> Time {
        self.at
    }

    /// The void that the fields of a record of version 1 describe.
    pub(super) fn read(fields: Fields<'_>) -> Result<Void, RecordError> {
        let fields = fields.only(&["at", "commit", "session", "t", "v"])?;
        Ok(Void {
            commit: fields.required("commit", parsed(CommitId::new))?,
            session: fields.required("session", parsed(SessionKey::new))?,
            at: fields.required("at", time)?,
        })
    }

    /// The canonical value of the record.
    pub(super) fn to_value(&self) -> Value {
        to_object([
            ("t", Some(to_text("void"))),
            ("v", Some(Value::Int(1))),
            ("commit", Some(to_text(self.commit.as_str()))),
            ("session", Some(to_text(self.session.as_str()))),
            ("at", Some(Value::Int(self.at.seconds()))),
        ])
    }
}

/// Purges a session, or scrubs one of its snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tombstone {
    session: SessionKey,
    snapshot: Option<SnapshotId>,
    at: Time,
}

impl Tombstone {
    /// The tombstone of `snapshot`, or of the whole session without one. Any values make a valid one.
    pub fn new(session: SessionKey, snapshot: Option<SnapshotId>, at: Time) -> Tombstone {
        Tombstone {
            session,
            snapshot,
            at,
        }
    }

    /// The session.
    pub fn session(&self) -> &SessionKey {
        &self.session
    }

    /// The scrubbed snapshot, or `None` when the whole session is purged.
    pub fn snapshot(&self) -> Option<&SnapshotId> {
        self.snapshot.as_ref()
    }

    /// When the content was removed.
    pub fn at(&self) -> Time {
        self.at
    }

    /// The tombstone that the fields of a record of version 1 describe.
    pub(super) fn read(fields: Fields<'_>) -> Result<Tombstone, RecordError> {
        let fields = fields.only(&["at", "session", "snapshot", "t", "v"])?;
        Ok(Tombstone {
            session: fields.required("session", parsed(SessionKey::new))?,
            snapshot: fields.optional("snapshot", parsed(SnapshotId::new))?,
            at: fields.required("at", time)?,
        })
    }

    /// The canonical value of the record.
    pub(super) fn to_value(&self) -> Value {
        to_object([
            ("t", Some(to_text("tombstone"))),
            ("v", Some(Value::Int(1))),
            ("session", Some(to_text(self.session.as_str()))),
            ("snapshot", self.snapshot().map(|id| to_text(id.as_str()))),
            ("at", Some(Value::Int(self.at.seconds()))),
        ])
    }
}
