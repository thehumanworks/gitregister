//! The machine itself.

mod paths;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use register_core::sync::transport::Operation;

use crate::code_commands::{InOwn, OfSignature};
use crate::discover::{Asked, TIME_TO_LOOK};
use crate::environment::{Environment, OWN_GIT, git_dir_option, store_options};
use crate::forge::{self, Bounds};
use crate::process::{Capture, Ended, Fetch, Late, Lent, MAX_OUTPUT_BYTES, capture, capture_into};
use crate::reader::{Question, Readers};
use crate::{
    EntryKind, HookPlace, Host, HostError, Layout, Listing, Locked, MAX_DIR_ENTRIES, Metadata,
    Mode, Output, PATIENCE, Repo, Waits, code_commands, discover, files, store,
};
use store::Removal;

/// The machine, seen from one working directory with one environment.
#[derive(Debug)]
pub struct RealHost {
    cwd: PathBuf,
    paths: paths::Paths,
    environment: Environment,
    self_exe: PathBuf,
    /// Git and the repository, once they were looked for.
    found: Option<(PathBuf, Layout)>,
    /// Whether the repository was found for a hook, which lists no directory.
    is_hook: bool,
    /// What `found` was for each directory that a hook named.
    looked_at: BTreeMap<PathBuf, (PathBuf, Layout)>,
    /// Open files with a lock. A lock is only given up by closing its file: every Git that was given it shares this one
    /// open file, so that asking for a release here would take the lock from that Git too.
    locks: BTreeMap<String, File>,
    /// The Git that is kept open for questions about objects. It ends with this host.
    readers: Readers,
    /// How long a Git that waits for a person may take before that is told.
    patience: Duration,
    /// How long Git may take to find the repositories of a hook.
    time_to_look: Duration,
    /// An upper bound on each fetch into the store, including a helper that has stalled.
    time_to_fetch: Duration,
    /// How long the command has waited for others. None when no person typed it.
    waits: Option<Waits>,
}

impl RealHost {
    /// A host that works in `cwd`, whose environment is `env`, and whose own binary is `self_exe`.
    pub fn new(
        cwd: PathBuf,
        env: Vec<(OsString, OsString)>,
        self_exe: PathBuf,
        mode: Mode,
    ) -> RealHost {
        RealHost {
            cwd,
            paths: paths::Paths::default(),
            environment: Environment::new(env, mode),
            self_exe,
            found: None,
            is_hook: false,
            looked_at: BTreeMap::new(),
            locks: BTreeMap::new(),
            readers: Readers::default(),
            patience: PATIENCE,
            time_to_look: TIME_TO_LOOK,
            time_to_fetch: Duration::from_secs(10 * 60),
            waits: (mode == Mode::Foreground).then(Waits::default),
        }
    }

    /// The same host with another time in the place of [`PATIENCE`], for a test.
    pub fn with_patience(self, patience: Duration) -> RealHost {
        RealHost { patience, ..self }
    }

    /// The same host with another time in the place of the 2 seconds in which a hook finds its repositories, for a test.
    pub fn with_time_to_look(self, time_to_look: Duration) -> RealHost {
        RealHost {
            time_to_look,
            ..self
        }
    }

    /// Gives one fetch a different deadline, for tests with a stalled remote.
    pub fn with_time_to_fetch(self, time_to_fetch: Duration) -> RealHost {
        RealHost {
            time_to_fetch,
            ..self
        }
    }

    /// The host of this process.
    pub fn from_process(mode: Mode) -> Result<RealHost, HostError> {
        let failed = |operation| HostError::io(operation, ".");
        Ok(RealHost::new(
            std::env::current_dir().map_err(failed("find the working directory"))?,
            std::env::vars_os().collect(),
            std::env::current_exe().map_err(failed("find this program from"))?,
            mode,
        ))
    }

    /// The repository that the working directory or the environment names. The first call runs Git
    /// twice, the later ones give the same answer.
    pub fn discover(&mut self) -> Result<Layout, HostError> {
        self.find().map(|(_, layout)| layout)
    }

