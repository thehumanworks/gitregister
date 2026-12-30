//! The parts of an event that no other module has a type for.

use std::path::Path;

use register_kernel::names;

use crate::ids::CommitId;

/// The most pairs in one `rewrite` event (FORMATS section 6).
const MAX_PAIRS: usize = 256;

/// An absolute path of this machine, as text. Paths are in the order of their bytes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AbsolutePath(String);

impl AbsolutePath {
    /// `text` as a path, if it is absolute and has no U+0000, which neither a path nor an event file can hold.
    pub fn new(text: &str) -> Option<Self> {
        // An event file stays on the machine that wrote it, so the platform's own rule decides and no separator is
        // assumed here (REQ-NFR-003). The question is about the text alone: it does not touch the filesystem.
        let is_valid = Path::new(text).is_absolute() && !text.contains('\0');
        is_valid.then(|| AbsolutePath(text.to_string()))
    }

    /// The path.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The name of a remote (FORMATS section 2). An address is none: Git gives a hook the address in place of the name when
/// the user pushes to an address, and it can hold a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteName(String);

impl RemoteName {
    /// The name that `text` is, if it is one.
    pub fn new(text: &str) -> Option<Self> {
        names::is_remote_name(text).then(|| RemoteName(text.to_string()))
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What an agent program said about a session, in the order in which it happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// It began or was resumed.
    Start,
    /// The agent finished a turn.
    Stop,
    /// It ended.
    End,
    /// A child-end event, which cannot start a session. Never stored as such in session state.
    ChildEnd,
}

impl Phase {
    /// The phase that `word` stands for.
    pub fn new(word: &str) -> Option<Phase> {
        match word {
            "start" => Some(Phase::Start),
            "stop" => Some(Phase::Stop),
            "end" => Some(Phase::End),
            _ => None,
        }
    }

    /// The word of the format.
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Start => "start",
            Phase::Stop => "stop",
            Phase::End | Phase::ChildEnd => "end",
        }
    }
}

/// The pairs of one `rewrite` event, each an old commit and the new one that replaced it: 1 to 256, in Git's order. The
/// two IDs of a pair are of one object format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pairs(Vec<(CommitId, CommitId)>);

impl Pairs {
    /// The pairs, unless there are none, too many for one event, or one of two object formats.
    pub fn new(pairs: Vec<(CommitId, CommitId)>) -> Option<Self> {
        // The length of an ID tells its format.
        let is_valid = |(old, new): &(CommitId, CommitId)| old.as_str().len() == new.as_str().len();
        let is_event = (1..=MAX_PAIRS).contains(&pairs.len()) && pairs.iter().all(is_valid);
        is_event.then_some(Pairs(pairs))
    }

    /// The pairs of as many events as it takes, in order. None in the place of an event that would hold a pair of two
    /// object formats.
    pub(super) fn split(pairs: &[(CommitId, CommitId)]) -> impl Iterator<Item = Option<Pairs>> {
        pairs
            .chunks(MAX_PAIRS)
            .map(|some| Pairs::new(some.to_vec()))
    }

    /// The pairs.
    pub fn as_slice(&self) -> &[(CommitId, CommitId)] {
        &self.0
    }
}

/// The sorted, distinct proposal digests in a version 2 push marker (FORMATS section 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Updates(Vec<String>);

impl Updates {
    /// The maximum number of proposals in one push marker.
    pub const MAX: usize = 256;

    /// Checks the wire order too. A missing or malformed set is never a partial witness.
    pub fn new(digests: Vec<String>) -> Option<Self> {
        let valid = (1..=Self::MAX).contains(&digests.len())
            && digests.iter().all(|id| names::is_hash_id(id))
            && digests.is_sorted_by(|a, b| a < b);
        valid.then_some(Self(digests))
    }

    /// The digests in increasing byte order.
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}
