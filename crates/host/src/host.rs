//! What the rest of the program may ask of the machine.

use std::io::ErrorKind;
use std::time::Duration;

use crate::forge::Bounds;
use crate::{HostError, Layout};

/// How long a Git that waits for a person may take before the person is told what it waits for (ARCHITECTURE section 5.5,
/// "Signing").
pub const PATIENCE: Duration = Duration::from_secs(2);

/// How long a command waits for others before the person who typed it is told (ARCHITECTURE section 7.5).
const UNTIL_TOLD: Duration = Duration::from_secs(1);

/// How long one command has waited for other commands of gitregister so far, however often, and whether the person who typed
/// it was told.
#[derive(Debug, Default)]
pub struct Waits {
    time: Duration,
    is_told: bool,
}

impl Waits {
    /// Counts some more time of waiting.
    pub fn add(&mut self, time: Duration) {
        self.time = self.time.saturating_add(time);
    }

    /// Whether the person has to be told now, asked while the command still waits. It is so once.
    pub fn is_due(&mut self) -> bool {
        let is_due = !self.is_told && self.time >= UNTIL_TOLD;
        self.is_told |= is_due;
        is_due
    }
}

/// The repository that a Git command works on. For the last two a host makes a small repository with links to that part of
/// the store for each command, and removes it. A machine without such links gives an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repo {
    /// The user's repository. Only the commands of [`crate::CODE_COMMANDS`] run on it, which write nothing, and those that
    /// set or remove the hooks of gitregister in its configuration.
    Code,
    /// The private repository `register/store.git` inside it.
    Store,
    /// The single objects of the store and nothing else: no pack and no other repository. Only `cat-file` runs on it.
    Loose,
    /// The packs of the store and nothing else, in the same way.
    Packs,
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
    /// The filesystem has no such locks: the system said that this is not supported.
    Unsupported,
}

/// What a name in a directory stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A regular file.
    File,
    /// A directory.
    Dir,
    /// A symbolic link, wherever it leads.
    Link,
    /// Anything else, for example a socket.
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
    /// The size of a regular file in bytes, 0 for anything else.
    pub size: u64,
    /// What it is.
    pub kind: EntryKind,
}

/// The machine, as the rest of the program sees it. A path that is not absolute starts at the working
/// directory of the host. The methods that write a file create the directories above it, readable by
/// their owner only. In the register of the repository that the host has found they create what is missing below it and
/// never the register itself. When somebody has deleted that, or is deleting it, a write that fails says
/// [`HostError::NoStore`]. The machine in memory finds no repository, so it creates every directory.
pub trait Host {
    /// A porcelain blame by the rules of [`Host::git`]. The text following each `summary ` may be empty.
    fn blame(&mut self, args: &[&str]) -> Result<Output, HostError> {
        self.git(Repo::Code, args, b"")
    }