    /// The repository for a hook, with one run of Git: the one that `directory` is in, whatever the environment names
    /// (ARCHITECTURE section 7.1), or without a directory the one that Git works on, as [`RealHost::discover`] finds it.
    /// `with_head` asks for the commit of `HEAD` too. From here on this host works in `directory`, and what it runs or
    /// starts is for this repository. Git is not asked for its version: the one in the layout is a floor and not a fact.
    /// It has 2 seconds. A Git that has not answered then is stopped, and nobody waits for one that cannot be.
    pub fn discover_for_hook(
        &mut self,
        directory: Option<&str>,
        with_head: bool,
    ) -> Result<HookPlace, HostError> {
        let (directory, asked) = match directory {
            Some(directory) => (self.at(directory), Asked::OfDirectory),
            None => (self.cwd.clone(), Asked::OfGit),
        };
        let mut places = self.look(vec![directory], asked, with_head);
        places.pop().unwrap_or(Err(HostError::GitNotFound))
    }

    /// The same for each of these directories, in their order. Git looks for all of them at the same time and has the 2
    /// seconds for all of them together, so one that never answers takes nothing from the others. From here on this host is
    /// where it would be after one [`RealHost::discover_for_hook`] after the other.
    pub fn discover_each_for_hook(
        &mut self,
        directories: &[&str],
    ) -> Vec<Result<HookPlace, HostError>> {
        let at = directories.iter().map(|directory| self.at(directory));
        self.look(at.collect(), Asked::OfDirectory, false)
    }

    fn look(
        &mut self,
        directories: Vec<PathBuf>,
        asked: Asked,
        with_head: bool,
    ) -> Vec<Result<HookPlace, HostError>> {
        if let Some(last) = directories.last() {
            self.cwd = last.clone();
        }
        let git = match self.find_git() {
            Ok(git) => git,
            Err(error) => return vec![Err(error); directories.len()],
        };
        let environment = &self.environment;
        let time = self.time_to_look;
        let places =
            discover::discover_for_hook(&git, &directories, environment, asked, with_head, time);
        for (directory, place) in directories.into_iter().zip(&places) {
            let Ok(place) = place else {
                continue;
            };
            // One that is open asks the store of the repository from before.
            self.end_readers();
            let found = (git.clone(), place.layout.clone());
            if asked == Asked::OfDirectory {
                self.looked_at.insert(directory, found.clone());
            }
            self.found = Some(found);
            self.is_hook = true;
        }
        places
    }

    /// Goes back to where this host was after [`RealHost::discover_for_hook`] for `directory`, an absolute path, without a
    /// run of Git. False, and nothing changes, when that did not find a repository there.
    pub fn return_to(&mut self, directory: &str) -> bool {
        let directory = PathBuf::from(directory);
        let Some(found) = self.looked_at.get(&directory).cloned() else {
            return false;
        };
        self.end_readers();
        self.found = Some(found);
        self.cwd = directory;
        true
    }

    /// Creates the store of the repository unless it is there. True when this call created it.
    pub fn ensure_store(&mut self) -> Result<bool, HostError> {
        self.ensure_store_for_a_person(&mut || {})
    }

    /// The same, and it calls `tell` when the person who typed the command has to be told that it waits for another one.
    pub fn ensure_store_for_a_person(&mut self, tell: &mut dyn FnMut()) -> Result<bool, HostError> {
        let (git, layout) = self.find()?;
        self.refuse_link(&layout)?;
        self.end_readers();
        let mut waited = counted(self.waits.as_mut(), tell);
        store::ensure(&git, &layout, &self.environment, &mut waited)
    }

    /// How long the command has waited for others. None when no person typed it, so that nobody is told.
    pub fn waits(&mut self) -> Option<&mut Waits> {
        if self.environment.automatic.is_some() {
            None
        } else {
            self.waits.as_mut()
        }
    }

    /// Gives the children of an automatic sync no opportunity to prompt. The next remote of a
    /// command that a person typed can be in the foreground again.
    pub fn automatic(&mut self, enabled: bool) {
        self.environment.automatic = enabled.then_some(false);
        if enabled {
            let read = self.git(Repo::Code, &["config", "--get", "core.sshCommand"], b"");
            self.environment.automatic = Some(!read.is_ok_and(|answer| answer.status == 0));
        }
    }

