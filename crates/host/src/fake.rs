//! A machine in memory, for the tests of the crates above.
//!
//! Files, directories, locks, the clock and the environment behave as on the real one; the tests of this
//! crate run the same cases against both. Programs do not run: a test says which calls it expects, in
//! order, and what each answers.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::ErrorKind;
use std::path::Path;

use crate::forge::Bounds;
use crate::{
    DirEntry, EntryKind, Host, HostError, Listing, Locked, Look, MAX_DIR_ENTRIES, Metadata, Output,
    Repo, code_commands, files,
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
    /// [`Host::run`] and [`Host::run_within`].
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
    /// a directory and 0777 for a link, and the time that it is now.
    pub metadata: BTreeMap<String, Metadata>,
    /// Symbolic links and the absolute paths that they lead to. They count when something is read or looked at; what
    /// writes does not know them.
    pub links: BTreeMap<String, String>,
    /// The arguments of each background start, in order.
    pub spawned: Vec<Vec<String>>,
    /// Why the next requests for a lock fail, in order: with an error, which is not the answer that there are no locks.
    /// Asking how a lock is that is there counts as a request.
    pub lock_errors: VecDeque<ErrorKind>,
    /// How many calls came that ask or change something: all but those of [`Host::env`], [`Host::now`] and
    /// [`Host::absolute`].
    pub calls: usize,
    /// What another process does just before the call with this number, from 1 on: it replaces the file at this path by
    /// a new one with this content.
    pub meanwhile: Option<(usize, String, Vec<u8>)>,
    /// How many entries of a directory have names that are not UTF-8.
    pub unnamed: BTreeMap<String, usize>,
    /// Places in a file system that never answers. [`Host::look_each`] says so of what is there or below, and every other call
    /// about a file is noted in `waiting`.
    pub silent: BTreeSet<String>,
    /// The paths of the calls that would never have ended on the real machine. Here they get an error.
    pub waiting: Vec<String>,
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

    /// Makes the directory at `path` and those above it. On the real machine the test does this itself.
    pub fn create_dir(&mut self, path: &str) -> Result<(), HostError> {
        self.make_parents("create", &format!("{path}/"))
    }

    /// Counts a call, and lets the other process act before it.
    fn begin(&mut self) {
        self.calls += 1;
        let calls = self.calls;
        if let Some((_, path, bytes)) = self.meanwhile.take_if(|(at, ..)| *at == calls) {
            // The time of the old file says nothing about the new one.
            self.metadata.remove(&path);
            self.files.insert(path, bytes);
        }
    }

    /// Whether a call about `path` would never end, because a name in it is in a file system that never answers. Links are
    /// followed, also a last one if the call `follows` it.
    fn is_silent(&self, path: &str, follows: bool) -> bool {
        let is_there = |path: &str| {
            let mut places = self.silent.iter();
            places.any(|place| {
                let below = path.strip_prefix(place.as_str());
                below.is_some_and(|below| below.is_empty() || below.starts_with('/'))
            })
        };
        if is_there(path) {
            return true;
        }
        // The call stops at a link that it does not follow. Otherwise it goes by every place on the way.
        let is_end = !follows && self.links.contains_key(path);
        !is_end && self.ways(path).any(|path| is_there(&path))
    }

    /// Stops a call that would never end.
    fn go_to(
        &mut self,
        operation: &'static str,
        path: &str,
        follows: bool,
    ) -> Result<(), HostError> {
        if !self.is_silent(path, follows) {
            return Ok(());
        }
        self.waiting.push(path.to_string());
        Err(refusal(operation, path, ErrorKind::TimedOut))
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

    /// Where `path` leads when every link on the way is followed.
    fn follow(&self, path: &str) -> String {
        self.ways(path).last().unwrap_or_else(|| path.to_string())
    }

    /// The path after each link on the way, one after the other.
    fn ways(&self, path: &str) -> impl Iterator<Item = String> {
        let mut path = path.to_string();
        let next = move || {
            path = self.links.iter().find_map(|(link, target)| {
                let rest = path.strip_prefix(link)?;
                (rest.is_empty() || rest.starts_with('/')).then(|| format!("{target}{rest}"))
            })?;
            Some(path.clone())
        };
        // As on the real machine, links that lead in a circle end somewhere, and nothing is there.
        std::iter::from_fn(next).take(40)
    }

    /// What a directory holds, by name.
    fn entries(&self, path: &str) -> Result<Vec<DirEntry>, HostError> {
        let directory = self.follow(path);
        if !self.dirs.contains(&directory) {
            return Err(refusal("list", path, ErrorKind::NotFound));
        }
        let files = self.files.iter();
        let files = files.map(|(path, bytes)| (path, EntryKind::File, bytes.len() as u64));
        let dirs = self.dirs.iter().map(|path| (path, EntryKind::Dir, 0));
        let links = self.links.keys().map(|path| (path, EntryKind::Link, 0));
        let all = files.chain(dirs).chain(links);
        let mut entries: Vec<DirEntry> = all
            .filter_map(|(path, kind, size)| {
                let name = path.strip_prefix(&directory)?.strip_prefix('/')?;
                let name = (!name.contains('/')).then(|| name.to_string())?;
                Some(DirEntry { name, kind, size })
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    /// What is at a path that no link is part of.
    fn describe(&self, path: &str, asked: &str) -> Result<Metadata, HostError> {
        let of = |mode, size, kind| Metadata {
            mode,
            modified: self.now,
            size,
            kind,
        };
        if let Some(metadata) = self.metadata.get(path) {
            Ok(*metadata)
        } else if self.links.contains_key(path) {
            Ok(of(0o777, 0, EntryKind::Link))
        } else if let Some(bytes) = self.files.get(path) {
            Ok(of(0o600, bytes.len() as u64, EntryKind::File))
        } else if self.dirs.contains(path) {
            Ok(of(0o700, 0, EntryKind::Dir))
        } else {
            Err(refusal("look at", asked, ErrorKind::NotFound))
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

    /// Refuses a file whose directory is not there, for the calls that make none.
    fn need_parent(&self, operation: &'static str, path: &str) -> Result<(), HostError> {
        let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        if parent.is_empty() || self.dirs.contains(parent) {
            return Ok(());
        }
        let mut above = path.match_indices('/').filter_map(|(at, _)| path.get(..at));
        let kind = match above.any(|at| self.files.contains_key(at)) {
            true => ErrorKind::NotADirectory,
            false => ErrorKind::NotFound,
        };
        Err(refusal(operation, path, kind))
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
        self.begin();
        let call = Call::git(repo, args, stdin);
        if let Err(refused) = code_commands::check(repo, args) {
            self.unexpected.push(call);
            return Err(refused);
        }
        self.answer(call, "git")
    }

    fn run(&mut self, program: &str, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        self.begin();
        self.answer(Call::run(program, args, stdin), program)
    }

    fn run_within(
        &mut self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
        _: Bounds,
    ) -> Result<Output, HostError> {
        self.run(program, args, stdin)
    }

    fn spawn_detached(&mut self, args: &[&str]) -> Result<(), HostError> {
        self.begin();
        self.spawned.push(strings(args));
        Ok(())
    }

    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        self.begin();
        self.go_to("read", path, true)?;
        let path_string = path.to_string();
        let target = self.follow(path);
        match self.files.get(&target) {
            Some(bytes) if bytes.len() as u64 > limit => Err(HostError::FileTooLarge {
                path: path_string,
                limit,
            }),
            Some(bytes) => Ok(bytes.clone()),
            None if self.dirs.contains(&target) => Err(HostError::NotAFile { path: path_string }),
            None => Err(refusal("read", path, ErrorKind::NotFound)),
        }
    }

    fn read_start(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        let mut bytes = self.read_file(path, u64::MAX)?;
        bytes.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        Ok(bytes)
    }

    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        self.begin();
        self.put("write", path, bytes.to_vec())
    }

    fn write_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        self.write_file_atomic(path, bytes)
    }

    fn create_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError> {
        self.begin();
        if self.files.contains_key(path) || self.dirs.contains(path) {
            return Ok(false);
        }
        self.put("create", path, bytes.to_vec()).map(|()| true)
    }

    fn create_all_unsynced(&mut self, files: &[(String, &[u8])]) -> Result<Vec<bool>, HostError> {
        self.begin();
        let before = (self.files.clone(), self.dirs.clone());
        let mut created = Vec::new();
        for (path, bytes) in files {
            let is_free = !self.files.contains_key(path) && !self.dirs.contains(path);
            if is_free && let Err(error) = self.put("create", path, bytes.to_vec()) {
                (self.files, self.dirs) = before;
                return Err(error);
            }
            created.push(is_free);
        }
        Ok(created)
    }

    fn replace_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        self.begin();
        match self.describe(path, path)?.kind {
            EntryKind::File => self.put("write", path, bytes.to_vec()),
            _ => Err(HostError::NotAFile {
                path: path.to_string(),
            }),
        }
    }

    fn exchange(
        &mut self,
        path: &str,
        old: Option<&[u8]>,
        new: &[u8],
        mode: u32,
    ) -> Result<bool, HostError> {
        self.begin();
        let is_there = self.links.contains_key(path) || self.dirs.contains(path);
        if is_there || self.files.get(path).map(Vec::as_slice) != old {
            return Ok(false);
        }
        self.put("write", path, new.to_vec())?;
        self.metadata.remove(path);
        let metadata = self.describe(path, path)?;
        let metadata = Metadata { mode, ..metadata };
        self.metadata.insert(path.to_string(), metadata);
        Ok(true)
    }

    fn set_mode(&mut self, path: &str, old: &[u8], mode: u32) -> Result<bool, HostError> {
        self.begin();
        let is_link = self.links.contains_key(path);
        if is_link || self.files.get(path).map(Vec::as_slice) != Some(old) {
            return Ok(false);
        }
        let metadata = self.describe(path, path)?;
        let metadata = Metadata { mode, ..metadata };
        self.metadata.insert(path.to_string(), metadata);
        Ok(true)
    }

    fn append(&mut self, path: &str, line: &[u8]) -> Result<(), HostError> {
        self.begin();
        self.need_parent("append to", path)?;
        let mut bytes = self.files.get(path).cloned().unwrap_or_default();
        bytes.extend_from_slice(line);
        self.put("append to", path, bytes)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), HostError> {
        self.begin();
        let Some(bytes) = self.files.remove(from) else {
            return Err(refusal("rename", from, ErrorKind::NotFound));
        };
        self.put("rename", to, bytes.clone()).inspect_err(|_| {
            self.files.insert(from.to_string(), bytes);
        })
    }

    fn remove_file(&mut self, path: &str) -> Result<(), HostError> {
        self.begin();
        self.files.remove(path);
        Ok(())
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), HostError> {
        self.begin();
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
        self.begin();
        self.go_to("list", path, true)?;
        let entries = self.entries(path)?;
        if entries.len() > MAX_DIR_ENTRIES {
            return Err(HostError::TooManyEntries {
                path: path.to_string(),
                limit: MAX_DIR_ENTRIES,
            });
        }
        Ok(Listing {
            entries,
            not_utf8: self.unnamed.get(path).copied().unwrap_or(0),
        })
    }

    fn visit_dir(
        &mut self,
        path: &str,
        see: &mut dyn FnMut(Option<&str>, EntryKind) -> bool,
    ) -> Result<(), HostError> {
        self.begin();
        self.go_to("list", path, true)?;
        let mut entries = self.entries(path)?.into_iter();
        let unnamed = self.unnamed.get(path).copied().unwrap_or(0);
        // `all` stops at the first false.
        let _ = (0..unnamed).all(|_| see(None, EntryKind::File))
            && entries.all(|entry| see(Some(&entry.name), entry.kind));
        Ok(())
    }

    fn move_unnamed(&mut self, path: &str, aside: &str) -> Result<usize, HostError> {
        self.begin();
        let found = self.unnamed.remove(path).unwrap_or(0);
        let moved = found.min(MAX_DIR_ENTRIES);
        if moved > 0 {
            *self.unnamed.entry(aside.to_string()).or_default() += moved;
        }
        if found > moved {
            self.unnamed.insert(path.to_string(), found - moved);
        }
        Ok(moved)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        self.begin();
        self.go_to("look at", path, false)?;
        match self.links.contains_key(path) {
            true => self.describe(path, path),
            false => self.describe(&self.follow(path), path),
        }
    }

    fn target_metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        self.begin();
        self.go_to("look at", path, true)?;
        self.describe(&self.follow(path), path)
    }

    fn absolute(&self, path: &str) -> Result<String, HostError> {
        files::absolute(Path::new("/"), path)
    }

    fn resolve(&mut self, path: &str) -> Result<String, HostError> {
        self.begin();
        self.go_to("resolve", path, true)?;
        let target = self.follow(&self.absolute(path)?);
        match self.files.contains_key(&target) || self.dirs.contains(&target) {
            true => Ok(target),
            false => Err(refusal("resolve", path, ErrorKind::NotFound)),
        }
    }

    fn read_link(&mut self, path: &str) -> Result<String, HostError> {
        self.begin();
        self.go_to("read the symbolic link", path, false)?;
        let refused = |kind| Err(refusal("read the symbolic link", path, kind));
        match self.links.get(path) {
            Some(target) => Ok(target.clone()),
            None if self.files.contains_key(path) || self.dirs.contains(path) => {
                refused(ErrorKind::InvalidInput)
            }
            None => refused(ErrorKind::NotFound),
        }
    }

    fn look_each(&mut self, paths: &[&str]) -> Vec<Look> {
        let look = |path: &&str| match self.is_silent(path, true) {
            true => Look::Silent,
            false => match self.resolve(path) {
                Ok(found) => Look::At(found),
                Err(_) => self.read_link(path).map_or(Look::Missing, Look::Link),
            },
        };
        paths.iter().map(look).collect()
    }

    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError> {
        self.begin();
        if !self.files.contains_key(path) {
            self.need_parent("lock", path)?;
            self.put("lock", path, Vec::new())?;
        }
        if let Some(kind) = self.lock_errors.pop_front() {
            return Err(refusal("lock", path, kind));
        }
        Ok(if self.without_locks {
            Locked::Unsupported
        } else if self.locked_elsewhere.contains(path) || !self.locks.insert(path.to_string()) {
            Locked::Busy
        } else {
            Locked::Held
        })
    }

    fn probe_lock(&mut self, path: &str) -> Result<Option<Locked>, HostError> {
        self.begin();
        if self.files.contains_key(path)
            && let Some(kind) = self.lock_errors.pop_front()
        {
            return Err(refusal("lock", path, kind));
        }
        Ok(match self.files.contains_key(path) {
            false => None,
            true if self.without_locks => Some(Locked::Unsupported),
            true if self.locked_elsewhere.contains(path) || self.locks.contains(path) => {
                Some(Locked::Busy)
            }
            true => Some(Locked::Held),
        })
    }

    fn unlock(&mut self, path: &str) -> Result<(), HostError> {
        self.begin();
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