    /// Runs `git` on one of the two repositories, with the rules of ARCHITECTURE section 7.1. While this host holds the lock of
    /// the store, a command of [`crate::STORE_WRITERS`] on the store keeps that lock until it has ended, and what it prints as
    /// errors is lost, but for `index-pack` without an input. A `fetch` and a `push` of [`crate::transport`] keep the lock too.
    ///
    /// Two commands on the store only look at objects: `cat-file --batch-check --buffer` and `cat-file --batch --buffer`. A
    /// host may let one process answer all of them until it starts a program that can change the store, or ends. What that
    /// process prints as errors is lost. The answers are the same. Each is about the store at the time of its question, so
    /// a caller that wrote, or that waited for somebody else who did, asks again and has nothing else to do: a new object is
    /// found, also when an earlier answer said that it is missing, and a name that begins with a ref is looked up again.
    fn git(&mut self, repo: Repo, args: &[&str], stdin: &[u8]) -> Result<Output, HostError>;
    /// The same for the one command that can wait for a person. `waits` is called once when Git is still at work after
    /// [`crate::PATIENCE`], and while it is. A host without a clock of its own never calls it.
    fn git_with_a_person(
        &mut self,
        repo: Repo,
        args: &[&str],
        stdin: &[u8],
        _waits: &mut dyn FnMut(),
    ) -> Result<Output, HostError> {
        self.git(repo, args, stdin)
    }
    /// The same, and what Git prints takes the place of what is in `printed`, whose memory is used again: whoever asks for
    /// one large answer after the other and makes room for the largest first holds no more than that. Only the process that
    /// answers questions about the objects of the store brings memory of its own. It gives the exit status, and what Git
    /// prints as errors is lost. After an error of this call nobody knows what is in `printed`.
    fn git_into(
        &mut self,
        repo: Repo,
        args: &[&str],
        stdin: &[u8],
        printed: &mut Vec<u8>,
    ) -> Result<i32, HostError> {
        let output = self.git(repo, args, stdin)?;
        printed.clear();
        printed.extend_from_slice(&output.stdout);
        Ok(output.status)
    }
    /// The entries of a HEAD reflog the drain needs, newest first. Each line gives a commit name, a space and an
    /// action. The part after the first `: ` may be omitted. A real host discards it while reading Git's output.
    fn reflog_actions(&mut self, head: &str, newest: usize) -> Result<Output, HostError> {
        let count = format!("--max-count={newest}");
        self.git(Repo::Code, &reflog_actions(head, &count), b"")
    }
    /// Runs another program, such as `ps`.
    fn run(&mut self, program: &str, args: &[&str], stdin: &[u8]) -> Result<Output, HostError>;
    /// Runs a program that asks a forge, for [`crate::forge::ask`], or one that unpacks a file, for [`crate::unpack::unpack`].
    /// It has the environment that this program was started with, without what ties Git to a repository and what gitregister
    /// sets for a Git of its own. What it prints as errors is lost. Past one of the bounds it is ended: the error is
    /// [`HostError::OutputTooLarge`], or [`HostError::Io`] with the kind [`ErrorKind::TimedOut`].
    fn run_within(
        &mut self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
        bounds: Bounds,
    ) -> Result<Output, HostError>;