    /// Removes everything that gitregister has in the repository. The caller has the lock of the store. What is not there
    /// counts as removed.
    pub fn remove_register(&mut self) -> Result<(), HostError> {
        self.remove_register_in_steps(&mut |_| {})
    }

    /// The same, and it calls `tell` when the person who typed the command has to be told that it waits for another one.
    pub fn remove_register_for_a_person(
        &mut self,
        tell: &mut dyn FnMut(),
    ) -> Result<(), HostError> {
        self.remove_in_steps(&mut |_| {}, tell)
    }

    /// The same, and it calls `step` at each step. With this a test stops a deletion there.
    pub fn remove_register_in_steps(
        &mut self,
        step: &mut dyn FnMut(Removal),
    ) -> Result<(), HostError> {
        self.remove_in_steps(step, &mut || {})
    }

    fn remove_in_steps(
        &mut self,
        step: &mut dyn FnMut(Removal),
        tell: &mut dyn FnMut(),
    ) -> Result<(), HostError> {
        let (_, layout) = self.find()?;
        self.refuse_link(&layout)?;
        // Some filesystems keep a file of the store as long as somebody has it open.
        self.end_readers();
        let lock = self.lock_of_store(&layout)?;
        let mut waited = counted(self.waits.as_mut(), tell);
        store::remove(&layout, lock.as_ref(), step, &mut waited)
    }

    /// Where the program is that this process runs, unless the path is not UTF-8.
    pub fn own_path(&self) -> Option<String> {
        self.self_exe.to_str().map(str::to_string)
    }

    fn find(&mut self) -> Result<(PathBuf, Layout), HostError> {
        if let Some(found) = &self.found {
            return Ok(found.clone());
        }
        let git = self.find_git()?;
        let layout = discover::discover(&git, &self.cwd, &self.environment)?;
        Ok(self.found.insert((git, layout)).clone())
    }

    fn find_git(&self) -> Result<PathBuf, HostError> {
        let git = self.environment.find_program("git", &self.cwd);
        git.ok_or(HostError::GitNotFound)
    }

    /// Stops a call that would go through a symbolic link inside the register (ARCHITECTURE section 7.2). A command looks
    /// itself before it does anything and says it better. This is for the time since then, and for whoever forgets it.
    fn refuse_link(&mut self, layout: &Layout) -> Result<(), HostError> {
        let link = if self.is_hook {
            self.link_among_own_names(layout)
        } else {
            self.link_in_register(layout)
        };
        match link? {
            None => Ok(()),
            Some(path) => Err(HostError::Io {
                operation: "write through the symbolic link",
                path,
                kind: ErrorKind::Unsupported,
                code: None,
            }),
        }
    }

    /// The same for a call that changes something at `path`, if that is in the register of the repository.
    fn before_change(&mut self, path: &str) -> Result<(), HostError> {
        match self.layout_around(path) {
            Some(layout) => self.refuse_link(&layout),
            None => Ok(()),
        }
    }

    /// The same for a call that writes to a file at `path`. In a register that is deleted nothing is written, whatever is
    /// there still or again.
    fn before_content(&mut self, path: &str) -> Result<(), HostError> {
        self.before_change(path)?;
        match self.is_deleted(path) {
            true => Err(HostError::NoStore),
            false => Ok(()),
        }
    }

    /// The same, and it makes the directories that are missing.
    fn before_write(&mut self, operation: &'static str, path: &str) -> Result<(), HostError> {
        self.before_content(path)?;
        let register = self.register_around(path);
        let created = files::create_parent(&self.at(path), register.as_deref());
        self.written(operation, path, created)
    }

    /// The layout of the repository, if `path` is in its register.
    fn layout_around(&self, path: &str) -> Option<Layout> {
        let (_, layout) = self.found.as_ref()?;
        let below = path.strip_prefix(&layout.register())?;
        (below.is_empty() || below.starts_with('/')).then(|| layout.clone())
    }

