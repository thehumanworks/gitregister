//! `drain`: does what the events in the queue ask for (ARCHITECTURE section 5.1).
//!
//! Every decision is in `core::drain`, `core::capture` and `core::link`. This module lists the queue, reads what a round
//! asks for, and writes what it says, in the order in which a drain that is killed loses nothing: the store, what the
//! sessions said, `tried`, what is known of the transcripts, and only then the events. The hooks start it as a command of its own, and a command that is about to read the
//! store calls [`before_reading`].

mod above;
pub(crate) mod announce;
mod arena;
mod family;
mod files;
pub(crate) mod folders;
mod history;
mod look;
mod news;
mod pieces;
pub(crate) mod places;
mod queue;
pub(crate) mod reflog;
mod round;
mod scan_asked;
pub(crate) mod scan_captures;
pub(crate) mod scan_commits;
mod search;
mod standing;
mod stated;
mod view;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use register_core::drain::{Carried, Fault, Packed, Parsed, StateError, Tried};
use register_core::ids::{CommitId, Time};
use register_host::log::{self, Entry, Kind};
use register_host::{Host, HostError, Layout, Locked, Mode, RealHost, StoreError};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use crate::config::{self, ConfigError};
use crate::machine::Machine;
use crate::place::{
    StoreState, is_waited_for, open, store_state, there, wait_for_lock_of_store, wait_for_turn,
};
use crate::real_paths::RealPaths;
use crate::{advice, worktrees};
pub use announce::{announced, directory as announcements, running};
pub(crate) use look::is_only_begun;
use news::news;
use queue::{Found, Queue};
pub(crate) use round::Around;
use round::Given;
pub use round::MAX_SESSION_STATE;
pub(crate) use standing::git_directory;
use standing::{is_busy, wait_for_ends};

/// The most bytes of `state/tried` (FORMATS section 6).
const MAX_TRIED: u64 = 1024 * 1024;

/// The operation in the log when the store cannot be packed. What a round says has the names of `core::drain`.
const PACK: &str = "drain-pack";
/// The same for a failure before the first round.
const QUEUE: &str = "drain-queue";
const CAPTURE: &str = "drain-capture";
const LINK: &str = "drain-link";
const WRITE: &str = "drain-write";
/// The same for a mistake in this program.
const DRAIN: &str = "drain";

/// The repository that this process drains, for [`note_panic`].
static AT: OnceLock<Layout> = OnceLock::new();

/// What a drain is for (ARCHITECTURE section 5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The queue itself: the command `drain`, which the hooks start and nobody waits for. It does whatever comes until
    /// nothing is left, packs the store when Git finds that it is time (DECISIONS D30), and gives the lock back when
    /// another command waits for it.
    Queue,
    /// The answer of another command. It does what the queue has at its first look, leaves alone what comes later, and never
    /// packs.
    Answer,
}

/// What a drain did, or its last turn if it gave way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Done {
    /// None when nothing was waiting.
    pub rounds: usize,
    /// The most bytes of transcripts, before and after redaction together, that a round held.
    pub most_held: usize,
    /// Whether something was written to the store.
    has_written: bool,
    /// Whether an event waits because of a failure, so that the store lacks what it says. One that waits on purpose, as for
    /// the end of a pause or for a transcript, does not count.
    pub is_unread: bool,
    /// Whether it gave the lock back to another command, with events left.
    gave_way: bool,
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
    /// The ledger is of a newer format, so nothing can be added to it. No event was tried.
    Newer,
    /// Git could not say which format the ledger has. No event was tried either.
    Format,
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
            Stopped::Newer => Some(Entry::new(QUEUE, Kind::Newer)),
            Stopped::Format => Some(Entry::new(QUEUE, Kind::Format)),
            Stopped::Host(operation, error) => Some(Entry::of(operation, error)),
        }
    }
}

