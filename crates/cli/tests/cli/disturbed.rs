//! The real machine with a clock that a test sets, and with one disturbance if it asks for it.

use std::path::Path;
use std::time::{Duration, Instant};

use register_cli::Machine;
use register_host::{Host, HostError, Layout, Listing, Locked, Metadata, Output, RealHost, Repo};

use crate::real;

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

/// What happens after a file was read, given its path.
type AfterRead = Box<dyn FnMut(&str)>;

pub struct Disturbed {
    host: RealHost,
    /// Nanoseconds since 1970.
    pub now: u64,
    /// The fault, and at which call from 1 on.
    pub fault: Option<(usize, Fault)>,
    pub calls: usize,
    /// Which of the calls gave Git an input.
    pub with_input: Vec<usize>,
    /// Each command of Git.
    pub git: Vec<String>,
    /// How long the commands of Git took together.
    pub in_git: Duration,
    /// How often a lock was asked for.
    pub locked: usize,
    /// How often the lock is still found busy.
    pub busy: usize,
    /// Whether the filesystem has no locks.
    pub without_locks: bool,
    pub pauses: usize,
    /// What another program does before each `fast-import`.
    pub meanwhile: Option<Box<dyn FnMut()>>,
    /// What another program does after a file was read, given its path.
    pub after_read: Option<AfterRead>,
    /// Each file that was read, with its size.
    pub read: Vec<(String, usize)>,
}

impl Disturbed {
    pub fn new(cwd: impl AsRef<Path>) -> Disturbed {
        Disturbed {
            host: real(cwd),
            now: 1_800_000_000_000_000_000,
            fault: None,
            calls: 0,
            with_input: Vec::new(),
            git: Vec::new(),
            in_git: Duration::ZERO,
            locked: 0,
            busy: 0,
            without_locks: false,
            pauses: 0,
            meanwhile: None,
            after_read: None,
            read: Vec::new(),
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

impl Machine for &mut Disturbed {
    fn discover(&mut self) -> Result<Layout, HostError> {
        self.whole(RealHost::discover)
    }

    fn ensure_store(&mut self) -> Result<bool, HostError> {
        panic!("a capture creates no store")
    }

    fn absolute(&self, path: &str) -> Result<String, HostError> {
        Machine::absolute(&self.host, path)
    }

    fn pause(&mut self, _: Duration) {
        self.pauses += 1;
    }
}

impl Host for &mut Disturbed {
    fn git(&mut self, repo: Repo, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        self.git.push(format!("{repo:?}: git {}", args.join(" ")));
        if args.contains(&"fast-import")
            && let Some(meanwhile) = &mut self.meanwhile
        {
            meanwhile();
        }
        if !stdin.is_empty() {
            self.with_input.push(self.calls + 1);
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
            host.git(repo, args, &stdin[..end])
        });
        self.in_git += start.elapsed();
        output
    }

    fn run(&mut self, program: &str, _: &[&str], _: &[u8]) -> Result<Output, HostError> {
        panic!("ran {program}")
    }

    fn spawn_detached(&mut self, args: &[&str]) -> Result<(), HostError> {
        panic!("started {args:?} in the background")
    }

    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        let read = self.whole(|host| host.read_file(path, limit));
        let bytes = read.as_ref().map_or(0, Vec::len);
        self.read.push((path.to_string(), bytes));
        if let Some(after_read) = &mut self.after_read {
            after_read(path);
        }
        read
    }

    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        self.whole(|host| host.write_file_atomic(path, bytes))
    }

    fn create_exclusive(&mut self, path: &str, _: &[u8]) -> Result<bool, HostError> {
        panic!("created {path}")
    }

    fn append(&mut self, path: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("wrote to {path}")
    }

    fn rename(&mut self, from: &str, _: &str) -> Result<(), HostError> {
        panic!("renamed {from}")
    }

    fn remove_file(&mut self, path: &str) -> Result<(), HostError> {
        self.whole(|host| host.remove_file(path))
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), HostError> {
        self.whole(|host| host.remove_dir(path))
    }

    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError> {
        self.whole(|host| host.list_dir(path))
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        self.whole(|host| host.metadata(path))
    }

    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError> {
        self.locked += 1;
        if self.busy > 0 {
            self.busy -= 1;
            return Ok(Locked::Busy);
        }
        if self.without_locks {
            return Ok(Locked::Unsupported);
        }
        self.whole(|host| host.try_lock(path))
    }

    fn unlock(&mut self, path: &str) -> Result<(), HostError> {
        self.whole(|host| host.unlock(path))
    }

    fn env(&self, name: &str) -> Option<String> {
        self.host.env(name)
    }

    fn now(&self) -> u64 {
        self.now
    }
}