    fn register_around(&self, path: &str) -> Option<PathBuf> {
        let layout = self.layout_around(path);
        layout.map(|layout| layout.register().into())
    }

    /// Whether `path` is in a register that somebody has deleted, or is deleting now.
    fn is_deleted(&mut self, path: &str) -> bool {
        let layout = self.layout_around(path);
        layout.is_some_and(|layout| self.has_no_store(&layout).unwrap_or(false))
    }

    /// The answer of a call that wrote at `path`. In a register that is deleted there is one reason for every failure, and
    /// systems have several errors for a directory that goes.
    fn written<T>(
        &mut self,
        operation: &'static str,
        path: &str,
        done: io::Result<T>,
    ) -> Result<T, HostError> {
        done.map_err(|error| match self.is_deleted(path) {
            true => HostError::NoStore,
            false => HostError::io(operation, path)(error),
        })
    }

    /// Ends the Git that is kept open. Whoever starts a program that can change the store does this first: then nobody of
    /// this process reads while the store changes, and whoever ends this process at the end of a command of Git finds the
    /// work of every one before it done.
    fn end_readers(&mut self) {
        self.readers = Readers::default();
    }

    fn at(&self, path: &str) -> PathBuf {
        self.cwd.join(path)
    }

    /// The command for a program that is not Git.
    fn other(&self, program: &str, args: &[&str]) -> Result<Command, HostError> {
        let file = self.environment.find_program(program, &self.cwd);
        let file = file.ok_or_else(|| HostError::ProgramNotFound {
            program: program.to_string(),
        })?;
        let mut command = Command::new(file);
        self.environment.without_repository(&mut command);
        command.args(args).current_dir(&self.cwd);
        Ok(command)
    }

    /// The open lock of the store, while this host has it. A Git that writes to the store is lent it. So the lock lasts
    /// until that Git has ended, also when this process is killed before (DECISIONS D31). The file is open for reading
    /// only, so nothing that Git prints gets into it.
    ///
    /// A `git fetch` has it, and the `index-pack` that it starts does not, because Git gives that one the pack as its input.
    /// When `git fetch` alone is killed, `index-pack` can write for a moment without the lock.
    fn lock_of_store(&self, layout: &Layout) -> Result<Option<File>, HostError> {
        let of_store = layout.lock();
        let mut locks = self.locks.iter();
        let held = locks.find(|(path, _)| self.at(path) == Path::new(&of_store));
        held.map_or(Ok(None), |(path, file)| {
            let shared = file.try_clone().map_err(HostError::io("share", path))?;
            Ok(Some(shared))
        })
    }

    /// Stops a call that needs the store when it is not there, or when a symbolic link leads to it.
    fn require_store(&mut self, layout: &Layout) -> Result<(), HostError> {
        self.refuse_link(layout)?;
        match store::exists(layout) {
            true => Ok(()),
            false => Err(HostError::NoStore),
        }
    }

