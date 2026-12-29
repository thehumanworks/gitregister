//! Why the machine gave no answer.

use std::fmt;
use std::io;

use crate::GitVersion;
use crate::discover::OLDEST_GIT;

/// A request that got no answer. It carries paths, names of operations and numbers, and never text that
/// came out of a file or out of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    /// There is no `git` on `PATH`.
    GitNotFound,
    /// Git is older than the oldest supported version.
    GitTooOld(GitVersion),
    /// `git version` printed something that is not a version.
    GitVersionUnknown,
    /// The directory is in no Git repository.
    NotARepository { directory: String },
    /// Git refuses the repository because it belongs to another user.
    NotTrusted { directory: String },
    /// The path of the repository has a line break or is not UTF-8.
    UnsupportedPath { directory: String },
    /// Git could not do something that this crate itself needs.
    GitFailed {
        operation: &'static str,
        status: i32,
    },
    /// A command that is not on the list of those that read was meant for the user's repository.
    NotReading { command: String },
    /// The repository has no store yet.
    NoStore,
    /// There is no such program on `PATH`.
    ProgramNotFound { program: String },
    /// A signal ended the program.
    Killed { program: String, signal: i32 },
    /// The program wrote more than the ceiling, and was ended.
    OutputTooLarge { program: String, limit: u64 },
    /// The file is larger than the caller accepts.
    FileTooLarge { path: String, limit: u64 },
    /// The path is not a regular file.
    NotAFile { path: String },
    /// The directory has more entries than the ceiling.
    TooManyEntries { path: String, limit: usize },
    /// The operating system refused.
    Io {
        operation: &'static str,
        path: String,
        kind: io::ErrorKind,
        code: Option<i32>,
    },
}

impl HostError {
    /// Turns a refusal of the operating system to do `operation` on `path` into an error.
    pub(crate) fn io(operation: &'static str, path: &str) -> impl Fn(io::Error) -> HostError {
        move |error| HostError::Io {
            operation,
            path: path.to_string(),
            kind: error.kind(),
            code: error.raw_os_error(),
        }
    }

    /// True when the file or directory asked for is not there.
    pub fn is_not_found(&self) -> bool {
        matches!(
            self,
            HostError::Io {
                kind: io::ErrorKind::NotFound,
                ..
            }
        )
    }
}

impl std::error::Error for HostError {}

// Paths and program names are written with `{:?}`, so that a control character in one cannot reach a terminal.
impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.describe(f, "git register")
    }
}

impl HostError {
    /// Format only the suggested commands with the name the caller used. A path may contain those same words.
    pub(crate) fn for_program<'a>(&'a self, invoked: &'a str) -> impl fmt::Display + 'a {
        fmt::from_fn(move |f| self.describe(f, invoked))
    }

    fn describe(&self, f: &mut fmt::Formatter<'_>, invoked: &str) -> fmt::Result {
        match self {
            HostError::GitNotFound => {
                write!(f, "git was not found. Install Git, or add it to PATH.")
            }
            HostError::GitTooOld(found) => write!(
                f,
                "Git {found} is too old. Install Git {OLDEST_GIT} or later."
            ),
            HostError::GitVersionUnknown => write!(
                f,
                "`git version` did not print a version. Check which git is first on PATH; Git {OLDEST_GIT} or later is needed."
            ),
            HostError::NotARepository { directory } => write!(
                f,
                "{directory:?} is not in a Git repository. Run the command inside one, or run `git init` first."
            ),
            HostError::NotTrusted { directory } => write!(
                f,
                "Git does not use the repository of {directory:?}, because another user owns it. If you trust it, add its directory to safe.directory: `git config --global --add safe.directory <directory>`."
            ),
            HostError::UnsupportedPath { directory } => write!(
                f,
                "The path of the repository of {directory:?} has a line break or is not valid UTF-8, so it cannot be recorded. Move the repository to another path."
            ),
            HostError::GitFailed { operation, status } => write!(
                f,
                "`git {operation}` failed with status {status}. Check the repository with `git fsck`, and its configuration with `git config --list`."
            ),
            HostError::NotReading { command } => write!(
                f,
                "`git {command}` was not run, because it is not known to leave the repository as it is. This is a bug of gitregister; please report it."
            ),
            HostError::NoStore => write!(
                f,
                "This repository has no register yet. Run `{invoked} init`."
            ),
            HostError::ProgramNotFound { program } => write!(
                f,
                "{program:?} was not found. Install it, or add it to PATH."
            ),
            HostError::Killed { program, signal } => write!(
                f,
                "{program:?} was ended by signal {signal}. Run the command again."
            ),
            HostError::OutputTooLarge { program, limit } => write!(
                f,
                "{program:?} wrote more than {limit} bytes and was stopped."
            ),
            HostError::FileTooLarge { path, limit } => {
                write!(
                    f,
                    "{path:?} is larger than {limit} bytes, so it was not read."
                )
            }
            HostError::NotAFile { path } => write!(f, "{path:?} is not a regular file."),
            HostError::TooManyEntries { path, limit } => {
                write!(f, "The directory {path:?} has more than {limit} entries.")
            }
            HostError::Io {
                operation,
                path,
                kind,
                code,
            } => {
                write!(f, "Cannot {operation} {path:?}: {kind}")?;
                match code {
                    Some(code) => write!(f, " (os error {code})."),
                    None => write!(f, "."),
                }
            }
        }
    }
}
