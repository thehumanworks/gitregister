//! What Git and the agents call when something happens (ARCHITECTURE section 5.1). A hook writes a small event, or for the
//! trailer one line into a commit message, and returns.
//!
//! It runs inside somebody's commit, push or session. So it prints nothing and its status is 0, whatever happens. What
//! went wrong is one line in the log, and only in a repository that has a register.

mod agent;
mod git;
mod message;

use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::{self, exit};

use register_core::event::{Body, Event, EventName};
use register_core::ids::Time;
use register_core::marker::{self, Markers};
use register_host::log::{self, Entry, Kind};
use register_host::{HookPlace, HostError, OWN_GIT};

use crate::directories;
use crate::drain;
use crate::machine::Machine;
use crate::parse::{Request, parse};
use crate::place::{StoreState, store_state, there};
use crate::table::{Action, COMMANDS, HELP, HELP_SHORT};

/// How many names are tried for one event file.
const MAX_NAMES: u32 = 16;

/// A call of a hook, right or wrong.
pub struct Call<'a> {
    /// What stands before the word `hook`. Of this only the directories count, also when something in it is wrong.
    request: Request<'static>,
    /// What follows the word `hook`, as it was given. The arguments of Git can look like options.
    arguments: &'a [OsString],
}

/// The call of a hook that the arguments of the program are, if they are one. To ask for its help is none.
pub fn call(arguments: &[OsString]) -> Option<Call<'_>> {
    for end in 1..=arguments.len() {
        let (before, after) = arguments.split_at(end);
        // It is refused because the name of the hook is missing.
        let request = parse(COMMANDS, before).unwrap_or_else(|refused| refused.request);
        let Some(command) = request.command else {
            continue;
        };
        let is_help = |argument: &OsString| argument == HELP.name || argument == HELP_SHORT;
        let asks_for_help = match after {
            [help] | [_, help] => is_help(help),
            _ => false,
        };
        let is_call = command.action == Action::Hook && !request.has(&HELP) && !asks_for_help;
        return is_call.then_some(Call {
            request,
            arguments: after,
        });
    }
    None
}

/// From here on a panic ends this process with status 0 and without a word. That of a drain is a line in the log.
pub fn end_quietly() {
    std::panic::set_hook(Box::new(|_| {
        drain::note_panic();
        exit(0)
    }));
}

/// Does what the hook is for. `open` is that of [`crate::run`].
pub fn run<M: Machine>(call: &Call<'_>, open: impl FnOnce(&[&Path]) -> Result<M, HostError>) {
    let Ok(mut machine) = open(&directories(&call.request)) else {
        return;
    };
    let machine = &mut machine;
    // This Git was started by gitregister, so nobody else did anything (ARCHITECTURE section 5.5).
    if machine.env(OWN_GIT).is_some() {
        return;
    }
    let (name, arguments) = match call.arguments {
        [name, arguments @ ..] => (name.to_str(), arguments),
        [] => (None, &[][..]),
    };
    match name {
        Some("post-commit") => git::post_commit(machine),
        Some("post-rewrite") => git::post_rewrite(machine, arguments),
        Some("pre-push") => git::pre_push(machine, arguments),
        Some("prepare-commit-msg") => message::prepare(machine, arguments),
        Some("agent") => agent::report(machine, arguments),
        _ => wrong_call(machine, "hook"),
    }
}

/// Why a hook did not do its work, as far as the log can say it.
enum Problem {
    Host(HostError),
    Is(Kind),
}

impl From<HostError> for Problem {
    fn from(error: HostError) -> Problem {
        Problem::Host(error)
    }
}

/// Standard input could not be read.
impl From<io::Error> for Problem {
    fn from(_: io::Error) -> Problem {
        Problem::Is(Kind::Io)
    }
}

/// A hook at work in a repository that has a register.
struct Hook<'m, M> {
    machine: &'m mut M,
    /// Its name in the log.
    operation: &'static str,
    place: HookPlace,
    /// Nanoseconds since 1970, one time for all of its events, so that their names keep their order.
    now: u64,
    /// The number of the next name for an event.
    counter: u32,
}