    /// Runs Git by the rules of [`Host::git`]. What it prints takes the place of what is in `stdout`.
    fn git_to(
        &mut self,
        repo: Repo,
        args: &[&str],
        stdin: &[u8],
        late: Option<Late<'_>>,
        (capture, stdout): (Capture, &mut Vec<u8>),
    ) -> Result<Ended, HostError> {
        code_commands::check(repo, args)?;
        let transport = code_commands::transport(repo, args);
        let of_signature = code_commands::of_signature(repo, args);
        let (git, layout) = self.find()?;
        let mut command = Command::new(git);
        let mut lent = Lent::Nothing;
        // Its directory goes with it, so it stays until Git has ended.
        let mut part = None;
        let mut printed = None;
        match repo {
            Repo::Code => {
                let environment = &self.environment;
                match (transport, of_signature) {
                    (Some(operation), _) => {
                        environment.for_transport(&mut command, operation, &layout);
                    }
                    (None, Some(OfSignature::Make(at, run))) => {
                        // It is not lent the lock of the store, where it writes nothing: a key can wait for a person.
                        environment.for_signing(&mut command, &layout.signing_of(run), at);
                    }
                    (None, Some(OfSignature::Check)) => {
                        environment.for_signature_check(&mut command, &layout);
                    }
                    (None, None) => environment.for_code(&mut command),
                }
                if of_signature.is_some() {
                    self.require_store(&layout)?;
                }
                if let Some(OfSignature::Make(_, run)) = of_signature {
                    // The program that signs can have the output of this Git, and so can one that it leaves behind.
                    let path = format!("{}/printed", layout.signing_of(run));
                    let file = files::create_for_output(Path::new(&path));
                    lent = Lent::Output(file.map_err(HostError::io("create", &path))?);
                    printed = Some(path);
                }
                if transport.is_some_and(|operation| operation != Operation::Look) {
                    self.require_store(&layout)?;
                    // The store is where it puts objects. A push can get some too, from an old Git in a partial clone.
                    self.end_readers();
                    // It writes to the store, a push when it fetches in a partial clone. What it says about the remote is
                    // needed, and it reads no input.
                    if let Some(lock) = self.lock_of_store(&layout)? {
                        lent = Lent::Input(lock);
                    }
                }
                command
                    .arg(git_dir_option(&layout.git_dir))
                    .current_dir(layout.worktree.as_ref().unwrap_or(&layout.git_dir));
            }
            Repo::Loose | Repo::Packs => {
                self.require_store(&layout)?;
                let made = part.insert(store::Part::make(&layout, repo == Repo::Packs)?);
                self.environment.for_store(&mut command);
                command
                    .args(store_options(made.path()))
                    .current_dir(made.path());
            }
            Repo::Store => {
                self.require_store(&layout)?;
                let environment = &self.environment;
                match code_commands::in_own(args) {
                    Some(InOwn::Copy(run)) => {
                        let directory = layout.signing_of(run);
                        environment.for_own(&mut command, &directory, Some(&layout));
                    }
                    Some(InOwn::Read(run)) => {
                        environment.for_own(&mut command, &layout.signing_of(run), None);
                    }
                    None if code_commands::sees_both(args) => {
                        environment.for_store_and_code(&mut command, &layout);
                    }
                    None => environment.for_store(&mut command),
                }
                command
                    .args(store_options(&layout.store()))
                    .current_dir(layout.store());
                if let Some(question) = Question::of(args) {
                    let git = layout.git_version;
                    let output = self.readers.ask(git, command, question, stdin)?;
                    *stdout = output.stdout;
                    return Ok(Ended {
                        status: output.status,
                        stderr: output.stderr,
                    });
                }
                if code_commands::writes(args) {
                    self.end_readers();
                    let lock = self.lock_of_store(&layout)?;
                    if args.contains(&"fast-import") {
                        let objects = format!("{}/objects", layout.store());
                        let input = files::import_input(Path::new(&objects), stdin).map_err(
                            HostError::io("prepare input for git fast-import in", &objects),
                        )?;
                        lent = Lent::Import { input, lock };
                    } else if let Some(lock) = lock {
                        // This one starts no program and reads no input, and why it ended is needed.
                        lent = match args.contains(&"index-pack") && stdin.is_empty() {
                            true => Lent::Input(lock),
                            false => Lent::Errors(lock),
                        };
                    }
                }
            }
        }
        command.args(args);
        let limit =
            matches!(transport, Some(Operation::Fetch | Operation::FetchAlone)).then(|| Fetch {
                time: self.time_to_fetch,
                // Also covers redirected input and output. An automatic round cannot ask a question.
                foreground: self.waits.is_some()
                    && self.environment.automatic.is_none()
                    && File::open("/dev/tty").is_ok(),
            });
        let ended = capture_into(command, "git", stdin, lent, late, (capture, stdout), limit)?;
        drop(part);
        if let Some(path) = printed {
            *stdout = files::read(Path::new(&path), &path, MAX_OUTPUT_BYTES)?;
        }
        Ok(ended)
    }
}

/// Counts the time of a wait for another command, and calls `tell` when the person has to be told of it.
fn counted<'w>(
    mut waits: Option<&'w mut Waits>,
    tell: &'w mut dyn FnMut(),
) -> impl FnMut(Duration) + 'w {
    move |time| {
        if let Some(waits) = waits.as_deref_mut() {
            waits.add(time);
            if waits.is_due() {
                tell();
            }
        }
    }
}

