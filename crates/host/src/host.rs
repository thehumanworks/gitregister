//! What the rest of the program may ask of the machine.

use crate::HostError;

/// The repository that a Git command works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repo {
    /// The user's repository. Nothing writes to it: only the commands of [`crate::CODE_COMMANDS`] run on it.
    Code,
    /// The private repository `register/store.git` inside it.
    Store,
}

/// What a program that ended by itself gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// The exit status. For plumbing a status other than 0 is an answer, not a failure of the host.
    pub status: i32,
    /// Everything it wrote to standard output.
    pub stdout: Vec<u8>,
    /// The first 64 KiB it wrote to standard error. It can quote anything, so it is never logged.
    pub stderr: Vec<u8>,
}

/// The answer to a request for a lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locked {
    /// This host has it now.
    Held,
    /// It is taken, by another host or by this one.
    Busy,
    /// The filesystem has no such locks.
    Unsupported,
}

/// What a name in a directory stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A regular file.
    File,
    /// A directory.
    Dir,
    /// Anything else, for example a symbolic link. Links are not followed.
    Other,
}

/// One name in a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    /// The name, without the directory.
    pub name: String,
    /// What it stands for.
    pub kind: EntryKind,
    /// The size of a regular file in bytes, 0 for anything else.
    pub size: u64,
}

/// The content of a directory.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    /// The entries whose names are UTF-8, in the byte order of the names.
    pub entries: Vec<DirEntry>,
    /// How many names were left out because they are not UTF-8.
    pub not_utf8: usize,
}

/// What the filesystem keeps beside the content of a file or a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metadata {
    /// The permission bits, as `chmod` takes them.
    pub mode: u32,
    /// When the content was changed last, in nanoseconds since 1970-01-01 UTC, like [`Host::now`].
    pub modified: u64,
}

/// The machine, as the rest of the program sees it. A path that is not absolute starts at the working
/// directory of the host. The methods that write a file create the directories above it, readable by
/// their owner only.
pub trait Host {
    /// Runs `git` on one of the two repositories, with the rules of ARCHITECTURE section 7.1. While this host holds the
    /// lock of the store, a command of [`crate::STORE_WRITERS`] on the store keeps that lock until it has ended, and
    /// what it prints as errors is lost.
    fn git(&mut self, repo: Repo, args: &[&str], stdin: &[u8]) -> Result<Output, HostError>;
    /// Runs another program: `gh`, `glab`, `curl`, `ps`.
    fn run(&mut self, program: &str, args: &[&str], stdin: &[u8]) -> Result<Output, HostError>;
    /// Starts this binary in the background and does not wait for it.
    fn spawn_detached(&mut self, args: &[&str]) -> Result<(), HostError>;
    /// The content of a regular file, unless it is larger than `limit` bytes. A symbolic link to one is
    /// followed.
    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError>;
    /// Replaces a file. Whatever happens, the old content or the new is there, never a part.
    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError>;
    /// Creates a file that is whole or not there. False when the name is taken.
    fn create_exclusive(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError>;
    /// Adds a line with one write at the end of a file, which it creates.
    fn append(&mut self, path: &str, line: &[u8]) -> Result<(), HostError>;
    /// Gives a file another name in the same filesystem. It replaces a file that has that name.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), HostError>;
    /// Removes a file. One that is not there counts as removed.
    fn remove_file(&mut self, path: &str) -> Result<(), HostError>;
    /// Removes a directory that is empty. One that is not there counts as removed.
    fn remove_dir(&mut self, path: &str) -> Result<(), HostError>;
    /// What a directory holds, unless it has more than [`crate::MAX_DIR_ENTRIES`] entries.
    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError>;
    /// What the filesystem says about a file or a directory. A symbolic link is not followed.
    fn metadata(&mut self, path: &str) -> Result<Metadata, HostError>;
    /// Takes the lock on a file, which it creates and which stays. It never waits. The operating system
    /// releases the lock when this process ends, however it ends, and every Git that was given it has ended too.
    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError>;
    /// Gives up a lock of this host. One that it does not hold counts as released. A Git that was given the lock and is
    /// still at work keeps it.
    fn unlock(&mut self, path: &str) -> Result<(), HostError>;
    /// A variable of the environment the program was started with, if it is there and is UTF-8.
    fn env(&self, name: &str) -> Option<String>;
    /// Nanoseconds since 1970-01-01 UTC.
    fn now(&self) -> u64;
}
