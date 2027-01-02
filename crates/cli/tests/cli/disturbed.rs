//! The real machine with a clock that a test sets, and with one disturbance if it asks for it.

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use register_cli::Machine;
use register_host::fake::FakeHost;
use register_host::forge::Bounds;
use register_host::{
    EntryKind, HookPlace, Host, HostError, Layout, Listing, Locked, Metadata, Output, RealHost,
    Removal, Repo, Waits,
};

use crate::machines::{Writes, busy, fake, layout, unsupported, watched};
use crate::{Fixture, PATIENCE, real, run_on, take};

/// How a call goes wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// It fails, and the program goes on.
    Fails,
    /// The process ends while it writes the input of Git, which gets the first half. Another call is not made at all.
    EndsWithin,
    /// The process ends when the call is done, and does not see the answer.
    EndsAfter,
}

/// What a forge answers to the last argument of a program that asks it.
type OnQuestion = Box<dyn FnMut(&str) -> Output>;

/// What another program does at a call about a file, given its path.
type OnPath = Box<dyn FnMut(&str)>;

/// What another program does at a command of Git, given its arguments.
type OnGit = Box<dyn FnMut(&[&str])>;

/// How the answer of a command of Git is lost.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// Git is killed after its work.
    Killed,
    /// It ends without a word.
    Silent,
    /// The same, and nothing is heard from a remote after it either.
    Away,
    /// The same, but the remote answers from the second time on that it is asked.
    Briefly,
}

