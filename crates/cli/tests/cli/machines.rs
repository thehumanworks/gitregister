//! The two machines of the tests: one in memory, and the real one with every call written down.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::io::{ErrorKind, Read, empty};

use register_cli::Machine;
use register_core::ids::CommitId;
use register_host::fake::FakeHost;
use register_host::forge::Bounds;
use register_host::{
    EntryKind, GitVersion, HookPlace, Host, HostError, Layout, Listing, Locked, Metadata,
    ObjectFormat, Output, RealHost, Repo,
};

/// A host with what a command needs beside it.
pub struct With<H> {
    pub host: H,
    pub layout: Result<Layout, HostError>,
    /// Each call that is not a question about the clock or the environment.
    pub calls: Vec<String>,
    /// What each command of Git got as its input, beside its arguments.
    pub given: Vec<(String, String)>,
    /// A path that may not be looked at.
    pub refused: String,
    /// A directory with an entry whose name is not UTF-8. Some filesystems do not take such a name.
    pub not_utf8: String,
    /// Whether the filesystem has no locks.
    pub without_locks: bool,
    /// What another program does before each command of Git, given its arguments.
    pub meanwhile: Option<Meanwhile>,
    /// What another program does before a hook creates a file.
    pub before_write: Option<Box<dyn FnMut()>>,
    pub before_call: Option<Before<H>>,
    /// The commands of Git that are not run, by what stands in them, and what they answer.
    pub instead: Vec<(&'static str, Output)>,
    /// What each buffer had that was given to a Git: how many bytes, and room for how many.
    pub buffers: Vec<(usize, usize)>,
    /// Of how many commits Git can print the messages at once before that is too much.
    pub most_messages: usize,
    /// A command of Git, by what stands in it, and how many lines it can be given at once before its answer is too much.
    /// With a limit of zero even a command with no input gives too large an answer.
    pub too_large: Option<(&'static str, usize)>,
    /// A command of Git, by what stands in it, and the lines of its input that make it fail. As `diff-tree` it has answered
    /// for the lines before the first of them then, and has printed the ID of that one if it makes patches.
    pub broken: Option<(&'static str, BTreeSet<String>)>,
    /// A command of Git, by what stands in it, and the line of its input for which its answer is none that can be read.
    pub garbled: Option<(&'static str, String)>,
    /// What becomes of what a hook writes.
    pub writes: Writes,
    /// The standard input.
    pub input: Box<dyn Read + Send>,
    /// The seconds by which the clock goes on with each look at it, and how often somebody looked.
    pub ticks: (u64, Cell<u64>),
}

/// What becomes of a new file, a line in the log and a start in the background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writes {
    /// The test fails, because the command only reads.
    Never,
    Kept,
    /// The disk is full: the log has room for a line, and an event has none.
    Full,
}

/// A nested command or a kill at this point of the run.
pub type Before<H> = Box<dyn FnMut(&mut H, &str)>;

/// What happens before a command of Git, given its arguments.
pub type Meanwhile = Box<dyn FnMut(&[&str])>;

/// The layout of a repository that is not there.
pub fn layout() -> Layout {
    Layout {
        common_dir: "/code/.git".to_string(),
        git_dir: "/code/.git".to_string(),
        worktree: Some("/code".to_string()),
        is_bare: false,
        object_format: ObjectFormat::Sha1,
        git_version: GitVersion {
            major: 2,
            minor: 50,
        },
    }
}

/// A machine in memory with a repository, or without one.
pub fn fake(host: FakeHost, layout: Result<Layout, HostError>) -> With<FakeHost> {
    With {
        host,
        layout,
        calls: Vec::new(),
        given: Vec::new(),
        refused: String::new(),
        not_utf8: String::new(),
        without_locks: false,
        meanwhile: None,
        before_write: None,
        before_call: None,
        instead: Vec::new(),
        buffers: Vec::new(),
        most_messages: usize::MAX,
        too_large: None,
        broken: None,
        garbled: None,
        writes: Writes::Never,
        input: Box::new(empty()),
        ticks: (0, Cell::new(0)),
    }
}

/// The real machine.
pub fn watched(mut host: RealHost) -> With<RealHost> {
    With {
        layout: host.discover(),
        host,
        calls: Vec::new(),
        given: Vec::new(),
        refused: String::new(),
        not_utf8: String::new(),
        without_locks: false,
        meanwhile: None,
        before_write: None,
        before_call: None,
        instead: Vec::new(),
        buffers: Vec::new(),
        most_messages: usize::MAX,
        too_large: None,
        broken: None,
        garbled: None,
        writes: Writes::Never,
        input: Box::new(empty()),
        ticks: (0, Cell::new(0)),
    }
}

/// The answer to a request for a lock where the filesystem has none. As on a real one the file is there then, and without
/// its directory there is no answer.
pub fn unsupported(host: &mut impl Host, path: &str) -> Result<Locked, HostError> {
    let made = host.append(path, b"").map_err(|error| of_lock(error, path));
    made.map(|()| Locked::Unsupported)
}

/// The answer to a request for a lock that somebody else is said to have. The directory of its file is there then, and so
/// is the file, which a test puts there only if it looks at it.
pub fn busy(host: &mut impl Host, path: &str) -> Result<Locked, HostError> {
    let directory = path
        .rsplit_once('/')
        .map_or("/", |(directory, _)| directory);
    let there = host.metadata(directory);
    there.map_err(|error| of_lock(error, path))?;
    Ok(Locked::Busy)
}

/// The same failure as one of the lock.
fn of_lock(error: HostError, lock: &str) -> HostError {
    match error {
        HostError::Io { kind, code, .. } => HostError::Io {
            operation: "lock",
            path: lock.to_string(),
            kind,
            code,
        },
        other => other,
    }
}

/// What a program that ended well printed.
pub fn printed(text: &str) -> Result<Output, HostError> {
    Ok(Output {
        status: 0,
        stdout: text.into(),
        stderr: Vec::new(),
    })
}

impl<H: Host> With<H> {
    fn note(&mut self, call: String) -> &mut H {
        if let Some(before) = &mut self.before_call {
            before(&mut self.host, &call);
        }
        self.calls.push(call);
        &mut self.host
    }

    /// The same for a call about a path, unless that is refused.
    fn look(&mut self, call: &str, path: &str) -> Result<&mut H, HostError> {
        if path == self.refused {
            return Err(HostError::Io {
                operation: "look at",
                path: path.to_string(),
                kind: ErrorKind::PermissionDenied,
                code: Some(13),
            });
        }
        Ok(self.note(format!("{call} {path}")))
    }
}

impl<H: Host> Machine for &mut With<H> {
    fn discover(&mut self) -> Result<Layout, HostError> {
        self.layout.clone()
    }

    fn discover_for_hook(
        &mut self,
        directory: Option<&str>,
        with_head: bool,
    ) -> Result<HookPlace, HostError> {
        self.calls.push(format!("discover {directory:?}"));
        let layout = self.layout.clone()?;
        let head = with_head.then(|| CommitId::new(&"ab".repeat(20)).unwrap());
        Ok(HookPlace {
            layout,
            head,
            has_unsupported_worktree: false,
        })
    }

    fn discover_each_for_hook(
        &mut self,
        directories: &[&str],
    ) -> Vec<Result<HookPlace, HostError>> {
        let directories = directories.iter();
        directories
            .map(|directory| self.discover_for_hook(Some(directory), false))
            .collect()
    }

    fn return_to(&mut self, _: &str) -> bool {
        // Every directory is in the one repository that there is.
        self.layout.is_ok()
    }

    fn input(&mut self) -> Box<dyn Read + Send> {
        std::mem::replace(&mut self.input, Box::new(empty()))
    }

    fn remove_register(&mut self) -> Result<(), HostError> {
        panic!("removed the register")
    }

    fn own_path(&self) -> Option<String> {
        None
    }

    fn ensure_store(&mut self) -> Result<bool, HostError> {
        self.calls.push("ensure_store".to_string());
        Err(HostError::GitFailed {
            operation: "init",
            status: 128,
        })
    }
}

impl<H: Host> Host for &mut With<H> {
    fn git(&mut self, repo: Repo, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        if let Some(meanwhile) = &mut self.meanwhile {
            meanwhile(args);
        }
        let command = format!("{repo:?}: git {}", args.join(" "));
        let mut instead = self.instead.iter();
        if let Some((_, answer)) = instead.find(|(part, _)| command.contains(part)) {
            let answer = answer.clone();
            if let Some(before) = &mut self.before_call {
                before(&mut self.host, &command);
            }
            return Ok(answer);
        }
        let input = String::from_utf8_lossy(stdin).into_owned();
        let lines = input.lines().count();
        let is_too_large =
            |(part, most): (&str, usize)| command.contains(part) && (most == 0 || lines > most);
        if (command.contains("%B") && lines > self.most_messages)
            || self.too_large.is_some_and(is_too_large)
        {
            self.calls.push(command);
            return Err(HostError::OutputTooLarge {
                program: "git".to_string(),
                limit: 1,
            });
        }
        let garbled = self.garbled.as_ref();
        if garbled
            .is_some_and(|(part, on)| command.contains(part) && input.lines().any(|it| it == on))
        {
            self.calls.push(command);
            return Ok(Output {
                status: 0,
                stdout: b"nonsense\n".to_vec(),
                stderr: Vec::new(),
            });
        }
        let broken = self
            .broken
            .as_ref()
            .filter(|(part, _)| command.contains(part));
        let place = broken.and_then(|(_, on)| input.lines().position(|line| on.contains(line)));
        if let Some(place) = place {
            self.calls.push(command);
            let before: String = input.split_inclusive('\n').take(place).collect();
            let mut stdout = Vec::new();
            if place > 0 {
                stdout = self.host.git(repo, args, before.as_bytes())?.stdout;
            }
            if args.contains(&"-p") {
                let id = input.split_inclusive('\n').nth(place).unwrap_or_default();
                stdout.extend_from_slice(id.as_bytes());
            }
            return Ok(Output {
                status: 128,
                stdout,
                stderr: b"fatal: a secret\n".to_vec(),
            });
        }
        self.given.push((command.clone(), input));
        self.note(command).git(repo, args, stdin)
    }

    fn git_into(
        &mut self,
        repo: Repo,
        args: &[&str],
        stdin: &[u8],
        printed: &mut Vec<u8>,
    ) -> Result<i32, HostError> {
        self.buffers.push((printed.len(), printed.capacity()));
        let output = self.git(repo, args, stdin)?;
        printed.clear();
        printed.extend_from_slice(&output.stdout);
        Ok(output.status)
    }

    fn run(&mut self, program: &str, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        let host = self.note(format!("run {program} {}", args.join(" ")));
        host.run(program, args, stdin)
    }

    fn run_within(
        &mut self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
        bounds: Bounds,
    ) -> Result<Output, HostError> {
        let host = self.note(format!("run {program} {}", args.join(" ")));
        host.run_within(program, args, stdin, bounds)
    }

    fn spawn_detached(&mut self, args: &[&str]) -> Result<(), HostError> {
        assert_eq!(self.writes, Writes::Kept, "started {args:?}");
        self.note(format!("start {args:?}")).spawn_detached(args)
    }

    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        self.look("read", path)?.read_file(path, limit)
    }

    fn read_start(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        self.look("read", path)?.read_start(path, limit)
    }

    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        assert!(
            self.writes == Writes::Kept && path.ends_with("/state/paused"),
            "wrote {path}"
        );
        if let Some(before_write) = &mut self.before_write {
            before_write();
        }
        self.note(format!("write {path}"))
            .write_file_atomic(path, bytes)
    }

    fn write_unsynced(&mut self, path: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("wrote {path}")
    }

    fn replace_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        assert_eq!(self.writes, Writes::Kept, "replaced {path}");
        self.note(format!("replace {path}"))
            .replace_unsynced(path, bytes)
    }