impl Stopped {
    /// The words for a person whose command needs what a drain needs.
    pub(crate) fn words(&self, layout: &Layout, program: &str) -> String {
        match self {
            Stopped::Busy => "another gitregister command is running; try again.".to_string(),
            Stopped::Link(link) => advice::of_link(link),
            Stopped::Broken => advice::of_broken_store(layout, program),
            Stopped::Config => {
                "a setting of gitregister cannot be used. Run 'git config --show-origin --get-regexp ^register' to see where it is set.".to_string()
            }
            Stopped::Clock => {
                "the clock of this machine is wrong, and a record needs the time. Set it right.".to_string()
            }
            Stopped::Newer => {
                "a newer gitregister wrote the register, and this one cannot add to it. Update gitregister, then run the command again.".to_string()
            }
            Stopped::Format => {
                format!("which version wrote the register cannot be told. Run '{program} doctor' to check the register.")
            }
            Stopped::Host(_, error) => advice::of_host(error, program),
        }
    }
}

/// The command `gitregister drain`. It has nobody to tell anything: what went wrong goes to the log.
pub fn run(machine: &mut impl Machine) {
    let Ok(layout) = machine.discover() else {
        return;
    };
    if let Err(stopped) = drain(machine, &layout, Purpose::Queue)
        && let Some(entry) = stopped.entry()
    {
        note(machine, &layout, &entry);
    }
}

/// Drains for a command that is about to read the store, which waits for it. False when events may wait of which the store
/// does not know, because the drain did not come to its end.
pub fn before_reading(machine: &mut impl Machine) -> bool {
    let layout = match machine.discover() {
        Ok(layout) => layout,
        // Another try can do better, and then the command answers.
        Err(HostError::Killed { .. } | HostError::Io { .. } | HostError::GitFailed { .. }) => {
            return false;
        }
        // The command says itself why there is no repository for it.
        Err(_) => return true,
    };
    match drain(machine, &layout, Purpose::Answer) {
        Ok(done) => !done.is_unread,
        // The command says this itself too.
        Err(Stopped::Link(_) | Stopped::Broken) => true,
        Err(stopped) => {
            if let Some(entry) = stopped.entry() {
                note(machine, &layout, &entry);
            }
            false
        }
    }
}

/// Runs a whole drain: rounds until nothing is left to do. One that gave way begins again as soon as it gets the lock, in
/// the time that every wait for it has, because no other drain may come for what it left. It is still one drain, so what
/// failed in one turn is not tried again in the next.
pub fn drain(
    machine: &mut impl Machine,
    layout: &Layout,
    purpose: Purpose,
) -> Result<Done, Stopped> {
    let mut before = Before::default();
    loop {
        let done = turn(machine, layout, purpose, &mut before)?;
        if !done.gave_way {
            return Ok(done);
        }
    }
}

/// What the turns of a drain say to the next one.
#[derive(Default)]
struct Before<'l> {
    /// What failed, and what else the drain has done with.
    carried: Carried,
    /// What it knew of the repository.
    around: Option<Around<'l>>,
}

/// What a drain does while it has the lock once. `before` is what the turns before this one said, and then this one too.
fn turn<'l>(
    machine: &mut impl Machine,
    layout: &'l Layout,
    purpose: Purpose,
    before: &mut Before<'l>,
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
    let mut queue = match purpose {
        Purpose::Queue => Queue::new(layout),
        Purpose::Answer => Queue::of_first_look(layout),
    };
    // All that this asks is the file system, because a command that reads the store asks it every time.
    let listed = queue.list(machine, &Tried::new(), &Carried::default());
    listed.map_err(of_queue)?;
    if purpose == Purpose::Queue {
        // Nobody waits for this drain.
        let now = machine.now() / 1_000_000_000;
        wait_for_ends(machine, layout, &queue.just_rebased(now));
    }
    if queue.is_empty() || !has_work(machine, layout, &queue).map_err(of_queue)? {
        return Ok(Done::default());
    }
    let mut around = around(machine, layout)?;
    let path = layout.lock();
    let of_lock = |error| Stopped::Host(WRITE, error);
    let lock = match purpose {
        Purpose::Queue => wait_for_turn(machine, layout),
        Purpose::Answer => wait_for_lock_of_store(machine, layout),
    };
    let lock = match lock {
        // Somebody deleted the register, and nothing is to be there again, a line in the log neither.
        Err(HostError::NoStore) => return Ok(Done::default()),
        lock => lock.map_err(of_lock)?.ok_or(Stopped::Busy)?,
    };
    if lock == Locked::Unsupported {
        // Nobody else can be kept away, so a drain that seems to run already is left alone.
        let announced = announce::announce(machine, layout).map_err(of_lock)?;
        let announced = announced.ok_or(Stopped::Busy)?;
        let done = rounds(
            machine,
            &mut around,
            &mut queue,
            lock,
            purpose,
            before,
            Some(&announced),
        );
        before.around = Some(around);
        // After an hour it counts for nothing, if this fails.
        announce::end(machine, &announced).map_err(of_lock)?;
        return done;
    }
    let done = rounds(
        machine,
        &mut around,
        &mut queue,
        lock,
        purpose,
        before,
        None,
    );
    before.around = Some(around);
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&path);
    done
}