    /// Starts this binary in the background and does not wait for it.
    fn spawn_detached(&mut self, args: &[&str]) -> Result<(), HostError>;
    /// The content of a regular file, unless it is larger than `limit` bytes. A symbolic link to one is
    /// followed.
    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError>;
    /// The first bytes of a regular file, at most `limit` and all of them when it has fewer. A symbolic link to one is
    /// followed.
    fn read_start(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError>;
    /// Replaces a file. Whatever happens, the old content or the new is there, never a part.
    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError>;
    /// The same for a file that can be made again, so nobody waits until the content is on the disk (DECISIONS D39).
    /// After a power cut the file can be missing, empty, cut short, or have its old content.
    fn write_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError>;
    /// Creates the directory and the parents that are absent, but returns false if the final name is taken.
    fn create_directory(&mut self, path: &str) -> Result<bool, HostError>;
    /// Replaces the file at path from a temporary file in an existing directory. Creates the target's parents
    /// only. A drain whose directory disappeared cannot write a state file (D85).
    fn write_from(&mut self, directory: &str, path: &str, bytes: &[u8]) -> Result<(), HostError>;
    /// Removes temporary files of gitregister older than the given age from this one directory.
    fn remove_temporaries(&mut self, directory: &str, age: u64) -> Result<u64, HostError>;
    /// Creates a file, or gives false when the name is taken. It is for a hook, which does not wait until the content is on
    /// the disk (DECISIONS D39). Other processes see a whole file or none. After a power cut it can be missing, empty or cut
    /// short.
    fn create_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError>;
    /// The same for several files in one directory, for whoever must not see some of them without the others. All contents
    /// are written first, and then the files get their names one after another, with nothing between. A name that is taken is
    /// false in its place. When a content cannot be written, no file gets its name.
    fn create_all_unsynced(&mut self, files: &[(String, &[u8])]) -> Result<Vec<bool>, HostError>;
    /// Create a private file without replacing a user file, even at a staging name. Wait for the
    /// bytes to reach disk before publication. False means another entry holds the final name.
    fn create_user_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError> {
        self.exchange(path, None, bytes, 0o600)
    }
    /// Replaces a regular file that is there, and keeps its mode. It is for a hook as well and does not wait either.
    fn replace_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError>;
    /// Puts `new` in the place of a regular file whose content is still `old`, or, without `old`, where nothing is. The file
    /// has the permission bits `mode` then. False, and nothing is changed, when something else is there by now, also a
    /// symbolic link. It is for a file that others change too. It waits for the disk.
    fn exchange(
        &mut self,
        path: &str,
        old: Option<&[u8]>,
        new: &[u8],
        mode: u32,
    ) -> Result<bool, HostError>;
    /// Gives a regular file whose content is still `old` the permission bits `mode`, where it is. That needs no room on the
    /// disk, so it is for a file that [`Host::exchange`] found no room for. False, and nothing is changed, when something
    /// else is there by now, or when the file has another name too, because it would have the bits under that one as well.
    fn set_mode(&mut self, path: &str, old: &[u8], mode: u32) -> Result<bool, HostError>;
    /// Adds a line with one write at the end of a file, which it creates in a directory that is there.
    fn append(&mut self, path: &str, line: &[u8]) -> Result<(), HostError>;
    /// Gives a file another name in the same filesystem. It replaces a file that has that name, and creates the directory
    /// for it.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), HostError>;
    /// Removes one file and says whether this caller removed it. The answer and
    /// removal are a single operation. A host that cannot tell leaves the file.
    fn remove_if_present(&mut self, path: &str) -> Result<bool, HostError> {
        Err(HostError::Io {
            operation: "remove",
            path: path.to_string(),
            kind: ErrorKind::Unsupported,
            code: None,
        })
    }
    /// Removes a file. One that is not there counts as removed.
    fn remove_file(&mut self, path: &str) -> Result<(), HostError>;
    /// Removes a directory that is empty, but for temporary files of this program, which no listing shows and which go with it. So
    /// it is for a directory that nobody writes to any more. One that is not there counts as removed.
    fn remove_dir(&mut self, path: &str) -> Result<(), HostError>;
    /// What a directory holds, unless it has more than [`crate::MAX_DIR_ENTRIES`] entries.
    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError>;
    /// Shows `see` the name and the kind of each entry of a directory, in no order and however many there are, until it
    /// says false. The name is none when it is not UTF-8. A temporary file of this program is not shown.
    fn visit_dir(
        &mut self,
        path: &str,
        see: &mut dyn FnMut(Option<&str>, EntryKind) -> bool,
    ) -> Result<(), HostError>;
    /// Moves the entries of a directory whose names are not UTF-8, and which no other call can name, into the directory
    /// `aside`, where they keep their names. It takes no more than [`crate::MAX_DIR_ENTRIES`] and says how many it moved. One
    /// that cannot be moved stays. A host that has no such names moves none.
    fn move_unnamed(&mut self, _path: &str, _aside: &str) -> Result<usize, HostError> {
        Ok(0)
    }
    /// What the filesystem says about a file or a directory. A symbolic link is not followed.
    fn metadata(&mut self, path: &str) -> Result<Metadata, HostError>;
    /// The same about what a symbolic link leads to in the end. For anything else it is what [`Host::metadata`] says.
    fn target_metadata(&mut self, path: &str) -> Result<Metadata, HostError>;
    /// One absolute name for a path, wherever the program is started. It looks at nothing, so it is for comparing and not
    /// for opening: `..` takes away the name before it, also when that is a symbolic link.
    fn absolute(&self, path: &str) -> Result<String, HostError>;
    /// The absolute name of something that is there, without any symbolic link in it.
    fn resolve(&mut self, path: &str) -> Result<String, HostError>;
    /// What a symbolic link says it leads to, whether that is there or not. It can be a relative path, which starts at the
    /// directory of the link.
    fn read_link(&mut self, path: &str) -> Result<String, HostError>;
    /// Takes the lock on a file, which it creates in a directory that is there, and which stays. It never waits. The
    /// operating system releases the lock when this process ends, however it ends, and every Git that was given it has
    /// ended too.
    /// An error says nothing about others, who can have the lock or get it: whoever gets one must not write.
    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError>;
    /// What [`Host::try_lock`] would answer now, or none when there is no such file. It creates nothing and has no lock
    /// afterwards. A lock of this host counts as taken.
    fn probe_lock(&mut self, path: &str) -> Result<Option<Locked>, HostError>;
    /// Gives up a lock of this host. One that it does not hold counts as released. A Git that was given the lock and is
    /// still at work keeps it.
    fn unlock(&mut self, path: &str) -> Result<(), HostError>;
    /// A variable of the environment the program was started with, if it is there and is UTF-8.
    fn env(&self, name: &str) -> Option<String>;
    /// The original value, for a path override where an invalid value must never select the default.
    fn env_os(&self, name: &str) -> Option<std::ffi::OsString> {
        self.env(name).map(Into::into)
    }
    /// Nanoseconds since 1970-01-01 UTC.
    fn now(&self) -> u64;

    /// Whether the register has no store: there never was one, or somebody has deleted it, or is deleting it now, which
    /// takes the store first. Only the creation of a store writes the files that this looks for. Directories say nothing,
    /// because a Git that was at work makes those above its own files again (ARCHITECTURE section 5.9). A store that has
    /// one of the two files is damaged and not gone.
    fn has_no_store(&mut self, layout: &Layout) -> Result<bool, HostError> {
        for name in ["HEAD", "config"] {
            match self.metadata(&format!("{}/{name}", layout.store())) {
                Err(error) if error.is_not_found() => {}
                // A file has the name of the store, or of the register.
                Err(HostError::Io {
                    kind: ErrorKind::NotADirectory,
                    ..
                }) => return Ok(false),
                found => return found.map(|_| false),
            }
        }
        Ok(true)
    }

    /// The first of the register's own directories and files that is a symbolic link, if one is (ARCHITECTURE section
    /// 7.2). A command asks before it writes and stops then. It says how things are at this moment: something that is
    /// exchanged for a link between this look and a write is not noticed.
    fn link_in_register(&mut self, layout: &Layout) -> Result<Option<String>, HostError> {
        if let Some(link) = self.link_among_own_names(layout)? {
            return Ok(Some(link));
        }
        let state = format!("{}/state", layout.register());
        let entries = there(self.list_dir(&state))?.map_or(Vec::new(), |listing| listing.entries);
        let link = entries.iter().find(|entry| entry.kind == EntryKind::Link);
        Ok(link.map(|entry| format!("{state}/{}", entry.name)))
    }

    /// The same without a look at what `state` holds: a fixed number of questions. It is for a hook, which lists no
    /// directory and changes nothing in `state`.
    fn link_among_own_names(&mut self, layout: &Layout) -> Result<Option<String>, HostError> {
        let register = layout.register();
        let own = OWN_NAMES.map(|name| format!("{register}/{name}"));
        for path in [register.clone()].into_iter().chain(own) {
            match there(self.metadata(&path))? {
                Some(found) if found.kind == EntryKind::Link => return Ok(Some(path)),
                None if path == register => return Ok(None),
                _ => {}
            }
        }
        Ok(None)
    }
}

/// What the register has, beside the directories in `state`.
const OWN_NAMES: [&str; 8] = [
    "store.git",
    "state",
    "events",
    "events/failed",
    "lock",
    "log",
    "log.1",
    "signing",
];

/// None for what is not there, also because what should be a directory above it is none.
fn there<T>(answer: Result<T, HostError>) -> Result<Option<T>, HostError> {
    match answer {
        Err(HostError::Io {
            kind: ErrorKind::NotFound | ErrorKind::NotADirectory,
            ..
        }) => Ok(None),
        answer => answer.map(Some),
    }
}

/// The exact form guarded by `code_commands::reads_reflog`, also used by the fake host.
pub(crate) fn reflog_actions<'a>(head: &'a str, count: &'a str) -> [&'a str; 9] {
    [
        "log",
        "-g",
        "--no-show-signature",
        "--no-mailmap",
        "-s",
        "--format=%H %gs",
        count,
        head,
        "--",
    ]
}
