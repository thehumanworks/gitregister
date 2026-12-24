//! What `init`, `uninstall`, `doctor` and `status` share about the hooks: what is at the places where they go, how they
//! are put there and taken away, and the words for it (ARCHITECTURE section 5.9). The texts and the edits themselves are
//! those of `core::install`.

pub mod agents;
pub mod git_hooks;
pub mod step;

use std::io::ErrorKind;

use register_core::install::Program;
use register_host::{EntryKind, Host, HostError};

use crate::machine::Machine;
use step::Done;

/// What is at the path of a file that hooks are read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum File {
    Nothing,
    Regular {
        bytes: Vec<u8>,
        /// The permission bits.
        mode: u32,
    },
    /// Something that is never changed.
    Other {
        why: String,
        /// What a program that reads the path gets, as far as it could be read.
        bytes: Option<Vec<u8>>,
    },
}

impl File {
    /// What a reader of the path gets, if there is something to read.
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            File::Nothing => None,
            File::Regular { bytes, .. } => Some(bytes),
            File::Other { bytes, .. } => bytes.as_deref(),
        }
    }
}

/// Looks at a path and does not follow a link in its place, but says what is behind it.
pub fn look(host: &mut impl Host, path: &str, limit: u64) -> File {
    let found = match host.metadata(path) {
        Ok(found) => found,
        Err(error) if is_absent(&error) => return File::Nothing,
        Err(error) => {
            let (why, bytes) = (error.to_string(), None);
            return File::Other { why, bytes };
        }
    };
    let why = match found.kind {
        EntryKind::File => match host.read_file(path, limit) {
            Ok(bytes) => {
                let mode = found.mode & 0o7777;
                return File::Regular { bytes, mode };
            }
            Err(error) => error.to_string(),
        },
        EntryKind::Link => {
            let (why, bytes) = ("it is a symbolic link", host.read_file(path, limit).ok());
            let why = why.to_string();
            return File::Other { why, bytes };
        }
        EntryKind::Dir | EntryKind::Other => "it is not a file".to_string(),
    };
    File::Other { why, bytes: None }
}

/// How a command goes about its changes.
pub struct Manner<'a> {
    /// Whether it only says what it would do.
    pub is_plan: bool,
    /// The command, to run it again.
    pub command: &'a str,
}

/// What a file becomes.
pub struct Edit<'a> {
    /// What it holds now, or none when it is not there.
    pub old: Option<&'a [u8]>,
    pub new: &'a [u8],
    pub mode: u32,
}

impl Manner<'_> {
    /// Writes a file beside its place and puts it there, and gives `done` when that went well.
    pub fn write(&self, host: &mut impl Host, path: &str, edit: &Edit<'_>, done: Done) -> Done {
        if self.is_plan {
            return done;
        }
        match host.exchange(path, edit.old, edit.new, edit.mode) {
            Ok(true) => done,
            Ok(false) => self.changed(),
            Err(error) => Done::NotPossible(error.to_string()),
        }
    }

    /// Removes a file that holds `old`, and gives `done` when that went well.
    pub fn delete(&self, host: &mut impl Host, path: &str, old: &[u8], done: Done) -> Done {
        if self.is_plan {
            return done;
        }
        // As late as possible, as `exchange` does it.
        let is_same = matches!(look(host, path, old.len() as u64), File::Regular { bytes, .. } if bytes == old);
        if !is_same {
            return self.changed();
        }
        match host.remove_file(path) {
            Ok(()) => done,
            Err(error) => Done::NotPossible(error.to_string()),
        }
    }

    fn changed(&self) -> Done {
        Done::NotPossible(format!(
            "somebody else changed it at this moment, so it was left alone; run '{}' again",
            self.command
        ))
    }
}

/// Whether nothing is at a path. A home that is `/dev/null` has nothing below it either.
fn is_absent(error: &HostError) -> bool {
    let is_below_a_file = matches!(
        error,
        HostError::Io {
            kind: ErrorKind::NotADirectory,
            ..
        }
    );
    error.is_not_found() || is_below_a_file
}

/// Whether there is a directory at a path, or behind a link there.
fn is_directory(host: &mut impl Host, path: &str) -> bool {
    let found = host.target_metadata(path);
    found.is_ok_and(|found| found.kind == EntryKind::Dir)
}

/// Whether a file that can be run is at a path, or behind a link there.
pub fn is_program(host: &mut impl Host, path: &str) -> bool {
    let found = host.target_metadata(path);
    found.is_ok_and(|found| found.kind == EntryKind::File && found.mode & 0o111 != 0)
}

/// What the hooks are to call: the program that runs now, or when its path is of no use to them, the one on `PATH`.
pub fn own_program(machine: &mut impl Machine) -> Program {
    let path = machine.own_path().filter(|path| is_program(machine, path));
    let program = path.and_then(|path| Program::at(&path).ok());
    program.unwrap_or_else(Program::on_path)
}
