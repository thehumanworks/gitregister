//! The ledger as a value (FORMATS section 3): what a tree of records says, and what a command adds to it.
//!
//! Every answer is about the records given, which may be only a part of the ledger. Nothing here removes or
//! changes a record.

mod family;
mod pair;
mod plan;
mod session;
#[cfg(test)]
mod tests;
mod tree;

pub use pair::{LogicalLink, Pair};
pub use session::SessionState;
pub use tree::{Content, Files, Leaf, MODE_FILE, TreeError, TreeProblem};

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Bound::{self, Excluded, Included, Unbounded};

use register_kernel::names::{FORMAT_PATH, LEDGER_FORMAT};
use register_kernel::union::{UnionError, union};

use crate::ids::{CommitId, SessionId};
use crate::record::{EnvelopeKey, Record};

/// The smallest and the largest record ID.
const FIRST_ID: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const LAST_ID: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

/// A record as the ledger holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stored {
    /// A record that this version understands.
    Known(Record),
    /// A record of unknown format (FORMATS section 3.0), kept byte for byte and never interpreted.
    Unknown {
        /// The type.
        t: String,
        /// The version.
        v: u64,
        /// The key field of a newer version of a known type.
        key: Option<EnvelopeKey>,
        /// The bytes of the blob.
        bytes: Vec<u8>,
    },
}

impl Stored {
    /// The bytes of the blob.
    pub fn bytes(&self) -> &[u8] {
        match self {
            Stored::Known(record) => record.encode(),
            Stored::Unknown { bytes, .. } => bytes,
        }
    }

    /// The record, when this version understands it.
    pub fn known(&self) -> Option<&Record> {
        match self {
            Stored::Known(record) => Some(record),
            Stored::Unknown { .. } => None,
        }
    }
}

/// A set of valid records, each at the path that its own content fixes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ledger {
    // A path starts with the class and the commit or session, so the sorted map is also the index by both.
    records: BTreeMap<String, Stored>,
    // The commits and sessions that a record of unknown format is about, in any class. A remote decides how many classes
    // there are, so a question about one commit cannot go through them.
    unknown: BTreeSet<String>,
}

impl Ledger {
    /// The ledger with these records, each at its path.
    fn of(records: BTreeMap<String, Stored>) -> Ledger {
        let unknown = records
            .iter()
            .filter(|(_, stored)| stored.known().is_none());
        // The class, two characters of the key, the key, the record ID.
        let keys = unknown.filter_map(|(path, _)| path.split('/').nth(2));
        let unknown = keys.map(str::to_string).collect();
        Ledger { records, unknown }
    }

    /// The ledger without records.
    pub fn new() -> Ledger {
        Ledger::default()
    }