    fn create_directory(&mut self, path: &str) -> Result<bool, HostError> {
        assert_eq!(self.writes, Writes::Kept);
        self.note(format!("mkdir {path}")).create_directory(path)
    }

    fn write_from(&mut self, directory: &str, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        assert_eq!(self.writes, Writes::Kept);
        self.note(format!("replace {path}"))
            .write_from(directory, path, bytes)
    }

    fn remove_temporaries(&mut self, directory: &str, age: u64) -> Result<u64, HostError> {
        assert_eq!(self.writes, Writes::Kept);
        self.note(format!("clean {directory}"))
            .remove_temporaries(directory, age)
    }

    fn create_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError> {
        if let Some(before_write) = &mut self.before_write {
            before_write();
        }
        let host = self.note(format!("create {path}"));
        let created = host.create_unsynced(path, bytes);
        match self.writes {
            Writes::Never => panic!("created {path}"),
            Writes::Kept => created,
            Writes::Full => Err(HostError::Io {
                operation: "create",
                path: path.to_string(),
                kind: ErrorKind::StorageFull,
                code: Some(28),
            }),
        }
    }

    fn create_all_unsynced(&mut self, files: &[(String, &[u8])]) -> Result<Vec<bool>, HostError> {
        let names: Vec<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
        let names = names.join(" ");
        if let Some(before_write) = &mut self.before_write {
            before_write();
        }
        let host = self.note(format!("create {names}"));
        let created = host.create_all_unsynced(files);
        match self.writes {
            Writes::Never => panic!("created {names}"),
            Writes::Kept => created,
            Writes::Full => Err(HostError::Io {
                operation: "create",
                path: names,
                kind: ErrorKind::StorageFull,
                code: Some(28),
            }),
        }
    }