/// What `state/tried` says, or nothing: then no commit counts as decided.
fn known(tried: Result<Parsed<Tried>, StateError>) -> Tried {
    match tried {
        Ok(Parsed::Known(tried)) => tried,
        Ok(Parsed::Newer) | Err(_) => Tried::new(),
    }
}

/// Whether a round can do something for one of the events now.
fn has_work(machine: &mut impl Machine, layout: &Layout, queue: &Queue) -> Result<bool, HostError> {
    let tried = known(tried(machine, layout));
    let is_paused = is_paused(machine, layout)?;
    // We don't know if this filesystem has locks until we try. This check can only cause a round,
    // which checks for itself before taking the decision.
    let news = news(machine, layout, queue, Some(&tried), is_paused)?;
    let now = Time::new(machine.now() / 1_000_000_000);
    // Of a worktree that cannot be looked at, a round says so.
    let is_busy = |worktree: &str| is_busy(machine, layout, worktree).unwrap_or(false);
    Ok(queue.has_work(&tried, is_paused, now, &news, is_busy))
}

/// Whether capture is paused now.
pub(crate) fn is_paused(machine: &mut impl Machine, layout: &Layout) -> Result<bool, HostError> {
    let paused = machine.metadata(&format!("{}/state/paused", layout.register()));
    Ok(there(paused)?.is_some())
}

/// The commit of the ledger, of which a round has to know the format before it tries an event.
fn ledger_head(
    machine: &mut impl Machine,
    layout: &Layout,
) -> Result<Result<Option<CommitId>, Fault>, Stopped> {
    let mut store = open(machine, layout);
    let head = store.ledger_head();
    if let Ok(Some(head)) = &head {
        // Not to know it is no reason to count a try of an event, and after three to set it aside.
        match store.is_ledger_newer(head) {
            Ok(true) => return Err(Stopped::Newer),
            Err(_) => return Err(Stopped::Format),
            Ok(false) => {}
        }
    }
    // A failure is one of the events that need the ledger.
    Ok(head.map_err(|_| Fault::Git))
}

/// What all rounds need to know of the repository.
pub(crate) fn around<'l>(
    machine: &mut impl Machine,
    layout: &'l Layout,
) -> Result<Around<'l>, Stopped> {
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
        known: BTreeMap::new(),
        damaged: BTreeSet::new(),
        made: None,
    })
}

/// When the store was made: Git writes this file then and never again. The register can be deleted and made again while a
/// drain gives way.
fn made(machine: &mut impl Machine, layout: &Layout) -> Option<u64> {
    let head = machine.metadata(&format!("{}/HEAD", layout.store()));
    head.ok().map(|head| head.modified)
}

