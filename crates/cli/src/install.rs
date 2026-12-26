//! What `init`, `uninstall`, `doctor` and `status` share about the hooks: what is at the places where they go, how they
//! are put there and taken away, and the words for it (ARCHITECTURE section 5.9). The texts and the edits themselves are
//! those of `core::install`.

pub mod agents;
pub mod git_hooks;
pub mod step;

use std::io::ErrorKind;

use register_core::install::Program;
use register_host::{EntryKind, Host, HostError, Layout, Locked};

use crate::advice;
use crate::machine::Machine;
use crate::place::{there, wait_for_lock, wait_for_lock_of_store};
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
    /// The program and the name of the command.
    pub command: &'a str,
    /// The options that a person has to give again to get the same hooks, each with a space before it.
    pub options: &'a str,
}

/// What a file becomes.
pub struct Edit<'a> {
    /// What it holds now, or none when it is not there.
    pub old: Option<&'a [u8]>,
    pub new: &'a [u8],
    pub mode: u32,
}

impl Manner<'_> {
    /// The name of the command, without the program.
    fn name(&self) -> &str {
        let name = self.command.rsplit(' ').next();
        name.unwrap_or(self.command)
    }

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

    /// Gives a file that holds `bytes` another mode, and gives `done` when that went well. A copy takes its place, as with
    /// every change of such a file. Where there is no room for one, the file itself is changed.
    pub fn set_mode(
        &self,
        host: &mut impl Host,
        path: &str,
        (bytes, mode): (&[u8], u32),
        done: Done,
    ) -> Done {
        if self.is_plan {
            return done;
        }
        match host.exchange(path, Some(bytes), bytes, mode) {
            Ok(true) => done,
            Ok(false) => self.changed(),
            // Who may not put a file into the directory may not delete one there either, so the hook stays in effect.
            Err(error) if is_refused(&error) => Done::NotPossible(error.to_string()),
            Err(error) => match host.set_mode(path, bytes, mode) {
                Ok(true) => done,
                Ok(false) | Err(_) => Done::NotPossible(error.to_string()),
            },
        }
    }

    /// Removes a file that holds `old` and has these permission bits, and gives `done` when that went well.
    pub fn delete(
        &self,
        host: &mut impl Host,
        path: &str,
        (old, old_mode): (&[u8], u32),
        done: Done,
    ) -> Done {
        if self.is_plan {
            return done;
        }
        // As late as possible, as `exchange` does it.
        let found = look(host, path, old.len() as u64);
        let is_same =
            matches!(found, File::Regular { bytes, mode } if bytes == old && mode == old_mode);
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
            "somebody else changed it at this moment, so it was left alone; run '{}{}' again",
            self.command, self.options
        ))
    }
}

/// Whether the system does not allow it.
fn is_refused(error: &HostError) -> bool {
    matches!(
        error,
        HostError::Io {
            kind: ErrorKind::PermissionDenied,
            ..
        }
    )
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
pub fn is_directory(host: &mut impl Host, path: &str) -> bool {
    let found = host.target_metadata(path);
    found.is_ok_and(|found| found.kind == EntryKind::Dir)
}

/// Whether a file that can be run is at a path, or behind a link there.
pub fn is_program(host: &mut impl Host, path: &str) -> bool {
    let found = host.target_metadata(path);
    found.is_ok_and(|found| found.kind == EntryKind::File && found.mode & 0o111 != 0)
}

/// Whether there is a `gitregister` on `PATH` that runs.
pub fn is_on_path(host: &mut impl Host) -> bool {
    let ran = host.run("gitregister", &["--version"], b"");
    ran.is_ok_and(|output| output.status == 0)
}

/// What the hooks are to call: the program that runs now, or when its path is of no use to them, the one on `PATH`.
pub fn own_program(machine: &mut impl Machine) -> Program {
    let path = machine.own_path().filter(|path| is_program(machine, path));
    let program = path.and_then(|path| Program::at(&path).ok());
    program.unwrap_or_else(Program::on_path)
}

/// Takes the lock that everybody has who changes the Git hooks (DECISIONS D44), for a command that installs some. None when
/// there is no store under the lock: then somebody deletes the register, and hooks for it would call for nothing. Without a
/// store a lock says little, because the directory with its file can be the next thing to go.
pub fn take_lock_to_install(
    machine: &mut impl Machine,
    layout: &Layout,
    program: &str,
) -> Result<Option<Locked>, String> {
    of_hooks(wait_for_lock_of_store(machine, layout), program)
}

/// The same for a command that removes hooks, which it also does where the register has no store. None when there is no
/// register, for which nothing is created.
pub fn take_lock_to_remove(
    machine: &mut impl Machine,
    layout: &Layout,
    program: &str,
) -> Result<Option<Locked>, String> {
    let of_host = |error| advice::of_host(&error, program);
    if !has_register(machine, layout).map_err(of_host)? {
        return Ok(None);
    }
    let mut locked = wait_for_lock_of_store(machine, layout);
    if locked == Err(HostError::NoStore) && has_register(machine, layout).map_err(of_host)? {
        // A directory without a store in it has a lock too.
        locked = wait_for_lock(machine, &layout.lock());
    }
    of_hooks(locked, program)
}

/// What the answer of the lock means to a command that changes hooks.
fn of_hooks(
    locked: Result<Option<Locked>, HostError>,
    program: &str,
) -> Result<Option<Locked>, String> {
    match locked {
        Ok(Some(lock)) => Ok(Some(lock)),
        Ok(None) => Err("another gitregister command is running; try again.".to_string()),
        // Somebody deleted the register while this waited.
        Err(HostError::NoStore) => Ok(None),
        Err(error) if error.is_not_found() => Ok(None),
        Err(error) => Err(advice::of_host(&error, program)),
    }
}

/// Whether the directory of the register is there.
pub fn has_register(host: &mut impl Host, layout: &Layout) -> Result<bool, HostError> {
    let found = there(host.metadata(&layout.register()))?;
    Ok(found.is_some_and(|found| found.kind == EntryKind::Dir))
}
