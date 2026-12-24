//! `drain`: does what the events in the queue ask for (ARCHITECTURE section 5.1).
//!
//! Every decision is in `core::drain` and `core::capture`. This module lists the queue, reads what a round asks for, and
//! writes what it says, in the order in which a drain that is killed loses nothing: the store, the state files, and only
//! then the events. The hooks start it as a command of its own, and a command that is about to read the store will call
//! [`drain`] itself.

mod arena;
mod family;
mod look;
mod places;
mod queue;
mod round;
mod stated;
mod view;

use std::sync::OnceLock;

use register_core::drain::{Carried, Parsed, StateError, Tried};
use register_host::log::{self, Entry, Id, Kind};
use register_host::{Host, HostError, Layout, Locked, Mode, RealHost, Repo};

use crate::config::{self, ConfigError};
use crate::machine::Machine;
use crate::place::{StoreState, store_state, there, wait_for_lock_of_store};
use crate::real_paths::RealPaths;
use crate::worktrees;
use queue::Queue;
use round::{Around, Given};

/// The most bytes of `state/tried` (FORMATS section 6).
const MAX_TRIED: u64 = 1024 * 1024;

/// The operation in the log when the store cannot be packed. What a round says has the names of `core::drain`.
const PACK: &str = "drain-pack";
/// The same for a failure before the first round.
const QUEUE: &str = "drain-queue";
const CAPTURE: &str = "drain-capture";
const WRITE: &str = "drain-write";
/// The same for a mistake in this program.
const DRAIN: &str = "drain";

/// The repository that this process drains, for [`note_panic`].
static AT: OnceLock<Layout> = OnceLock::new();

/// Whether a drain packs the store when it has written to it (DECISIONS D30).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    /// When Git finds that it is time. For a drain that nobody waits for.
    Auto,
    Never,
}

/// What a drain did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Done {
    /// None when nothing was waiting.
    pub rounds: usize,
    /// The most bytes of transcripts, before and after redaction together, that a round held.
    pub most_held: usize,
    /// Whether something was written to the store.
    has_written: bool,
}

/// Why a drain did not begin, or did not come to its end. The events that are left wait for the next one.
#[derive(Debug)]
pub enum Stopped {
    /// Another gitregister command still has the lock.
    Busy,
    /// The register would be reached through the symbolic link at this path.
    Link(String),
    /// What stands in the place of the store is none.
    Broken,
    /// A setting is of no use.
    Config,
    /// The clock says a time that no record can have.
    Clock,
    Host(&'static str, HostError),
}

impl Stopped {
    /// The line of the log about it. None for what is no failure, and where the log cannot be written.
    fn entry(&self) -> Option<Entry> {
        match self {
            Stopped::Busy | Stopped::Link(_) => None,
            Stopped::Broken => Some(Entry::new(QUEUE, Kind::NoStore)),
            Stopped::Config => Some(Entry::new(CAPTURE, Kind::Config)),
            Stopped::Clock => Some(Entry::new(QUEUE, Kind::Limit)),
            Stopped::Host(operation, error) => Some(Entry::of(operation, error)),
        }
    }
}

/// The command `gitregister drain`. It has nobody to tell anything: what went wrong goes to the log.
pub fn run(machine: &mut impl Machine) {
    let Ok(layout) = machine.discover() else {
        return;
    };
    if let Err(stopped) = drain(machine, &layout, Packing::Auto)
        && let Some(entry) = stopped.entry()
    {
        note(machine, &layout, &entry);
    }
}

/// Runs a whole drain: rounds until nothing is left to do.
pub fn drain(
    machine: &mut impl Machine,
    layout: &Layout,
    packing: Packing,
) -> Result<Done, Stopped> {
    let of_queue = |error| Stopped::Host(QUEUE, error);
    if let Some(link) = machine.link_in_register(layout).map_err(of_queue)? {
        return Err(Stopped::Link(link));
    }
    // A repository without a worktree takes no captures, as for `import`.
    if layout.is_bare {
        return Ok(Done::default());
    }
    match store_state(machine, layout).map_err(of_queue)? {
        StoreState::Present => {}
        StoreState::Absent => return Ok(Done::default()),
        StoreState::Broken => return Err(Stopped::Broken),
    }
    let _ = AT.set(layout.clone());
    let mut queue = Queue::new(layout);
    queue.list(machine).map_err(of_queue)?;
    if !queue.has_work() {
        return Ok(Done::default());
    }
    let mut around = around(machine, layout)?;
    let path = layout.lock();
    let of_lock = |error| Stopped::Host(WRITE, error);
    let lock = match wait_for_lock_of_store(machine, layout) {
        // Somebody deleted the register, and nothing is to be there again, a line in the log neither.
        Err(HostError::NoStore) => return Ok(Done::default()),
        lock => lock.map_err(of_lock)?.ok_or(Stopped::Busy)?,
    };
    let done = rounds(machine, &mut around, &mut queue, lock, packing);
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&path);
    done
}