/// The rounds. The lock is held. `before` is what the turns before this one said, and then what this one does.
fn rounds(
    machine: &mut impl Machine,
    around: &mut Around<'_>,
    queue: &mut Queue,
    lock: Locked,
    purpose: Purpose,
    before: &mut Before<'_>,
    announced: Option<&str>,
) -> Result<Done, Stopped> {
    let of_queue = |error| Stopped::Host(QUEUE, error);
    let layout = around.layout;
    let mut done = Done::default();
    let mut tried = tried(machine, layout);
    let mut is_packed = false;
    around.made = made(machine, layout);
    let is_of_another = |earlier: &Around<'_>| earlier.made != around.made;
    if before.around.as_ref().is_some_and(is_of_another) {
        // Nothing that was done is there any more, and the queue is another one. So this drain begins.
        *before = Before::default();
    }
    look(machine, layout, queue, &tried, &before.carried)?;
    if let Some(earlier) = before.around.take() {
        around.go_on_from(earlier);
    }
    let carried = &before.carried;
    let mut carried = carried.for_next_turn(|event| queue.has(event));
    loop {
        let is_paused = is_paused(machine, layout).map_err(of_queue)?;
        let watches = match (lock, &tried) {
            (Locked::Held, Ok(Parsed::Known(tried))) => Some(tried),
            _ => None,
        };
        let news = news(machine, layout, queue, watches, is_paused).map_err(of_queue)?;
        let (files, others, replaced) = queue.give();
        let given = Given {
            files,
            others,
            replaced,
            news: news.sessions,
            changed_files: news.changed,
            carried,
            tried: tried.clone(),
            is_paused,
            head: ledger_head(machine, layout)?,
            lock,
        };
        let (ended, did) = round::run(machine, around, given, queue, announced)?;
        done.rounds += 1;
        done.most_held = done.most_held.max(did.held);
        done.has_written |= did.has_written;
        done.is_unread |= ended.is_unread;

        // An event can have been the news for a commit that `tried` calls decided. Until the file says otherwise the event
        // stays, and the next drain does all of it again.
        if let Some(new) = &ended.tried {
            if let Some(bytes) = new.encode() {
                let path = format!("{}/state/tried", layout.register());
                let written = replace(machine, announced, &path, &bytes);
                written.map_err(|error| Stopped::Host(WRITE, error))?;
            }
            tried = Ok(Parsed::Known(new.clone()));
        }
        for (path, bytes) in &did.cache {
            // Without one of them the transcript is read once more.
            if let Err(error) = replace(machine, announced, path, bytes)
                && announced.is_some()
                && error.is_not_found()
            {
                return Err(Stopped::Host(WRITE, error));
            }
        }
        queue.finish(machine, &ended);
        if did.damaged > 0 {
            let damaged = did.damaged as u64;
            let entry = Entry::new(LINK, Kind::Damaged).with_number("sessions", damaged);
            note(machine, layout, &entry);
        }
        for line in &ended.log {
            note(machine, layout, &Entry::of_drain(line));
        }
        carried = ended.carried;
        // Another round could go the same way, whatever has come. What came has a drain of its own, or waits with the rest.
        if ended.is_stalled {
            return Ok(done);
        }

        // What came during the round: a hook started a drain for it, which waits for the lock and gives up after a while.
        let found = look(machine, layout, queue, &tried, &carried)?;
        if purpose == Purpose::Answer {
            if found.has_more(ended.more) {
                continue;
            }
            // The drain of a hook does what came later if it still waits, and otherwise the next one that comes.
            done.is_unread |= found.is_later || ended.more;
            return Ok(done);
        }
        let goes_on = found.is_new || ended.more;
        // Packing takes its time too, and the next drain that writes can do it.
        if is_waited_for(machine, layout) {
            done.gave_way = goes_on;
            before.carried = carried.for_next_turn(|_| true);
            return Ok(done);
        }
        if goes_on {
            continue;
        }
        if !is_packed && done.has_written {
            is_packed = true;
            pack(machine, layout, lock, announced)?;
            if look(machine, layout, queue, &tried, &carried)?.is_new {
                continue;
            }
        }
        return Ok(done);
    }
}

/// D85. With no lock, only a rename from the announcement can replace state. After a takeover
/// that rename must fail, including when a new drain has already left again.
fn replace(
    host: &mut impl Host,
    announced: Option<&str>,
    path: &str,
    bytes: &[u8],
) -> Result<(), HostError> {
    match announced {
        Some(directory) => host.write_from(directory, path, bytes),
        None => host.write_unsynced(path, bytes),
    }
}

/// Looks at the queue for the next round.
fn look(
    machine: &mut impl Machine,
    layout: &Layout,
    queue: &mut Queue,
    tried: &Result<Parsed<Tried>, StateError>,
    carried: &Carried,
) -> Result<Found, Stopped> {
    let found = queue.list(machine, &known(tried.clone()), carried);
    let found = found.map_err(|error| Stopped::Host(QUEUE, error))?;
    let moved = queue.set_unnamed_aside(machine);
    if moved > 0 {
        let entry = Entry::new(QUEUE, Kind::Damaged).with_number("events", moved as u64);
        note(machine, layout, &entry);
    }
    Ok(found)
}