    fn create_user_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError> {
        if let Some(before_write) = &mut self.before_write {
            before_write();
        }
        self.note(format!("create {path}"))
            .create_user_file(path, bytes)
    }

    fn exchange(
        &mut self,
        path: &str,
        _: Option<&[u8]>,
        _: &[u8],
        _: u32,
    ) -> Result<bool, HostError> {
        panic!("exchanged {path}")
    }

    fn set_mode(&mut self, path: &str, _: &[u8], _: u32) -> Result<bool, HostError> {
        panic!("changed {path}")
    }

    fn append(&mut self, path: &str, line: &[u8]) -> Result<(), HostError> {
        assert_ne!(self.writes, Writes::Never, "wrote to {path}");
        self.note(format!("append {path}")).append(path, line)
    }

    fn rename(&mut self, from: &str, _: &str) -> Result<(), HostError> {
        panic!("renamed {from}")
    }

    fn remove_file(&mut self, path: &str) -> Result<(), HostError> {
        assert_eq!(self.writes, Writes::Kept, "removed {path}");
        self.note(format!("remove {path}")).remove_file(path)
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), HostError> {
        assert_eq!(self.writes, Writes::Kept, "removed {path}");
        self.note(format!("remove {path}")).remove_dir(path)
    }

    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError> {
        let not_utf8 = usize::from(path == self.not_utf8);
        let mut listing = self.look("list", path)?.list_dir(path)?;
        listing.not_utf8 += not_utf8;
        Ok(listing)
    }