impl Host for RealHost {
    fn blame(&mut self, args: &[&str]) -> Result<Output, HostError> {
        if !code_commands::is_blame(args) {
            return self.git(Repo::Code, args, b"");
        }
        let mut stdout = Vec::new();
        let ended = self.git_to(Repo::Code, args, b"", None, (Capture::Blame, &mut stdout))?;
        Ok(ended.with(stdout))
    }

    fn reflog_actions(&mut self, head: &str, newest: usize) -> Result<Output, HostError> {
        let count = format!("--max-count={newest}");
        let args = crate::host::reflog_actions(head, &count);
        let mut stdout = Vec::new();
        let ended = self.git_to(
            Repo::Code,
            &args,
            b"",
            None,
            (Capture::Actions, &mut stdout),
        )?;
        Ok(ended.with(stdout))
    }

    fn git(&mut self, repo: Repo, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        let mut stdout = Vec::new();
        let ended = self.git_to(repo, args, stdin, None, (Capture::All, &mut stdout))?;
        Ok(ended.with(stdout))
    }

    fn git_with_a_person(
        &mut self,
        repo: Repo,
        args: &[&str],
        stdin: &[u8],
        waits: &mut dyn FnMut(),
    ) -> Result<Output, HostError> {
        let mut stdout = Vec::new();
        let late = Late {
            after: self.patience,
            tell: waits,
        };
        let ended = self.git_to(repo, args, stdin, Some(late), (Capture::All, &mut stdout))?;
        Ok(ended.with(stdout))
    }

    fn git_into(
        &mut self,
        repo: Repo,
        args: &[&str],
        stdin: &[u8],
        printed: &mut Vec<u8>,
    ) -> Result<i32, HostError> {
        let ended = self.git_to(repo, args, stdin, None, (Capture::All, printed))?;
        Ok(ended.status)
    }

    fn run(&mut self, program: &str, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        capture(self.other(program, args)?, program, stdin)
    }

    fn run_within(
        &mut self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
        bounds: Bounds,
    ) -> Result<Output, HostError> {
        let mut command = self.other(program, args)?;
        // These are for a Git of gitregister alone, and the program can run Git for the user.
        for name in [OWN_GIT, "GIT_NO_REPLACE_OBJECTS", "GIT_NO_LAZY_FETCH"] {
            command.env_remove(name);
        }
        forge::capture_within(command, program, stdin, bounds)
    }

    fn spawn_detached(&mut self, args: &[&str]) -> Result<(), HostError> {
        // What is started is this program, which may drain the queue into the store.
        self.end_readers();
        let mut command = Command::new(&self.self_exe);
        self.environment.without_repository(&mut command);
        // The child has to find the same repository, also when only `GIT_DIR` named it here. Inside a
        // Git directory there is no worktree to name, and the working directory is enough.
        if let Some((_, layout)) = &self.found {
            if let Some(worktree) = &layout.worktree {
                command.env("GIT_WORK_TREE", worktree);
            }
            if layout.worktree.is_some() || layout.is_bare {
                command.env("GIT_DIR", &layout.git_dir);
            }
        }
        command
            .args(args)
            .current_dir(&self.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map(drop)
            .map_err(HostError::io("start", &self.self_exe.display().to_string()))
    }

    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        files::read(&self.at(path), path, limit)
    }