    /// The ledger that a Git tree holds, or the first problem in path order.
    pub fn read<'a>(leaves: impl IntoIterator<Item = Leaf<'a>>) -> Result<Ledger, TreeError> {
        let leaves = leaves.into_iter();
        let mut files = Files::with_capacity(leaves.size_hint().0);
        for leaf in leaves {
            files.add(&leaf);
        }
        files.ledger()
    }

    /// The files of the tree to write, sorted by path, the file `format` among them.
    pub fn files(&self) -> impl Iterator<Item = (&str, &[u8])> {
        let before = (Unbounded, Excluded(FORMAT_PATH));
        let after = (Excluded(FORMAT_PATH), Unbounded);
        let records = |bounds: (Bound<&str>, Bound<&str>)| {
            let entries = self.records.range::<str, _>(bounds);
            entries.map(|(path, stored)| (path.as_str(), stored.bytes()))
        };
        records(before)
            .chain([(FORMAT_PATH, LEDGER_FORMAT)])
            .chain(records(after))
    }

    /// How many records there are. The file `format` is not one.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// True when there is no record.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The record at a path.
    pub fn get(&self, path: &str) -> Option<&Stored> {
        self.records.get(path)
    }

    /// The records whose paths begin with `start`, also those of unknown format, sorted by path. Every path begins with
    /// the empty text.
    pub fn records_under(&self, start: &str) -> impl Iterator<Item = (&str, &Stored)> {
        self.records
            .range::<str, _>((Included(start), Unbounded))
            .take_while(move |(path, _)| path.starts_with(start))
            .map(|(path, stored)| (path.as_str(), stored))
    }

    /// Adds a record. False when the ledger has it already.
    pub fn insert(&mut self, record: Record) -> bool {
        match self.records.entry(record.path().to_string()) {
            Entry::Occupied(_) => false,
            Entry::Vacant(place) => {
                place.insert(Stored::Known(record));
                true
            }
        }
    }

    /// The union of the two ledgers.
    pub fn merge(&self, other: &Ledger) -> Result<Ledger, MergeError> {
        let all = union(&self.entries(), &other.entries()).map_err(|error| match error {
            UnionError::Conflict(path) => MergeError::Conflict(path.to_string()),
            UnionError::Unsorted { .. } => MergeError::Unsorted,
        })?;
        let owned = |(path, stored): (&str, &Stored)| (path.to_string(), stored.clone());
        Ok(Ledger::of(all.into_iter().map(owned).collect()))
    }

    /// Ok when this ledger only adds to `parent`: every record of `parent` is here with the same bytes.
    /// Otherwise the first path, in path order, that is missing or has other bytes.
    pub fn extends(&self, parent: &Ledger) -> Result<(), String> {
        for (path, stored) in &parent.records {
            let here = self.records.get(path).map(Stored::bytes);
            if here != Some(stored.bytes()) {
                return Err(path.clone());
            }
        }
        Ok(())
    }

    /// How many records are of unknown format.
    pub fn unknown_format(&self) -> usize {
        let is_unknown = |stored: &&Stored| stored.known().is_none();
        self.records.values().filter(is_unknown).count()
    }

    /// Whether any commit or session key occurs among records of unknown format.
    pub fn has_unknown_keys(&self) -> bool {
        !self.unknown.is_empty()
    }

    /// True when a record of unknown format is about this commit: in the directory of the commit in any class, also one
    /// that this version does not know.
    pub fn has_unknown_format_of_commit(&self, commit: &CommitId) -> bool {
        self.unknown.contains(commit.as_str())
    }

    /// The same about a session.
    pub fn has_unknown_format_of_session(&self, session: &SessionId) -> bool {
        self.unknown.contains(session.as_str())
    }

    /// All records with their paths, sorted by path.
    fn entries(&self) -> Vec<(&str, &Stored)> {
        let entries = self.records.iter();
        entries.map(|(path, stored)| (&**path, stored)).collect()
    }

    /// The records of one directory that this version understands, by record ID. `path_of` builds the path of
    /// a record ID in the directory.
    fn directory(&self, path_of: impl Fn(&str) -> Option<String>) -> impl Iterator<Item = &Record> {
        let ends = path_of(FIRST_ID).zip(path_of(LAST_ID));
        ends.into_iter()
            .flat_map(|(first, last)| {
                // Open at the end, because a range with both ends can panic.
                self.records
                    .range::<str, _>((Included(&*first), Unbounded))
                    .take_while(move |(path, _)| **path <= last)
            })
            .filter_map(|(_, stored)| stored.known())
    }
}

/// Why two ledgers have no union. It cannot happen to ledgers that `Ledger::read` accepted, because a path
/// fixes its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeError {
    /// The first path that has different bytes on the two sides.
    Conflict(String),
    /// The records of a side did not come in path order.
    Unsorted,
}

impl fmt::Display for MergeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.describe(f, "git register")
    }
}

impl MergeError {
    /// Explain how to check the ledgers, using the name of the command that was run.
    pub fn for_program<'a>(&'a self, program: &'a str) -> impl fmt::Display + 'a {
        fmt::from_fn(move |f| self.describe(f, program))
    }

    fn describe(&self, f: &mut fmt::Formatter<'_>, program: &str) -> fmt::Result {
        match self {
            MergeError::Conflict(path) => write!(
                f,
                "the two ledgers have different content at {}, so one of them is damaged. Run `{program} verify`",
                path.escape_debug()
            ),
            MergeError::Unsorted => write!(
                f,
                "the ledgers cannot be merged. Run `{program} verify` and report this as a bug"
            ),
        }
    }
}

impl std::error::Error for MergeError {}
