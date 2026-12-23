//! What `init` writes and `uninstall` removes (ARCHITECTURE section 5.9), as functions of the bytes of a file: the shell
//! text that calls the program, its place in the hooks of Git ([`git`]) and in the files of the agents ([`agent`]).
//!
//! Nothing here looks at a file. The caller reads, asks what to do, and writes what it is given.

pub mod agent;
pub mod git;
mod shell;

pub use shell::{BadPath, Program};

/// What becomes of a file that something is added to, or that agents' hooks are removed from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// The file has the right bytes already.
    Unchanged,
    /// The file gets these bytes.
    Write(Vec<u8>),
}