/// What `state/tried` says.
pub fn tried(machine: &mut impl Machine, layout: &Layout) -> Result<Parsed<Tried>, StateError> {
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

/// Tells the commits that wait that something was captured which is news for them (ARCHITECTURE section 5.1). Whoever stores a
/// snapshot that `state/captured/` does not name calls this first, with the lock held: `captured/` says afterwards that the
/// session is known, and then no drain finds news any more. A file that cannot be read or is of a newer version stays as it is.
/// `write` is how the command writes its state files.
pub fn tell_commits<M: Machine>(
    machine: &mut M,
    layout: &Layout,
    write: impl FnOnce(&mut M, &str, &[u8]) -> Result<(), HostError>,
) -> Result<(), HostError> {
    let Ok(Parsed::Known(tried)) = tried(machine, layout) else {
        return Ok(());
    };
    match tried.with_news().and_then(|told| told.encode()) {
        Some(bytes) => {
            let path = format!("{}/state/tried", layout.register());
            write(machine, &path, &bytes)
        }
        None => Ok(()),
    }
}

/// The one state file that a newer version does not keep us from replacing (D102).
pub(crate) fn packed(host: &mut impl Host, layout: &Layout) -> Packed {
    let path = format!("{}/state/packed", layout.register());
    let read = host.read_file(&path, MAX_CANONICAL_BYTES as u64);
    match read.ok().and_then(|bytes| Packed::parse(&bytes).ok()) {
        Some(Parsed::Known(last)) => last,
        Some(Parsed::Newer) | None => Packed::default(),
    }
}

/// A failed packing costs one line in the log, and no event has to be tried again.
fn pack(
    machine: &mut impl Host,
    layout: &Layout,
    lock: Locked,
    announced: Option<&str>,
) -> Result<(), Stopped> {
    let Some(now) = weigh(machine, layout) else {
        return Ok(());
    };
    let last = packed(machine, layout);
    let due = now.is_due(last);
    if !due && !now.is_lighter_than(last) {
        return Ok(());
    }
    // If the packing is killed, the next drain need not do it all again.
    if !record(machine, layout, announced, now)? || !due {
        return Ok(());
    }
    if let Err(error) = pack_store(machine, layout, lock) {
        failed_to_pack(machine, layout, &error);
    }
    // Even a packing that failed can have made the store heavier or lighter.
    if let Some(after) = weigh(machine, layout) {
        record(machine, layout, announced, after)?;
    }
    Ok(())
}

fn pack_store(machine: &mut impl Host, layout: &Layout, lock: Locked) -> Result<(), StoreError> {
    let mut store = open(machine, layout);
    store.prepare_to_pack(lock)?;
    if lock == Locked::Held {
        store.remove_no_objects()?;
    }
    store.pack(lock)?;
    Ok(())
}

fn weigh(machine: &mut impl Host, layout: &Layout) -> Option<Packed> {
    match open(machine, layout).weight() {
        Ok(now) => Some(now),
        Err(error) => {
            failed_to_pack(machine, layout, &error);
            None
        }
    }
}

fn failed_to_pack(machine: &mut impl Host, layout: &Layout, error: &StoreError) {
    let entry = match error {
        StoreError::Host(error) => Entry::of(PACK, error),
        _ => Entry::new(PACK, Kind::Damaged),
    };
    note(machine, layout, &entry);
}

/// Whether the note was written. As for `tried`, a drain whose announcement is
/// no longer there must give way at once (D85).
fn record(
    machine: &mut impl Host,
    layout: &Layout,
    announced: Option<&str>,
    weight: Packed,
) -> Result<bool, Stopped> {
    let path = format!("{}/state/packed", layout.register());
    let entry = match weight.encode() {
        Some(bytes) => match replace(machine, announced, &path, &bytes) {
            Ok(()) => return Ok(true),
            Err(error) if announced.is_some() && error.is_not_found() => {
                return Err(Stopped::Host(PACK, error));
            }
            Err(error) => Entry::of(PACK, &error),
        },
        None => Entry::new(PACK, Kind::Limit),
    };
    note(machine, layout, &entry);
    Ok(false)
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
