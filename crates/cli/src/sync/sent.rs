//! What a remote took in one command, over all its tries. In a dry run it is what the remote would get.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::SessionKey;
use register_core::sync::{Arrived, Sending};

/// What became of the ref of a session on the remote that got nothing new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Rewritten,
    Deleted,
}

impl Action {
    /// The word for it (FORMATS section 8, `sync`).
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Rewritten => "rewritten",
            Action::Deleted => "deleted",
        }
    }
}

/// It names things by IDs, numbers and fixed words.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sent {
    /// The records by kind.
    pub records: Arrived,
    /// The path of each record in the ledger.
    pub paths: BTreeSet<String>,
    pub transcripts: BTreeSet<Sending>,
    /// The refs that were changed without anything new.
    pub refs: BTreeMap<SessionKey, Action>,
}

impl Sent {
    /// Records with these paths, of these kinds.
    pub fn of_records(paths: impl Iterator<Item = String>, records: Arrived) -> Sent {
        Sent {
            records,
            paths: paths.collect(),
            ..Sent::default()
        }
    }

    /// Transcripts alone.
    pub fn of_transcripts(transcripts: impl Iterator<Item = Sending>) -> Sent {
        Sent {
            transcripts: transcripts.collect(),
            ..Sent::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.transcripts.is_empty() && self.refs.is_empty()
    }

    pub fn add(&mut self, more: Sent) {
        let sum = usize::saturating_add;
        let (one, two) = (self.records, more.records);
        self.records = Arrived {
            links: sum(one.links, two.links),
            sessions: sum(one.sessions, two.sessions),
            voids: sum(one.voids, two.voids),
            tombstones: sum(one.tombstones, two.tombstones),
            newer: sum(one.newer, two.newer),
        };
        self.paths.extend(more.paths);
        self.transcripts.extend(more.transcripts);
        self.refs.extend(more.refs);
    }
}