pub struct Disturbed {
    host: RealHost,
    /// Nanoseconds since 1970.
    pub now: u64,
    /// The fault, and at which call from 1 on.
    pub fault: Option<(usize, Fault)>,
    pub calls: usize,
    /// The fault at a write instead, from 1 on: a command of Git that writes here or on a remote, or a file.
    pub at_write: Option<(usize, Fault)>,
    /// How many of these there were.
    pub writes: usize,
    /// What another program does just before this call, from 1 on.
    pub before_call: Option<(usize, Box<dyn FnMut()>)>,
    /// What looks on before each call.
    pub before_each: Option<Box<dyn FnMut()>>,
    /// Whether the command may start a drain. It is not started.
    pub starts: bool,
    /// Which of the calls can have changed something on the disk.
    pub changes: Vec<usize>,
    /// Whether the call that failed was one of Git.
    pub failed_git: bool,
    /// Which of the calls were of Git.
    pub of_git: Vec<usize>,
    /// Which of the calls gave Git an input.
    pub with_input: Vec<usize>,
    /// Each command of Git.
    pub git: Vec<String>,
    /// The names of the objects whose content Git was asked for each time, and how often a lock was asked for before.
    pub contents: Vec<(usize, String)>,
    /// How long each of them took.
    pub took: Vec<Duration>,
    /// How long the commands of Git took together.
    pub in_git: Duration,
    /// How long the writing of files took together.
    pub in_writes: Duration,
    /// How often a lock was asked for.
    pub locked: usize,
    /// How often it was asked whether somebody waits for the lock.
    pub looked_for_waiting: usize,
    /// How many commands of Git there were before each time.
    pub git_before_lock: Vec<usize>,
    /// How often the lock is still found busy.
    pub busy: usize,
    /// Whether another host of the test can have the lock, so that the command hears the true answer.
    pub contends: bool,
    /// Whether the system gives no random bytes.
    pub has_no_random_source: bool,
    /// Whether the filesystem has no locks.
    pub without_locks: bool,
    /// The same from this request for the lock on, from 1 on.
    pub without_locks_from: Option<usize>,
    pub pauses: usize,
    /// What a forge answers. Without it nothing may ask one.
    pub forge: Option<OnQuestion>,
    /// What happens while a pause lasts.
    pub instead_of_pause: Option<Box<dyn FnMut()>>,
    /// What another program does before each `fast-import`.
    pub meanwhile: Option<Box<dyn FnMut()>>,
    /// What another program does just before the lock is taken.
    pub before_lock: Option<Box<dyn FnMut()>>,
    /// What another program does while the register is removed, when its directory is empty and still there. Without it
    /// nothing may remove the register.
    pub while_removing: Option<Box<dyn FnMut()>>,
    /// The same when it asks for the lock on the directory.
    pub before_removing: Option<Box<dyn FnMut()>>,
    /// What another program does just before a file is written, given its path.
    pub before_write: Option<OnPath>,
    /// The source path just before a rename.
    pub before_rename: Option<OnPath>,
    /// Whether the command may change hooks.
    pub installs: bool,
    /// Whether each file can be run, whatever mode it is given, as on a file system without permission bits.
    pub without_modes: bool,
    /// Whether the disk has no room for a new hook file.
    pub is_full: bool,
    /// What another program does after a file was read, given its path.
    pub after_read: Option<OnPath>,
    /// Whether the command may write to the log and move files, as only the drain does.
    pub drains: bool,
    /// Whether a round of automatic sync may append its summary.
    pub auto_log: bool,
    /// A word of a command of Git that is always refused.
    pub refuses: Option<&'static str>,
    /// What another program does before the first of them.
    pub before_refusal: Option<Box<dyn FnOnce()>>,
    /// A word of a command of Git that is not run, and what it answers.
    pub answers: Option<(&'static str, Output)>,
    /// Successive answers of count-objects. The last one stands until another is supplied.
    pub counts: Vec<Output>,
    /// A program that a command may ask for and that is not there.
    pub lacks: Option<&'static str>,
    /// Whether a command may run programs, as `doctor` does to ask for their versions.
    pub runs: bool,
    /// A word of a command of Git that does its work and whose answer is lost, how many of them are answered before, and how it
    /// is lost.
    pub loses: Option<(&'static str, usize, Lost)>,
    /// What happens after each answer of a remote to the question which refs it has.
    pub after_look: Option<Box<dyn FnMut()>>,
    /// What happens before each command of Git.
    pub before_git: Option<OnGit>,
    /// What happens before each push.
    pub before_push: Option<Box<dyn FnMut()>>,
    /// How the connection to every remote is lost since then: a look ends without a word.
    is_cut: Option<Lost>,
    /// A part of the path of a file that is the last thing which is written: the process ends then.
    pub ends_after_writing: Option<&'static str>,
    /// A part of the path of files that cannot be removed or renamed.
    pub keeps: Option<&'static str>,
    /// The end of the path of a directory that cannot be listed: for a failure, or because it has too many entries.
    pub unlisted: Option<(&'static str, bool)>,
    /// A part of the path of files that cannot be written.
    pub unwritten: Option<&'static str>,
    /// What another drain does when this one has announced itself, on a filesystem without locks.
    pub announced: Option<Box<dyn FnMut()>>,
    /// Each file that was read, with its size.
    pub read: Vec<(String, usize)>,
    /// Each file of which anything was read.
    pub opened: Vec<String>,
    /// Each directory that was listed.
    pub listed: Vec<String>,
    /// What was said on standard error before the end of the command.
    pub said: Said,
    /// How long the command has waited for others, or none when no person typed it.
    pub waits: Option<Waits>,
}

/// Standard error of a machine, which another thread can read while the command runs.
#[derive(Debug, Clone, Default)]
pub struct Said(Arc<Mutex<Vec<u8>>>);

impl Said {
    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for Said {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Disturbed {
    pub fn new(cwd: impl AsRef<Path>) -> Disturbed {
        Disturbed::on(real(cwd))
    }

    /// The same for a machine that a test made in another way.
    pub fn on(host: RealHost) -> Disturbed {
        Disturbed {
            host,
            now: 1_800_000_000_000_000_000,
            fault: None,
            calls: 0,
            at_write: None,
            writes: 0,
            before_call: None,
            before_each: None,
            starts: false,
            changes: Vec::new(),
            failed_git: false,
            of_git: Vec::new(),
            with_input: Vec::new(),
            git: Vec::new(),
            contents: Vec::new(),
            took: Vec::new(),
            in_git: Duration::ZERO,
            in_writes: Duration::ZERO,
            locked: 0,
            looked_for_waiting: 0,
            git_before_lock: Vec::new(),
            busy: 0,
            contends: false,
            has_no_random_source: false,
            without_locks: false,
            without_locks_from: None,
            pauses: 0,
            forge: None,
            instead_of_pause: None,
            meanwhile: None,
            before_lock: None,
            while_removing: None,
            before_removing: None,
            before_write: None,
            before_rename: None,
            installs: false,
            without_modes: false,
            is_full: false,
            after_read: None,
            drains: false,
            auto_log: false,
            refuses: None,
            before_refusal: None,
            answers: None,
            counts: Vec::new(),
            lacks: None,
            runs: false,
            loses: None,
            after_look: None,
            before_git: None,
            before_push: None,
            is_cut: None,
            ends_after_writing: None,
            keeps: None,
            unlisted: None,
            unwritten: None,
            announced: None,
            read: Vec::new(),
            opened: Vec::new(),
            listed: Vec::new(),
            said: Said::default(),
            waits: Some(Waits::default()),
        }
    }

    /// How often this file was read.
    pub fn reads_of(&self, path: &str) -> usize {
        self.read.iter().filter(|(read, _)| read == path).count()
    }

    /// Passes a call on, unless the fault says otherwise. It is given how much of its input to use.
    fn pass<T>(
        &mut self,
        call: impl FnOnce(&mut RealHost, bool) -> Result<T, HostError>,
    ) -> Result<T, HostError> {
        self.calls += 1;
        if let Some(before_each) = &mut self.before_each {
            before_each();
        }
        if let Some((at, before_call)) = &mut self.before_call
            && *at == self.calls
        {
            before_call();
        }
        let gone = Err(HostError::Killed {
            program: "test".to_string(),
            signal: 9,
        });
        let Some((at, fault)) = self.fault else {
            return call(&mut self.host, true);
        };
        match (self.calls.cmp(&at), fault) {
            (std::cmp::Ordering::Less, _) | (std::cmp::Ordering::Greater, Fault::Fails) => {
                call(&mut self.host, true)
            }
            (std::cmp::Ordering::Equal, Fault::EndsAfter) => {
                let _ = call(&mut self.host, true);
                gone
            }
            (std::cmp::Ordering::Equal, Fault::EndsWithin) => {
                let _ = call(&mut self.host, false);
                gone
            }
            _ => gone,
        }
    }

    /// Counts the next call as a write, and disturbs it when it is the one.
    fn counts_write(&mut self) {
        self.writes += 1;
        if let Some((at, fault)) = self.at_write
            && at == self.writes
        {
            self.fault = Some((self.calls + 1, fault));
        }
    }

    /// Lets another program act before a file is written.
    fn begin_write(&mut self, path: &str) {
        if let Some(before_write) = &mut self.before_write {
            before_write(path);
        }
    }

    /// The failure of a call that this machine never makes. What is not there is not there on this machine either.
    fn refusal<T>(&self, path: &str) -> Option<Result<T, HostError>> {
        let is_there = std::fs::symlink_metadata(path).is_ok();
        let is_kept = is_there && self.keeps.is_some_and(|part| path.contains(part));
        is_kept.then(|| failed("remove", path))
    }

    /// The same for a call that is made whole or not at all.
    fn whole<T>(
        &mut self,
        call: impl FnOnce(&mut RealHost) -> Result<T, HostError>,
    ) -> Result<T, HostError> {
        self.pass(|host, is_whole| match is_whole {
            true => call(host),
            false => Err(HostError::NoStore),
        })
    }
}

/// The answer of a lock that no other host has: only this machine says that one is busy, and it is told to. A lock that a
/// command before has given back can still be found busy for a moment, because a program that another test starts has every
/// open file of this process until it runs. The command under test does not hear of that: it would ask once more, and what
/// a test counts or does at a certain request would be about another one. A lock that the command itself has not given back
/// stays busy, and the test fails.
fn free(host: &mut RealHost, path: &str) -> Result<Locked, HostError> {
    let start = Instant::now();
    loop {
        match host.try_lock(path) {
            Ok(Locked::Busy) => {}
            answer => return answer,
        }
        assert!(start.elapsed() < PATIENCE, "somebody keeps the lock");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn failed<T>(operation: &'static str, path: &str) -> Result<T, HostError> {
    Err(HostError::Io {
        operation,
        path: path.to_string(),
        kind: std::io::ErrorKind::PermissionDenied,
        code: Some(13),
    })
}

impl Disturbed {
    /// The mode that a file gets for this one.
    fn mode_of(&self, mode: u32) -> u32 {
        match self.without_modes {
            true => mode | 0o111,
            false => mode,
        }
    }
}

impl Machine for &mut Disturbed {
    fn discover(&mut self) -> Result<Layout, HostError> {
        self.whole(RealHost::discover)
    }

    fn discover_for_hook(&mut self, _: Option<&str>, _: bool) -> Result<HookPlace, HostError> {
        panic!("this command is no hook")
    }

    fn discover_each_for_hook(&mut self, _: &[&str]) -> Vec<Result<HookPlace, HostError>> {
        panic!("this command is no hook")
    }

    fn return_to(&mut self, _: &str) -> bool {
        panic!("this command is no hook")
    }

    fn ensure_store(&mut self) -> Result<bool, HostError> {
        self.whole(RealHost::ensure_store)
    }

    fn remove_register(&mut self) -> Result<(), HostError> {
        let emptied = self.while_removing.take();
        let mut emptied = emptied.expect("nothing removes the register");
        let mut before = self.before_removing.take();
        self.whole(|host| {
            host.remove_register_in_steps(&mut |step| match step {
                Removal::Waits => before.iter_mut().for_each(|before| before()),
                Removal::Emptied => emptied(),
            })
        })
    }

    /// This look at the end of a command is no step of its work, so it is not counted and nothing disturbs it.
    fn has_no_register(&mut self) -> Option<bool> {
        self.host.has_no_register()
    }

    fn own_path(&self) -> Option<String> {
        self.host.own_path()
    }

    fn random_bytes(&mut self) -> Result<[u8; 16], HostError> {
        match self.has_no_random_source {
            true => Err(HostError::ProgramNotFound {
                program: "random".to_string(),
            }),
            false => self.host.random_bytes(),
        }
    }

    /// It takes no time, because what this machine says does not change with it.
    fn pause(&mut self, _: Duration) {
        self.pauses += 1;
        if let Some(meanwhile) = &mut self.instead_of_pause {
            meanwhile();
        }
    }

    fn messages(&mut self) -> Box<dyn Write> {
        Box::new(self.said.clone())
    }

    fn waits(&mut self) -> Option<&mut Waits> {
        self.waits.as_mut()
    }
}

fn without_a_word() -> Output {
    Output {
        status: 128,
        stdout: Vec::new(),
        stderr: Vec::new(),
    }
}

const DRAFT_MARKER: &str = "/register/state/drafts/";

impl Host for &mut Disturbed {
    fn git(&mut self, repo: Repo, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        self.git_with_a_person(repo, args, stdin, &mut || panic!("this Git asks nobody"))
    }

    fn git_with_a_person(
        &mut self,
        repo: Repo,
        args: &[&str],
        stdin: &[u8],
        waits: &mut dyn FnMut(),
    ) -> Result<Output, HostError> {
        let asks = args.contains(&"commit-tree");
        let command = format!("{repo:?}: git {}", args.join(" "));
        let is_refused = self.refuses.is_some_and(|word| command.contains(word));
        let is_lost = |(word, answered, _): &mut (&str, usize, Lost)| {
            let is_it = command.contains(*word);
            let is_last = is_it && *answered == 0;
            *answered = answered.saturating_sub(usize::from(is_it));
            is_last
        };
        let lost = self.loses.take_if(is_lost);
        if let Some(before) = &mut self.before_git {
            before(args);
        }
        if args.contains(&"push")
            && let Some(before) = &mut self.before_push
        {
            before();
        }
        let is_look = args.contains(&"ls-remote");
        self.git.push(command);
        if args.contains(&"--batch") {
            let names = String::from_utf8_lossy(stdin).into_owned();
            self.contents.push((self.locked, names));
        }
        if is_look && let Some(lost) = self.is_cut {
            self.is_cut = self.is_cut.filter(|_| lost == Lost::Away);
            return Ok(without_a_word());
        }
        if args.contains(&"count-objects") && !self.counts.is_empty() {
            return Ok(if self.counts.len() == 1 {
                self.counts[0].clone()
            } else {
                self.counts.remove(0)
            });
        }
        if let Some((word, answer)) = &self.answers
            && args.contains(word)
        {
            return Ok(answer.clone());
        }
        if is_refused {
            if let Some(before) = self.before_refusal.take() {
                before();
            }
            return Err(HostError::Killed {
                program: "git".to_string(),
                signal: 9,
            });
        }
        if args.contains(&"fast-import")
            && let Some(meanwhile) = &mut self.meanwhile
        {
            meanwhile();
        }
        if ["fast-import", "update-ref", "gc"]
            .iter()
            .any(|word| args.contains(word))
        {
            self.changes.push(self.calls + 1);
        }
        if ["fast-import", "update-ref", "gc", "push", "fetch"]
            .iter()
            .any(|word| args.contains(word))
        {
            self.counts_write();
        }
        if !stdin.is_empty() {
            self.with_input.push(self.calls + 1);
        }
        self.of_git.push(self.calls + 1);
        if self.fault == Some((self.calls + 1, Fault::Fails)) {
            self.failed_git = true;
        }
        let start = Instant::now();
        let output = self.pass(|host, is_whole| {
            let end = if is_whole {
                stdin.len()
            } else {
                stdin.len() / 2
            };
            if !is_whole && stdin.is_empty() {
                return Err(HostError::NoStore);
            }
            match asks {
                true => host.git_with_a_person(repo, args, &stdin[..end], waits),
                false => host.git(repo, args, &stdin[..end]),
            }
        });
        self.took.push(start.elapsed());
        self.in_git += start.elapsed();
        if is_look && let Some(after) = &mut self.after_look {
            after();
        }
        let Some((_, _, lost)) = lost else {
            return output;
        };
        if lost == Lost::Killed {
            return Err(HostError::Killed {
                program: "git".to_string(),
                signal: 9,
            });
        }
        self.is_cut = matches!(lost, Lost::Away | Lost::Briefly).then_some(lost);
        Ok(without_a_word())
    }

    fn run(&mut self, program: &str, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        if self.runs {
            return self.host.run(program, args, stdin);
        }
        assert_eq!(self.lacks, Some(program), "ran {program}");
        failed("run", program)
    }

    fn run_within(
        &mut self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
        bounds: Bounds,
    ) -> Result<Output, HostError> {
        // A compressed transcript is unpacked by the real program.
        if program == "zstd" {
            return self.whole(|host| host.run_within(program, args, stdin, bounds));
        }
        let forge = self.forge.as_mut();
        let forge = forge.unwrap_or_else(|| panic!("asked a forge with {program}"));
        Ok(forge(args.last().unwrap()))
    }

    fn spawn_detached(&mut self, args: &[&str]) -> Result<(), HostError> {
        assert!(self.starts, "started {args:?} in the background");
        Ok(())
    }

    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        self.opened.push(path.to_string());
        let read = self.whole(|host| host.read_file(path, limit));
        let bytes = read.as_ref().map_or(0, Vec::len);
        self.read.push((path.to_string(), bytes));
        if let Some(after_read) = &mut self.after_read {
            after_read(path);
        }
        read
    }

    fn read_start(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        self.opened.push(path.to_string());
        self.whole(|host| host.read_start(path, limit))
    }

    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        // The second sync can run a drain of its own. Its remote state is still durable.
        let state = self.auto_log && path.contains("/state/remotes/");
        // Unlike the caches (D39), an abandoned draft's only evidence must reach disk (D112).
        let draft = path.rsplit_once(DRAFT_MARKER);
        if let Some((common, id)) = draft {
            assert_eq!(common, self.host.discover().unwrap().common_dir);
            assert!(
                register_kernel::names::is_hash_id(id),
                "invalid draft marker {path}"
            );
            assert!(bytes.is_empty(), "nonempty draft marker {path}");
        }
        // A drain that upgrades an old store replaces the config under the lock (D76).
        assert!(
            !self.drains || state || path.ends_with("/store.git/config") || draft.is_some(),
            "waited for the disk with {path}"
        );
        if self.unwritten.is_some_and(|part| path.contains(part)) {
            return failed("write", path);
        }
        self.begin_write(path);
        if draft.is_some() {
            self.changes.push(self.calls + 1);
        }
        self.counts_write();
        if self
            .ends_after_writing
            .is_some_and(|part| path.contains(part))
        {
            self.fault = Some((self.calls + 1, Fault::EndsAfter));
        }
        self.whole(|host| host.write_file_atomic(path, bytes))
    }

    fn create_directory(&mut self, path: &str) -> Result<bool, HostError> {
        assert!(
            (self.without_locks || self.without_locks_from.is_some_and(|n| self.locked >= n))
                && path.contains("/state/drains/"),
            "created {path}"
        );
        self.begin_write(path);
        self.changes.push(self.calls + 1);
        let created = self.whole(|host| host.create_directory(path));
        if created == Ok(true) {
            let modified = std::time::UNIX_EPOCH + Duration::from_nanos(self.now);
            if let Ok(dir) = std::fs::File::open(path) {
                dir.set_modified(modified).unwrap();
            }
        }
        if let Some(announced) = &mut self.announced {
            announced();
        }
        created
    }

    fn write_from(&mut self, directory: &str, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        assert!(!path.contains(DRAFT_MARKER), "wrote {path} without a sync");
        assert!(
            (self.without_locks || self.without_locks_from.is_some_and(|n| self.locked >= n))
                && directory.contains("/state/drains/"),
            "wrote {path}"
        );
        if self.unwritten.is_some_and(|part| path.contains(part)) {
            return failed("write", path);
        }
        self.begin_write(path);
        self.changes.push(self.calls + 1);
        let wrote = self.whole(|host| host.write_from(directory, path, bytes));
        if wrote.is_ok()
            && let Ok(dir) = std::fs::File::open(directory)
        {
            dir.set_modified(std::time::UNIX_EPOCH + Duration::from_nanos(self.now))
                .unwrap();
        }
        wrote
    }

    fn remove_temporaries(&mut self, directory: &str, age: u64) -> Result<u64, HostError> {
        self.whole(|host| host.remove_temporaries(directory, age))
    }

    fn create_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<bool, HostError> {
        if self.without_locks && path.ends_with("/refs/register/ledger.lock") {
            self.begin_write(path);
            self.changes.push(self.calls + 1);
            self.counts_write();
            return self.whole(|host| host.create_unsynced(path, bytes));
        }
        let is_announced = self.without_locks && path.contains("/state/drains/");
        assert!(is_announced && self.drains, "created {path} as a hook does");
        self.begin_write(path);
        self.changes.push(self.calls + 1);
        let created = self.whole(|host| host.create_unsynced(path, bytes));
        if let Some(announced) = &mut self.announced {
            announced();
        }
        created
    }

    fn create_all_unsynced(&mut self, files: &[(String, &[u8])]) -> Result<Vec<bool>, HostError> {
        panic!("created {} files as a hook does", files.len())
    }

    fn replace_unsynced(&mut self, path: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("replaced {path} as a hook does")
    }

    fn write_unsynced(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        assert!(
            self.drains && !path.contains(DRAFT_MARKER),
            "wrote {path} without a sync"
        );
        if self.unwritten.is_some_and(|part| path.contains(part)) {
            return failed("write", path);
        }
        self.begin_write(path);
        self.changes.push(self.calls + 1);
        let start = Instant::now();
        let written = self.whole(|host| host.write_unsynced(path, bytes));
        self.in_writes += start.elapsed();
        written
    }

    fn exchange(
        &mut self,
        path: &str,
        old: Option<&[u8]>,
        new: &[u8],
        mode: u32,
    ) -> Result<bool, HostError> {
        use register_core::event::{self, Body, EventName};
        let is_since = path.ends_with("/register/state/since");
        let marker = path
            .rsplit_once("/events/")
            .and_then(|(_, name)| EventName::parse(name))
            .is_some();
        assert!(self.installs || is_since || marker, "exchanged {path}");
        if marker {
            assert!(old.is_none() && mode == 0o600);
            assert!(
                matches!(event::parse(new), Ok(event::Parsed::Known(event)) if matches!(event.body(), Body::Pushed(_)))
            );
        }
        if self.unwritten.is_some_and(|part| path.contains(part)) {
            return failed("write", path);
        }
        if self.is_full {
            return Err(HostError::Io {
                operation: "write",
                path: path.to_string(),
                kind: std::io::ErrorKind::StorageFull,
                code: Some(28),
            });
        }
        self.begin_write(path);
        if marker {
            self.counts_write();
            if self
                .ends_after_writing
                .is_some_and(|part| path.contains(part))
            {
                self.fault = Some((self.calls + 1, Fault::EndsAfter));
            }
        }
        let mode = self.mode_of(mode);
        self.whole(|host| host.exchange(path, old, new, mode))
    }

    fn set_mode(&mut self, path: &str, old: &[u8], mode: u32) -> Result<bool, HostError> {
        assert!(self.installs, "changed {path}");
        let mode = self.mode_of(mode);
        self.whole(|host| host.set_mode(path, old, mode))
    }

    fn append(&mut self, path: &str, line: &[u8]) -> Result<(), HostError> {
        // A file that is made to see whether a directory takes one, and removed at once, needs no sync. In the store it is empty.
        let is_empty = line.is_empty() || path.contains("/register/signing/");
        let is_probe = path.ends_with("/tmp_gitregister") && is_empty;
        let auto = self.auto_log
            && path.ends_with("/log")
            && line.split(|b| *b == b' ').nth(1) == Some(b"auto-sync");
        assert!(self.drains || is_probe || auto, "wrote to {path}");
        self.changes.push(self.calls + 1);
        self.whole(|host| host.append(path, line))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), HostError> {
        // An index that Git has made gets its name like that, too.
        let is_index = from.contains("/objects/pack/tmp_idx_") && to.ends_with(".idx");
        assert!(self.drains || is_index, "renamed {from}");
        if let Some(refusal) = self.refusal(from) {
            return refusal;
        }
        self.changes.push(self.calls + 1);
        if let Some(before) = &mut self.before_rename {
            before(from);
        }
        self.whole(|host| host.rename(from, to))
    }

    fn remove_if_present(&mut self, path: &str) -> Result<bool, HostError> {
        if let Some(refusal) = self.refusal(path) {
            return refusal;
        }
        self.changes.push(self.calls + 1);
        self.counts_write();
        self.whole(|host| host.remove_if_present(path))
    }

    fn remove_file(&mut self, path: &str) -> Result<(), HostError> {
        if let Some(refusal) = self.refusal(path) {
            return refusal;
        }
        self.changes.push(self.calls + 1);
        self.counts_write();
        self.whole(|host| host.remove_file(path))
    }

    fn move_unnamed(&mut self, path: &str, aside: &str) -> Result<usize, HostError> {
        assert!(self.drains, "moved files of {path}");
        self.whole(|host| host.move_unnamed(path, aside))
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), HostError> {
        if let Some(failed) = self.refusal(path) {
            return failed;
        }
        if path.contains("/state/drains/") {
            self.changes.push(self.calls + 1);
        }
        self.whole(|host| host.remove_dir(path))
    }

    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError> {
        self.listed.push(path.to_string());
        match self.unlisted.filter(|(end, _)| path.ends_with(end)) {
            Some((_, true)) => {
                return Err(HostError::TooManyEntries {
                    path: path.to_string(),
                    limit: 10,
                });
            }
            Some((_, false)) => return failed("list", path),
            None => {}
        }
        self.whole(|host| host.list_dir(path))
    }

    fn visit_dir(
        &mut self,
        path: &str,
        see: &mut dyn FnMut(Option<&str>, EntryKind) -> bool,
    ) -> Result<(), HostError> {
        self.whole(|host| host.visit_dir(path, see))
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        self.whole(|host| host.metadata(path))
    }

    fn target_metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        self.whole(|host| host.target_metadata(path))
    }

    fn absolute(&self, path: &str) -> Result<String, HostError> {
        self.host.absolute(path)
    }

    fn resolve(&mut self, path: &str) -> Result<String, HostError> {
        self.whole(|host| host.resolve(path))
    }

    fn read_link(&mut self, path: &str) -> Result<String, HostError> {
        self.whole(|host| host.read_link(path))
    }

    fn probe_lock(&mut self, path: &str) -> Result<Option<Locked>, HostError> {
        self.looked_for_waiting += usize::from(path.ends_with(".wait"));
        self.whole(|host| host.probe_lock(path))
    }

    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError> {
        if path.ends_with(".wait") {
            // It is no lock of the store, but says that a command waits for that one. It can be busy.
            return self.whole(|host| host.try_lock(path));
        }
        self.locked += 1;
        self.git_before_lock.push(self.git.len());
        if self.busy > 0 {
            self.busy -= 1;
            return busy(&mut self.host, path);
        }
        if let Some(before_lock) = &mut self.before_lock {
            before_lock();
        }
        let is_from = self
            .without_locks_from
            .is_some_and(|from| self.locked >= from);
        if self.without_locks || is_from {
            return unsupported(&mut self.host, path);
        }
        match self.contends {
            true => self.whole(|host| host.try_lock(path)),
            false => self.whole(|host| free(host, path)),
        }
    }

    fn unlock(&mut self, path: &str) -> Result<(), HostError> {
        let unlocked = self.whole(|host| host.unlock(path));
        if matches!(self.fault, Some((at, Fault::Fails)) if at == self.calls) {
            // The real one gives the lock back whatever happens: it closes a file. So a command that asks again gets it.
            let _ = self.host.unlock(path);
        }
        unlocked
    }

    fn env(&self, name: &str) -> Option<String> {
        self.host.env(name)
    }

    fn now(&self) -> u64 {
        self.now
    }
}

// REQ-INST-004: whatever a machine of the tests is told to say of locks, it says nothing of one whose directory is gone, as
// the real one. Otherwise a command that relies on the directory would pass its test.
#[test]
fn no_machine_of_the_tests_has_a_lock_without_its_directory() {
    fn is_refused(mut host: impl Host, path: &str) {
        let refused = host.try_lock(path).unwrap_err();
        let gone = refused.is_not_found()
            && matches!(&refused, HostError::Io { operation: "lock", path: of, .. } if of == path);
        assert!(gone, "{refused:?}");
        assert!(host.append(path, b"x").unwrap_err().is_not_found());
    }
    let fixture = Fixture::with_store("sha1");
    let directory = format!("{}/gone", fixture.register());
    let lock = format!("{directory}/lock");
    for (busy, without_locks) in [(0, false), (1, false), (0, true)] {
        let mut machine = Disturbed::new(&fixture.code);
        (machine.busy, machine.without_locks, machine.drains) = (busy, without_locks, true);
        is_refused(&mut machine, &lock);
        let mut machine = watched(real(&fixture.code));
        (machine.without_locks, machine.writes) = (without_locks, Writes::Kept);
        is_refused(&mut machine, &lock);
        let mut machine = fake(FakeHost::new(), Ok(layout()));
        (machine.without_locks, machine.writes) = (without_locks, Writes::Kept);
        is_refused(&mut machine, &lock);
    }
    assert!(!std::fs::exists(directory).unwrap());
}

// REQ-STORE-007: a lock that was given back and is found busy for a moment, as when another test starts a program then. The
// command asks once and waits for nothing, so what a test counts does not depend on the other tests.
#[test]
fn a_command_is_not_told_of_a_lock_that_goes_at_once() {
    let fixture = Fixture::with_store("sha1");
    let lock = format!("{}/lock", fixture.register());
    let mut before = real(&fixture.code);
    take(&mut before, &lock);
    let mut machine = Disturbed::new(&fixture.code);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            before.unlock(&lock).unwrap();
        });
        let ran = run_on(&["repair"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    });
    assert_eq!((machine.locked, machine.pauses), (1, 0));
}
