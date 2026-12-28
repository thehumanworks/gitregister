//! Reading a ledger tree, which may come from a remote and is not trusted.

use std::fmt;

use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::{self, FORMAT_PATH, LEDGER_FORMAT, LedgerPath, RecordPath};
use register_kernel::sha256::hex_digest;

use super::{Ledger, Stored};
use crate::record::{self, EnvelopeKey, Parsed, RecordError};

/// The mode of a regular file, the only one that a ledger tree has.
pub const MODE_FILE: u32 = 0o100644;

/// The classes of the types that this version knows. A type that it does not know has another one.
const KNOWN_CLASSES: [&str; 4] = ["links", "voids", "sessions", "tombstones"];

/// One file of a Git tree. The paths imply the directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leaf<'a> {
    /// The path from the top of the tree.
    pub path: &'a str,
    /// The mode that Git has for the entry.
    pub mode: u32,
    /// The blob.
    pub content: Content<'a>,
}

/// What the host knows of a blob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content<'a> {
    /// All of its bytes.
    Bytes(&'a [u8]),
    /// A blob that the host did not load, because it is large.
    Measured {
        /// Its size.
        bytes: u64,
        /// The SHA-256 of its bytes, as lowercase hex.
        sha256: &'a str,
    },
}

/// Why a tree is not a ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeError {
    /// The first offending path in path order. It can be any text that the tree has as a path.
    pub path: String,
    /// What is wrong there.
    pub problem: TreeProblem,
}

/// What is wrong with a file of a tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeProblem {
    /// The file `format` is missing.
    NoFormat,
    /// The file `format` names another format or version.
    BadFormat,
    /// The entry is not a regular file without the executable bit.
    Mode,
    /// The path is not one that a record can have.
    Shape,
    /// The blob is larger than a record can be.
    TooLarge,
    /// The blob is not a valid record.
    Record(RecordError),
    /// The record belongs at another path.
    NotAtItsPath,
    /// The tree has the path more than once.
    Repeated,
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The path comes from a tree that anybody may have written.
        write!(f, "not a valid ledger: {}: ", self.path.escape_debug())?;
        match &self.problem {
            TreeProblem::NoFormat => write!(f, "this file is missing"),
            TreeProblem::BadFormat => write!(
                f,
                "this is not ledger format 1; a newer gitregister may be able to read it"
            ),
            TreeProblem::Mode => write!(f, "this is not a regular file with mode 100644"),
            TreeProblem::Shape => write!(f, "a ledger has no file at such a path"),
            TreeProblem::TooLarge => {
                write!(f, "larger than the {MAX_CANONICAL_BYTES} bytes of a record")
            }
            TreeProblem::Record(error) => write!(f, "{error}"),
            TreeProblem::NotAtItsPath => write!(f, "the record belongs at another path"),
            TreeProblem::Repeated => write!(f, "the tree has this path more than once"),
        }
    }
}

impl std::error::Error for TreeError {}

/// The files of a tree, which can come in any order and a few at a time.
#[derive(Debug)]
pub struct Files {
    /// Each with what `check` says of it.
    files: Vec<(String, Result<Option<Stored>, TreeProblem>)>,
}

impl Files {
    /// No file yet, and room for `count` of them.
    pub fn with_capacity(count: usize) -> Files {
        Files {
            files: Vec::with_capacity(count),
        }
    }

    /// Adds a file. What is wrong with it is told in the end.
    pub fn add(&mut self, leaf: &Leaf<'_>) {
        self.files.push((leaf.path.to_string(), check(leaf)));
    }

    /// The ledger that the files are, or the first problem in path order.
    pub fn ledger(self) -> Result<Ledger, TreeError> {
        let mut files = self.files;
        files.sort_by(|(one, _), (other, _)| one.cmp(other));
        let mut records = Vec::with_capacity(files.len());
        let mut has_format = false;
        let mut files = files.into_iter().peekable();
        while let Some((path, checked)) = files.next() {
            if !has_format && path.as_str() > FORMAT_PATH {
                break;
            }
            let is_repeated = files.peek().is_some_and(|(next, _)| *next == path);
            let checked = if is_repeated {
                Err(TreeProblem::Repeated)
            } else {
                checked
            };
            match checked {
                Ok(Some(stored)) => records.push((path, stored)),
                Ok(None) => has_format = true,
                Err(problem) => return Err(TreeError { path, problem }),
            }
        }
        if !has_format {
            return Err(TreeError {
                path: FORMAT_PATH.to_string(),
                problem: TreeProblem::NoFormat,
            });
        }
        Ok(Ledger::of(records.into_iter().collect()))
    }
}

/// The record in a file, or `None` for the file `format`.
fn check(leaf: &Leaf<'_>) -> Result<Option<Stored>, TreeProblem> {
    if leaf.mode != MODE_FILE {
        return Err(TreeProblem::Mode);
    }
    let is_format = leaf.path == FORMAT_PATH;
    // `format` is not a class: a tree cannot hold a file and a directory of one name.
    let place = names::parse_record_path(leaf.path).filter(|place| place.class != FORMAT_PATH);
    if place.is_none() && !is_format {
        return Err(TreeProblem::Shape);
    }
    let bytes = match leaf.content {
        Content::Bytes(bytes) if bytes.len() <= MAX_CANONICAL_BYTES => bytes,
        Content::Bytes(_) | Content::Measured { .. } => return Err(TreeProblem::TooLarge),
    };
    let Some(place) = place else {
        return if bytes == LEDGER_FORMAT {
            Ok(None)
        } else {
            Err(TreeProblem::BadFormat)
        };
    };
    let (stored, is_at_its_path) = match record::parse(bytes).map_err(TreeProblem::Record)? {
        Parsed::Known(record) => {
            let is_at_its_path = record.path() == leaf.path;
            (Stored::Known(record), is_at_its_path)
        }
        Parsed::Unknown { t, v, key } => {
            let is_at_its_path = is_unknown_at(leaf.path, place, &t, key.as_ref(), bytes);
            let bytes = bytes.to_vec();
            (Stored::Unknown { t, v, key, bytes }, is_at_its_path)
        }
    };
    if is_at_its_path {
        Ok(Some(stored))
    } else {
        Err(TreeProblem::NotAtItsPath)
    }
}

/// True when `path`, whose parts are `place`, is where the envelope rules of FORMATS section 3.0 put a record
/// of unknown format of type `t`.
fn is_unknown_at(
    path: &str,
    place: RecordPath<'_>,
    t: &str,
    key: Option<&EnvelopeKey>,
    bytes: &[u8],
) -> bool {
    let id = hex_digest(bytes);
    let record = id.as_str();
    let own = match key {
        // What a type that this version does not know says about its key is not known either.
        None => return place.record == record && !KNOWN_CLASSES.contains(&place.class),
        Some(EnvelopeKey::Commit(commit)) => {
            let commit = commit.as_str();
            if t == "link" {
                LedgerPath::Link { commit, record }
            } else {
                LedgerPath::Void { commit, record }
            }
        }
        Some(EnvelopeKey::Session(session)) => {
            let session = session.id().as_str();
            if t == "session" {
                LedgerPath::Session { session, record }
            } else {
                LedgerPath::Tombstone { session, record }
            }
        }
    };
    names::ledger_path(own).as_deref() == Some(path)
}