    fn visit_dir(
        &mut self,
        path: &str,
        see: &mut dyn FnMut(Option<&str>, EntryKind) -> bool,
    ) -> Result<(), HostError> {
        if path == self.not_utf8 && !see(None, EntryKind::File) {
            return Ok(());
        }
        self.look("visit", path)?.visit_dir(path, see)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        self.look("metadata", path)?.metadata(path)
    }

    fn target_metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        self.look("target_metadata", path)?.target_metadata(path)
    }

    fn absolute(&self, path: &str) -> Result<String, HostError> {
        self.host.absolute(path)
    }

    fn resolve(&mut self, path: &str) -> Result<String, HostError> {
        self.look("resolve", path)?.resolve(path)
    }

    fn read_link(&mut self, path: &str) -> Result<String, HostError> {
        self.look("read_link", path)?.read_link(path)
    }

    fn probe_lock(&mut self, path: &str) -> Result<Option<Locked>, HostError> {
        let without_locks = self.without_locks;
        let locked = self.look("probe_lock", path)?.probe_lock(path)?;
        Ok(locked.map(|locked| {
            if without_locks {
                Locked::Unsupported
            } else {
                locked
            }
        }))
    }

    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError> {
        let without_locks = self.without_locks;
        let host = self.note(format!("try_lock {path}"));
        match without_locks {
            true => unsupported(host, path),
            false => host.try_lock(path),
        }
    }

    fn unlock(&mut self, path: &str) -> Result<(), HostError> {
        self.note(format!("unlock {path}")).unlock(path)
    }

    fn env(&self, name: &str) -> Option<String> {
        self.host.env(name)
    }

    fn env_os(&self, name: &str) -> Option<std::ffi::OsString> {
        self.host.env_os(name)
    }

    fn now(&self) -> u64 {
        let (seconds, looks) = &self.ticks;
        looks.set(looks.get() + 1);
        self.host.now() + seconds * looks.get() * 1_000_000_000
    }
}
