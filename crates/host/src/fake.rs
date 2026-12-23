//! A machine in memory, for the tests of the crates above.
//!
//! Files, directories, locks, the clock and the environment behave as on the real one; the tests of this
//! crate run the same cases against both. Programs do not run: a test says which calls it expects, in
//! order, and what each answers.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::ErrorKind;

use crate::{
    DirEntry, EntryKind, Host, HostError, Listing, Locked, MAX_DIR_ENTRIES, Metadata, Output, Repo,
    code_commands,
};

/// A call of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// [`Host::git`].
    Git {
        repo: Repo,
        args: Vec<String>,
        stdin: Vec<u8>,
    },
    /// [`Host::run`].
    Run {
        program: String,
        args: Vec<String>,
        stdin: Vec<u8>,
    },
}

impl Call {
    /// A call of `git`.
    pub fn git(repo: Repo, args: &[&str], stdin: &[u8]) -> Call {
        let (args, stdin) = (strings(args), stdin.to_vec());
        Call::Git { repo, args, stdin }
    }

    /// A call of another program.
    pub fn run(program: &str, args: &[&str], stdin: &[u8]) -> Call {
        Call::Run {
            program: program.to_string(),
            args: strings(args),
            stdin: stdin.to_vec(),
        }
    }
}

/// The machine in memory. A test sets the public fields as it needs them.
#[derive(Debug, Clone, Default)]
pub struct FakeHost {
    /// What [`Host::now`] answers.
    pub now: u64,
    /// What [`Host::env`] answers from.
    pub env: BTreeMap<String, String>,
    /// Locks that another process holds.
    pub locked_elsewhere: BTreeSet<String>,
    /// Whether the filesystem has no locks.
    pub without_locks: bool,
    /// What [`Host::metadata`] answers for these paths. For others that are there it answers 0600 for a file, 0700 for
    /// a directory, and the time that it is now.
    pub metadata: BTreeMap<String, Metadata>,
    /// The arguments of each background start, in order.
    pub spawned: Vec<Vec<String>>,
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
    locks: BTreeSet<String>,
    expected: VecDeque<(Call, Result<Output, HostError>)>,
    unexpected: Vec<Call>,
}

impl FakeHost {
    /// An empty machine at time 0.
    pub fn new() -> FakeHost {
        FakeHost::default()
    }

    /// Adds `call` to the calls that are expected, with its answer.
    pub fn expect(&mut self, call: Call, answer: Result<Output, HostError>) {
        self.expected.push_back((call, answer));
    }

    /// The calls that came and were not the next one expected, or that no host runs. Each got an error.
    pub fn unexpected(&self) -> &[Call] {
        &self.unexpected
    }

    /// How many expected calls did not come yet.
    pub fn missing(&self) -> usize {
        self.expected.len()
    }

    /// The content of a file, if it is there.
    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }

    fn answer(&mut self, call: Call, program: &str) -> Result<Output, HostError> {
        match self.expected.pop_front() {
            Some((expected, answer)) if expected == call => answer,
            next => {
                if let Some(next) = next {
                    self.expected.push_front(next);
                }
                self.unexpected.push(call);
                Err(HostError::ProgramNotFound {
                    program: program.to_string(),
                })
            }
        }
    }

    /// Puts a file at `path` and the directories above it.
    fn put(
        &mut self,
        operation: &'static str,
        path: &str,
        bytes: Vec<u8>,
    ) -> Result<(), HostError> {
        if self.dirs.contains(path) {
            return Err(refusal(operation, path, ErrorKind::IsADirectory));
        }
        self.make_parents(operation, path)?;
        self.files.insert(path.to_string(), bytes);
        Ok(())
    }

    fn make_parents(&mut self, operation: &'static str, path: &str) -> Result<(), HostError> {
        let parents = path.match_indices('/').filter_map(|(at, _)| path.get(..at));
        for parent in parents.filter(|parent| !parent.is_empty()) {
            if self.files.contains_key(parent) {
                return Err(refusal(operation, path, ErrorKind::NotADirectory));
            }
            self.dirs.insert(parent.to_string());
        }
        Ok(())
    }
}

impl Host for FakeHost {
    fn git(&mut self, repo: Repo, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        let call = Call::git(repo, args, stdin);
        if let Err(refused) = code_commands::check(repo, args) {
            self.unexpected.push(call);
            return Err(refused);
        }
        self.answer(call, "git")
    }