/// What all rounds need to know of the repository.
fn around<'l>(machine: &mut impl Machine, layout: &'l Layout) -> Result<Around<'l>, Stopped> {
    let of_capture = |error| Stopped::Host(CAPTURE, error);
    let config = config::read(machine).map_err(|error| match error {
        ConfigError::Host(error) => of_capture(error),
        ConfigError::Unusable { .. } => Stopped::Config,
    })?;
    let mut paths = RealPaths::default();
    let worktrees = worktrees::all(machine, layout, &config, &mut paths).map_err(of_capture)?;
    Ok(Around {
        layout,
        config,
        worktrees,
        paths,
    })
}

/// The rounds. The lock is held.
fn rounds(
    machine: &mut impl Machine,
    around: &mut Around<'_>,
    queue: &mut Queue,
    lock: Locked,
    packing: Packing,
) -> Result<Done, Stopped> {
    let of_queue = |error| Stopped::Host(QUEUE, error);
    let layout = around.layout;
    let mut done = Done::default();
    let mut tried = tried(machine, layout);
    let mut carried = Carried::default();
    let mut is_packed = packing == Packing::Never;
    queue.list(machine).map_err(of_queue)?;
    loop {
        let paused = machine.metadata(&format!("{}/state/paused", layout.register()));
        let given = Given {
            files: queue.files(),
            carried,
            tried: tried.clone(),
            is_paused: there(paused).map_err(of_queue)?.is_some(),
            lock,
        };
        let (ended, did) = round::run(machine, around, given)?;
        done.rounds += 1;
        done.most_held = done.most_held.max(did.held);
        done.has_written |= did.has_written;

        queue.finish(machine, &ended);
        if let Some(new) = ended.tried {
            if let Some(bytes) = new.encode() {
                let path = format!("{}/state/tried", layout.register());
                if let Err(error) = machine.write_unsynced(&path, &bytes) {
                    note(machine, layout, &Entry::of(WRITE, &error));
                }
            }
            tried = Ok(Parsed::Known(new));
        }
        for line in &ended.log {
            note(machine, layout, &Entry::of_drain(line));
        }
        for session in did.newer_trees {
            let entry = Entry::new(CAPTURE, Kind::Newer).with_id(Id::Session(session));
            note(machine, layout, &entry);
        }
        carried = ended.carried;

        // A hook that finds the lock busy leaves its event to whoever has it, so the queue is looked at once more.
        if queue.list(machine).map_err(of_queue)? || ended.more {
            continue;
        }
        if !is_packed && done.has_written {
            is_packed = true;
            pack(machine, layout);
            if queue.list(machine).map_err(of_queue)? {
                continue;
            }
        }
        return Ok(done);
    }
}

/// What `state/tried` says.
fn tried(machine: &mut impl Machine, layout: &Layout) -> Result<Parsed<Tried>, StateError> {
    let path = format!("{}/state/tried", layout.register());
    match machine.read_file(&path, MAX_TRIED) {
        Ok(bytes) => Tried::parse(&bytes),
        Err(error) if error.is_not_found() => Ok(Parsed::Known(Tried::new())),
        // More than the file may have is damage.
        Err(HostError::FileTooLarge { .. }) => Tried::parse(b""),
        // What it says is not known, so nothing is counted and it is not written over.
        Err(_) => Ok(Parsed::Newer),
    }
}

/// Lets Git pack the store when there is enough to pack, with its own thresholds, and in the foreground, because the lock
/// is only held until this program ends.
fn pack(machine: &mut impl Machine, layout: &Layout) {
    let args = [
        "-c",
        "gc.auto=6700",
        "-c",
        "gc.autoPackLimit=50",
        "-c",
        "gc.autoDetach=false",
        "-c",
        "gc.pruneExpire=2.weeks.ago",
        "gc",
        "--auto",
        "--quiet",
    ];
    let failure = match machine.git(Repo::Store, &args, b"") {
        Ok(output) if output.status == 0 => return,
        Ok(output) => {
            let entry = Entry::new(PACK, Kind::ProgramFailed);
            match u64::try_from(output.status) {
                Ok(status) => entry.with_number("status", status),
                Err(_) => entry,
            }
        }
        Err(error) => Entry::of(PACK, &error),
    };
    note(machine, layout, &failure);
}

/// Writes a line in the log about a panic, when this process was at work on a queue. It says nothing of the panic, whose
/// message can hold what was read.
pub fn note_panic() {
    if let Some(layout) = AT.get()
        && let Ok(mut host) = RealHost::from_process(Mode::Background)
    {
        note(&mut host, layout, &Entry::new(DRAIN, Kind::Panic));
    }
}

/// Writes a line in the log. When that fails too, there is no place left to say so.
fn note(machine: &mut impl Host, layout: &Layout, entry: &Entry) {
    let _ = log::write(machine, layout, entry);
}