    fn read_start(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        files::read_start(&self.at(path), path, limit)
    }

    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        self.before_write("write", path)?;
        let done = files::write_atomic(&self.at(path), bytes);
        self.written("write", path, done)
    }

    fn write_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        self.before_write("write", path)?;
        let done = files::write_unsynced(&self.at(path), bytes);
        self.written("write", path, done)
    }

    fn create_directory(&mut self, path: &str) -> Result<bool, HostError> {
        self.before_write("create", path)?;
        let made = files::create_directory(&self.at(path));
        self.written("create", path, made)
    }

    fn write_from(&mut self, directory: &str, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        self.before_content(directory)?;
        self.before_content(path)?;
        let register = self.register_around(path);
        let written = files::write_from(
            &self.at(directory),
            &self.at(path),
            bytes,
            register.as_deref(),
        );
        self.written("write", path, written)
    }

    fn remove_temporaries(&mut self, directory: &str, age: u64) -> Result<u64, HostError> {
        self.before_change(directory)?;
        let at = self.at(directory);
        if files::metadata(&at)
            .map_err(HostError::io("look at", directory))?
            .kind
            != EntryKind::Dir
        {
            return Ok(0);
        }
        files::remove_temporaries(&at, self.now(), age).map_err(HostError::io("remove", directory))
    }

    fn create_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError> {
        self.before_write("create", path)?;
        let done = files::create_unsynced(&self.at(path), bytes);
        self.written("create", path, done)
    }

    fn create_all_unsynced(&mut self, files: &[(String, &[u8])]) -> Result<Vec<bool>, HostError> {
        for (path, _) in files {
            self.before_write("create", path)?;
        }
        let at: Vec<(PathBuf, &[u8])> = files
            .iter()
            .map(|(path, bytes)| (self.at(path), *bytes))
            .collect();
        let path = files.first().map_or("", |(path, _)| path);
        let done = files::create_all_unsynced(&at);
        self.written("create", path, done)
    }

    fn replace_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        self.before_change(path)?;
        files::replace_unsynced(&self.at(path), path, bytes)
    }

    fn create_user_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError> {
        self.before_write("create", path)?;
        let done = files::create_user_file(&self.at(path), bytes);
        self.written("create", path, done)
    }

    fn exchange(
        &mut self,
        path: &str,
        old: Option<&[u8]>,
        new: &[u8],
        mode: u32,
    ) -> Result<bool, HostError> {
        self.before_write("write", path)?;
        let done = files::exchange(&self.at(path), old, new, mode);
        self.written("write", path, done)
    }

    fn set_mode(&mut self, path: &str, old: &[u8], mode: u32) -> Result<bool, HostError> {
        self.before_change(path)?;
        files::set_mode(&self.at(path), old, mode).map_err(HostError::io("change", path))
    }

    fn append(&mut self, path: &str, line: &[u8]) -> Result<(), HostError> {
        self.before_content(path)?;
        files::append(&self.at(path), line).map_err(HostError::io("append to", path))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), HostError> {
        self.before_change(from)?;
        self.before_content(to)?;
        let register = self.register_around(to);
        let done = files::rename(&self.at(from), &self.at(to), register.as_deref());
        done.map_err(|error| match self.is_deleted(to) {
            true => HostError::NoStore,
            false => HostError::io("rename", from)(error),
        })
    }

    fn remove_if_present(&mut self, path: &str) -> Result<bool, HostError> {
        self.before_change(path)?;
        files::remove_if_present(&self.at(path)).map_err(HostError::io("remove", path))
    }

    fn remove_file(&mut self, path: &str) -> Result<(), HostError> {
        self.before_change(path)?;
        files::remove(&self.at(path)).map_err(HostError::io("remove", path))
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), HostError> {
        self.before_change(path)?;
        files::remove_dir(&self.at(path)).map_err(HostError::io("remove", path))
    }

    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError> {
        files::list(&self.at(path), path, MAX_DIR_ENTRIES)
    }

    fn visit_dir(
        &mut self,
        path: &str,
        see: &mut dyn FnMut(Option<&str>, EntryKind) -> bool,
    ) -> Result<(), HostError> {
        files::visit(&self.at(path), see).map_err(HostError::io("list", path))
    }

    fn move_unnamed(&mut self, path: &str, aside: &str) -> Result<usize, HostError> {
        self.before_content(aside)?;
        let (at, to) = (self.at(path), self.at(aside));
        let register = self.register_around(aside);
        files::move_unnamed(&at, &to, MAX_DIR_ENTRIES, register.as_deref())
            .map_err(HostError::io("rename", path))
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        files::metadata(&self.at(path)).map_err(HostError::io("look at", path))
    }

    fn target_metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        files::target_metadata(&self.at(path)).map_err(HostError::io("look at", path))
    }

    fn absolute(&self, path: &str) -> Result<String, HostError> {
        files::absolute(&self.cwd, path)
    }

    fn resolve(&mut self, path: &str) -> Result<String, HostError> {
        self.paths.ask(self.at(path), path, files::resolve)
    }

    fn read_link(&mut self, path: &str) -> Result<String, HostError> {
        self.paths.ask(self.at(path), path, files::read_link)
    }

    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError> {
        self.before_change(path)?;
        let (file, locked) = match files::open_lock(&self.at(path)) {
            // This one is about the file, which is there. The others are those of a directory that went.
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                Err(HostError::io("lock", path)(error))
            }
            opened => self.written("lock", path, opened),
        }?;
        if locked == Locked::Held {
            self.locks.insert(path.to_string(), file);
        }
        Ok(locked)
    }

    fn probe_lock(&mut self, path: &str) -> Result<Option<Locked>, HostError> {
        files::probe_lock(&self.at(path), path)
    }

    fn unlock(&mut self, path: &str) -> Result<(), HostError> {
        // Closes the file.
        self.locks.remove(path);
        Ok(())
    }

    fn env(&self, name: &str) -> Option<String> {
        self.environment.get(name)?.to_str().map(str::to_string)
    }

    fn env_os(&self, name: &str) -> Option<OsString> {
        self.environment.get(name).map(OsString::from)
    }

    fn now(&self) -> u64 {
        // A clock before 1970 is wrong anyway, and one after 2554 does not fit.
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::files::flushes;

    // REQ-CAPTURE-009, REQ-NFR-004 (DECISIONS D39): what only a hook writes is not flushed to the disk, and everything
    // else is.
    #[test]
    fn only_the_writes_of_a_hook_are_not_flushed() {
        let name = files::unique_name("gitregister-test-flush");
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).unwrap();
        let mut host = RealHost::new(dir.clone(), Vec::new(), PathBuf::new(), Mode::Background);
        let flushed = |before: usize| flushes() - before;

        let before = flushes();
        assert_eq!(host.create_unsynced("event", b"x"), Ok(true));
        host.replace_unsynced("event", b"y").unwrap();
        host.write_unsynced("facts", b"x").unwrap();
        assert_eq!(flushed(before), 0);

        host.write_file_atomic("state", b"x").unwrap();
        assert_eq!(flushed(before), 1);
        assert_eq!(host.exchange("new", None, b"x", 0o600), Ok(true));
        assert_eq!(flushed(before), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    // REQ-INST-005, REQ-NFR-004: the person who typed a command is told once, when all of its waits together are a second or
    // more. Nobody is told of a command that a hook or another program started.
    #[test]
    fn a_person_is_told_once_that_a_command_waits() {
        let told = |mode, times: &[u64]| -> Vec<usize> {
            let mut host = RealHost::new(PathBuf::new(), Vec::new(), PathBuf::new(), mode);
            let told = std::cell::Cell::new(0);
            let mut tell = || told.set(told.get() + 1);
            let mut waited = counted(host.waits(), &mut tell);
            let count = |time: &u64| {
                waited(Duration::from_millis(*time));
                told.get()
            };
            times.iter().map(count).collect()
        };
        assert_eq!(
            told(Mode::Foreground, &[0, 999, 1, 5000, 1]),
            [0, 0, 1, 1, 1]
        );
        assert_eq!(told(Mode::Foreground, &[u64::MAX, u64::MAX]), [1, 1]);
        assert_eq!(told(Mode::Background, &[0, 999, 1, 5000]), [0; 4]);
    }

    /// The one place where the environment of the process counts.
    // REQ-STORE-003
    #[test]
    fn the_host_of_a_process_has_its_environment_and_directory() {
        let host = RealHost::from_process(Mode::Foreground).unwrap();
        assert_eq!(host.env("PATH"), std::env::var("PATH").ok());
        assert_eq!(host.cwd, std::env::current_dir().unwrap());
        assert_eq!(host.self_exe, std::env::current_exe().unwrap());
    }
}
