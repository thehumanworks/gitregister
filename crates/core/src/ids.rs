//! The identifiers of FORMATS section 2, as types that hold only valid ones.

use register_kernel::limits::MAX_TIME;
use register_kernel::names;
use register_kernel::sha256::hex_digest;

/// The ID of a commit: 40 or 64 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommitId(String);

impl CommitId {
    /// The ID that `text` is, if it is one.
    pub fn new(text: &str) -> Option<Self> {
        names::is_commit_id(text).then(|| CommitId(text.to_string()))
    }

    /// The hex digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The name of a session: `<provider>:<native session ID>`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionKey {
    text: String,
    /// Where the native ID starts, after the colon.
    native: usize,
    id: SessionId,
}

impl SessionKey {
    /// The key that `text` is, if it is one.
    pub fn new(text: &str) -> Option<Self> {
        let (_, native) = names::split_session_key(text)?;
        Some(SessionKey {
            text: text.to_string(),
            native: text.len().checked_sub(native.len())?,
            id: SessionId(names::session_id(text)?),
        })
    }

    /// The whole key.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The name of the agent program.
    pub fn provider(&self) -> &str {
        let provider = self.text.get(..self.native.saturating_sub(1));
        provider.unwrap_or_default()
    }

    /// The agent program's own ID of the session.
    pub fn native(&self) -> &str {
        self.text.get(self.native..).unwrap_or_default()
    }

    /// The SHA-256 of the key, which names the session in refs and paths.
    pub fn id(&self) -> &SessionId {
        &self.id
    }
}

/// The ID of a session: the SHA-256 of its key, as 64 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionId(String);

impl SessionId {
    /// The ID that `text` is, if it is one.
    pub fn new(text: &str) -> Option<Self> {
        names::is_hash_id(text).then(|| SessionId(text.to_string()))
    }

    /// The hex digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The ID of a ledger record: the SHA-256 of its canonical bytes, as 64 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordId(String);

impl RecordId {
    /// The ID of the record with these canonical bytes.
    pub(crate) fn of(bytes: &[u8]) -> Self {
        RecordId(hex_digest(bytes))
    }

    /// The ID that `text` is, if it is one.
    pub fn new(text: &str) -> Option<Self> {
        names::is_hash_id(text).then(|| RecordId(text.to_string()))
    }

    /// The hex digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The ID of a snapshot: the SHA-256 of its manifest's canonical bytes, as 64 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SnapshotId(String);

impl SnapshotId {
    /// The ID that `text` is, if it is one.
    pub fn new(text: &str) -> Option<Self> {
        names::is_hash_id(text).then(|| SnapshotId(text.to_string()))
    }

    /// The hex digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whole seconds since 1970-01-01 UTC, up to the limit of the format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time(u64);

impl Time {
    /// The time at `seconds`, unless that is above `limits::MAX_TIME`.
    pub fn new(seconds: u64) -> Option<Self> {
        (seconds <= MAX_TIME).then_some(Time(seconds))
    }

    /// The seconds since 1970-01-01 UTC.
    pub fn seconds(self) -> u64 {
        self.0
    }
}