/// Finds the repository of `directory`, or else that of the working directory, and does `work` if capture is on there.
/// `with_head` asks for the commit of `HEAD` with the same run of Git.
fn within<M: Machine>(
    machine: &mut M,
    operation: &'static str,
    directory: Option<&str>,
    with_head: bool,
    work: impl FnOnce(&mut Hook<'_, M>) -> Result<(), Problem>,
) {
    // Without a repository there is no log either.
    if let Ok(place) = machine.discover_for_hook(directory, with_head) {
        work_at(machine, operation, place, work);
    }
}

/// The same in the repository that the machine is in, which `place` says.
fn work_at<M: Machine>(
    machine: &mut M,
    operation: &'static str,
    place: HookPlace,
    work: impl FnOnce(&mut Hook<'_, M>) -> Result<(), Problem>,
) {
    let now = machine.now();
    work_at_time(machine, operation, now, place, work);
}

/// The same with a time that was taken before, for events that belong together.
fn work_at_time<M: Machine>(
    machine: &mut M,
    operation: &'static str,
    now: u64,
    place: HookPlace,
    work: impl FnOnce(&mut Hook<'_, M>) -> Result<(), Problem>,
) {
    let mut hook = Hook {
        machine,
        operation,
        place,
        now,
        counter: 0,
    };
    let done = match hook.is_on() {
        Ok(true) => work(&mut hook),
        Ok(false) => Ok(()),
        Err(problem) => Err(problem),
    };
    match done {
        // Somebody deleted the register meanwhile, and with it went the log.
        Ok(()) | Err(Problem::Host(HostError::NoStore)) => {}
        Err(problem) => hook.log(&problem),
    }
}

/// Notes that a hook was called with arguments that it does not have.
fn wrong_call(machine: &mut impl Machine, operation: &'static str) {
    within(machine, operation, None, false, |_| {
        Err(Problem::Is(Kind::Input))
    });
}

impl<M: Machine> Hook<'_, M> {
    /// Whether the repository has a register, capture is not paused, and what happens here can be recorded.
    fn is_on(&mut self) -> Result<bool, Problem> {
        let layout = &self.place.layout;
        let store = store_state(self.machine, layout)?;
        if layout.is_bare || store == StoreState::Absent {
            return Ok(false);
        }
        let paused = format!("{}/state/paused", layout.register());
        if there(self.machine.metadata(&paused))?.is_some() {
            return Ok(false);
        }
        // Nothing is written through a link, a line in the log neither. `status` and `doctor` name it.
        if self.machine.link_among_own_names(layout)?.is_some() {
            return Ok(false);
        }
        if store == StoreState::Broken {
            return Err(Problem::Is(Kind::NoStore));
        }
        if self.place.has_unsupported_worktree {
            return Err(Problem::Is(Kind::Repository));
        }
        Ok(true)
    }

    /// The time that the events state.
    fn at(&self) -> Result<Time, Problem> {
        Time::new(self.now / 1_000_000_000).ok_or(Problem::Is(Kind::Io))
    }

    /// Puts an event into the queue.
    fn record(&mut self, body: Body) -> Result<(), Problem> {
        self.queue(vec![event_of(body)?])
    }

    /// Puts events into the queue. Each file can become visible on its own. Workspaces that
    /// must be considered together belong in one event (D107).
    fn queue(&mut self, mut waiting: Vec<Event>) -> Result<(), Problem> {
        let events = format!("{}/events", self.place.layout.register());
        for _ in 0..MAX_NAMES {
            let mut files = Vec::new();
            for event in &waiting {
                let name = EventName::new(self.now, process::id(), self.counter);
                let name = name.ok_or(Problem::Is(Kind::TooLarge))?;
                self.counter += 1;
                files.push((format!("{events}/{name}"), event.encode()));
            }
            let mut created = self.machine.create_all_unsynced(&files)?.into_iter();
            waiting.retain(|_| created.next() != Some(true));
            if waiting.is_empty() {
                return Ok(());
            }
        }
        Err(Problem::Host(HostError::Io {
            operation: "find a free name in",
            path: events,
            kind: ErrorKind::AlreadyExists,
            code: None,
        }))
    }

    /// Starts what works on the queue, and does not wait for it.
    fn start_drain(&mut self) -> Result<(), Problem> {
        Ok(self.machine.spawn_detached(&["drain"])?)
    }

    fn log(&mut self, problem: &Problem) {
        let entry = match problem {
            Problem::Host(error) => Entry::of(self.operation, error),
            Problem::Is(kind) => Entry::new(self.operation, *kind),
        };
        // When the log cannot be written either, there is nobody to tell.
        let _ = log::write(self.machine, &self.place.layout, &entry);
    }
}

/// The event with this body, if it is not too large for one.
fn event_of(body: Body) -> Result<Event, Problem> {
    Event::new(body).map_err(|_| Problem::Is(Kind::TooLarge))
}

/// The markers in the environment of the hook.
fn markers(machine: &impl Machine) -> Markers {
    marker::read(|name| machine.env(name))
}
