//! The machine as a command sees it.

use std::io::{Read, Write, stderr, stdin};
use std::time::Duration;

use register_core::event::ProcessId;
use register_host::{HookPlace, Host, HostError, Layout, RealHost, Waits, processes, random_bytes};

use crate::place::say_wait;

/// A host that can also find the repository and create the store. The real host has these two beside the trait `Host`;
/// a test with a host in memory gives the answers itself.
pub trait Machine: Host + Sized {
    /// The repository that the command was started in.
    fn discover(&mut self) -> Result<Layout, HostError>;
    /// The same for a hook, with one run of Git: the repository that `directory` is in, if one is given, and with
    /// `with_head` also the commit of `HEAD`.
    fn discover_for_hook(
        &mut self,
        directory: Option<&str>,
        with_head: bool,
    ) -> Result<HookPlace, HostError>;
    /// Goes back to where [`Machine::discover_for_hook`] was for this absolute path, without a run of Git. False when that
    /// found no repository there.
    fn return_to(&mut self, directory: &str) -> bool;
    /// Creates the store unless it is there. True when this call created it.
    fn ensure_store(&mut self) -> Result<bool, HostError>;
    /// Removes the register with everything in it. The caller has the lock of the store.
    fn remove_register(&mut self) -> Result<(), HostError>;
    /// Whether the repository has no register now. None when nobody can tell.
    fn has_no_register(&mut self) -> Option<bool> {
        let layout = self.discover().ok()?;
        self.has_no_store(&layout).ok()
    }
    /// Where the program is that this process runs, unless the path is not UTF-8.
    fn own_path(&self) -> Option<String>;
    /// Does nothing for a while.
    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
    /// Bytes from the random source of the system, for a key.
    fn random_bytes(&mut self) -> Result<[u8; 16], HostError> {
        random_bytes()
    }
    /// What the program is given on its standard input. It is not read before somebody reads from this.
    fn input(&mut self) -> Box<dyn Read> {
        Box::new(stdin())
    }
    /// Standard error, for what a person has to know before the command ends: what it waits for.
    fn messages(&mut self) -> Box<dyn Write> {
        Box::new(stderr())
    }
    /// How long the command has waited for others. None when no person typed it, so that nobody is told.
    fn waits(&mut self) -> Option<&mut Waits> {
        None
    }
    /// Whether nobody is asked or told anything from now on, because nobody waits for what the command does.
    fn ask_nobody(&mut self, _is_so: bool) {}
    /// Whether ssh is told to ask nothing then. The caller has seen that the configuration names no command for it.
    fn keep_ssh_quiet(&mut self, _is_so: bool) {}
    /// The Git that pushes, for its hook `pre-push`. None when it cannot be found.
    fn pushing_git(&mut self) -> Option<ProcessId> {
        None
    }
    /// Whether a process still runs. None when nobody can tell.
    fn is_running(&mut self, _id: ProcessId) -> Option<bool> {
        None
    }
}

impl Machine for RealHost {
    fn discover(&mut self) -> Result<Layout, HostError> {
        RealHost::discover(self)
    }

    fn discover_for_hook(
        &mut self,
        directory: Option<&str>,
        with_head: bool,
    ) -> Result<HookPlace, HostError> {
        RealHost::discover_for_hook(self, directory, with_head)
    }

    fn return_to(&mut self, directory: &str) -> bool {
        RealHost::return_to(self, directory)
    }

    fn ensure_store(&mut self) -> Result<bool, HostError> {
        let mut said = self.messages();
        self.ensure_store_for_a_person(&mut || say_wait(&mut said))
    }

    fn remove_register(&mut self) -> Result<(), HostError> {
        let mut said = self.messages();
        self.remove_register_for_a_person(&mut || say_wait(&mut said))
    }

    fn own_path(&self) -> Option<String> {
        RealHost::own_path(self)
    }

    fn waits(&mut self) -> Option<&mut Waits> {
        RealHost::waits(self)
    }

    fn ask_nobody(&mut self, is_so: bool) {
        RealHost::ask_nobody(self, is_so);
    }

    fn keep_ssh_quiet(&mut self, is_so: bool) {
        RealHost::keep_ssh_quiet(self, is_so);
    }

    fn pushing_git(&mut self) -> Option<ProcessId> {
        processes::pushing_git(self, std::process::id())
    }

    fn is_running(&mut self, id: ProcessId) -> Option<bool> {
        processes::is_running(self, id)
    }
}