    fn run(&mut self, program: &str, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        self.answer(Call::run(program, args, stdin), program)
    }

    fn spawn_detached(&mut self, args: &[&str]) -> Result<(), HostError> {
        self.spawned.push(strings(args));
        Ok(())
    }

    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        let path_string = path.to_string();
        match self.files.get(path) {
            Some(bytes) if bytes.len() as u64 > limit => Err(HostError::FileTooLarge {
                path: path_string,
                limit,
            }),
            Some(bytes) => Ok(bytes.clone()),
            None if self.dirs.contains(path) => Err(HostError::NotAFile { path: path_string }),
            None => Err(refusal("read", path, ErrorKind::NotFound)),
        }
    }

    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        self.put("write", path, bytes.to_vec())
    }

    fn create_exclusive(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError> {
        if self.files.contains_key(path) || self.dirs.contains(path) {
            return Ok(false);
        }
        self.put("create", path, bytes.to_vec()).map(|()| true)
    }

    fn append(&mut self, path: &str, line: &[u8]) -> Result<(), HostError> {
        let mut bytes = self.files.get(path).cloned().unwrap_or_default();
        bytes.extend_from_slice(line);
        self.put("append to", path, bytes)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), HostError> {
        let Some(bytes) = self.files.remove(from) else {
            return Err(refusal("rename", from, ErrorKind::NotFound));
        };
        self.put("rename", to, bytes.clone()).inspect_err(|_| {
            self.files.insert(from.to_string(), bytes);
        })
    }

    fn remove_file(&mut self, path: &str) -> Result<(), HostError> {
        self.files.remove(path);
        Ok(())
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), HostError> {
        if self.files.contains_key(path) {
            return Err(refusal("remove", path, ErrorKind::NotADirectory));
        }
        let start = format!("{path}/");
        let mut below = self.files.keys().chain(&self.dirs);
        if below.any(|entry| entry.starts_with(&start)) {
            return Err(refusal("remove", path, ErrorKind::DirectoryNotEmpty));
        }
        self.dirs.remove(path);
        Ok(())
    }

    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError> {
        if !self.dirs.contains(path) {
            return Err(refusal("list", path, ErrorKind::NotFound));
        }
        let name = |entry: &str| {
            let name = entry.strip_prefix(path)?.strip_prefix('/')?;
            (!name.contains('/')).then(|| name.to_string())
        };
        let mut entries: Vec<DirEntry> = Vec::new();
        for (file, bytes) in &self.files {
            entries.extend(name(file).map(|name| DirEntry {
                name,
                kind: EntryKind::File,
                size: bytes.len() as u64,
            }));
        }
        for dir in &self.dirs {
            entries.extend(name(dir).map(|name| DirEntry {
                name,
                kind: EntryKind::Dir,
                size: 0,
            }));
        }
        if entries.len() > MAX_DIR_ENTRIES {
            return Err(HostError::TooManyEntries {
                path: path.to_string(),
                limit: MAX_DIR_ENTRIES,
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Listing {
            entries,
            not_utf8: 0,
        })
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        let modified = self.now;
        match self.metadata.get(path) {
            Some(metadata) => Ok(*metadata),
            None if self.files.contains_key(path) => Ok(Metadata {
                mode: 0o600,
                modified,
            }),
            None if self.dirs.contains(path) => Ok(Metadata {
                mode: 0o700,
                modified,
            }),
            None => Err(refusal("look at", path, ErrorKind::NotFound)),
        }
    }

    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError> {
        if !self.files.contains_key(path) {
            self.put("lock", path, Vec::new())?;
        }
        Ok(if self.without_locks {
            Locked::Unsupported
        } else if self.locked_elsewhere.contains(path) || !self.locks.insert(path.to_string()) {
            Locked::Busy
        } else {
            Locked::Held
        })
    }

    fn unlock(&mut self, path: &str) -> Result<(), HostError> {
        self.locks.remove(path);
        Ok(())
    }

    fn env(&self, name: &str) -> Option<String> {
        self.env.get(name).cloned()
    }

    fn now(&self) -> u64 {
        self.now
    }
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| arg.to_string()).collect()
}

fn refusal(operation: &'static str, path: &str, kind: ErrorKind) -> HostError {
    HostError::Io {
        operation,
        path: path.to_string(),
        kind,
        code: None,
    }
}
