//! The state of the store and of the small files beside it, as far as looking at them tells.

use std::io::Write;
use std::time::Duration;

use register_host::{EntryKind, Host, HostError, Layout, Limits, Listing, Locked, Store, Waits};

use crate::advice;
use crate::machine::Machine;
use crate::output::Answer;

/// How often the lock is asked for, and how long to wait between two times: ten seconds in all.
const LOCK_TRIES: usize = 200;
const LOCK_PAUSE: Duration = Duration::from_millis(50);

/// Who waits for the lock of the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waiting {
    /// A command that somebody waits for: every one but `drain`. It gives the drains a sign as soon as it finds the lock
    /// busy, and after a second it tells the person who typed it.
    Command,
    /// The command `drain`, which the hooks start. It lets the others go first, and gives no sign that it waits: otherwise
    /// drains would make each other give way after every round. There is no person whom it could tell.
    Drain,
}

/// Whether there is a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreState {
    Absent,
    /// Something has that name, and is no directory with a repository in it.
    Broken,
    Present,
}

/// Finds the repository of a command that uses the register, and stops the command when the register would be reached
/// through a symbolic link (ARCHITECTURE section 7.2). The error says what to do.
pub fn enter(machine: &mut impl Machine, program: &str) -> Result<Layout, String> {
    let of_host = |error| advice::of_host(&error, program);
    let layout = machine.discover().map_err(of_host)?;
    match machine.link_in_register(&layout).map_err(of_host)? {
        None => Ok(layout),
        Some(link) => Err(advice::of_link(&link)),
    }
}

/// The same for a command that reads what is recorded, and so needs a store.
pub fn enter_store(machine: &mut impl Machine, program: &str) -> Result<Layout, String> {
    let layout = enter(machine, program)?;
    let of_host = |error| advice::of_host(&error, program);
    match store_state(machine, &layout).map_err(of_host)? {
        StoreState::Present => Ok(layout),
        StoreState::Absent => Err(of_host(HostError::NoStore)),
        StoreState::Broken => Err(advice::of_broken_store(&layout, program)),
    }
}

/// Looks whether the store is there, by the rule that the host has for it.
pub fn store_state(host: &mut impl Host, layout: &Layout) -> Result<StoreState, HostError> {
    let store = layout.store();
    let Some(found) = there(host.metadata(&store))? else {
        return Ok(StoreState::Absent);
    };
    if found.kind != EntryKind::Dir {
        return Ok(StoreState::Broken);
    }
    let head = there(host.metadata(&format!("{store}/HEAD")))?;
    Ok(match head.map(|head| head.kind) {
        Some(EntryKind::File) => StoreState::Present,
        _ => StoreState::Broken,
    })
}

/// The words for it when the place of the store has pieces of a deleted register, which the Git of a drain made again. They
/// can be of records, so whoever creates a store leaves them (ARCHITECTURE section 5.9).
pub fn in_the_way(machine: &mut impl Machine, layout: &Layout, program: &str) -> Option<String> {
    let store = layout.store();
    let mut has_pieces = false;
    let seen = machine.visit_dir(&store, &mut |_, _| {
        has_pieces = true;
        false
    });
    let is_so = seen.is_ok() && has_pieces && machine.has_no_store(layout) == Ok(true);
    is_so.then(|| format!(
        "what is left of a deleted register is in the way, in {store:?}, so nothing was changed. '{program} uninstall --delete-data' removes it; then run '{program} init' again."
    ))
}

/// The store with room for every transcript that Git can hand over. The limit of the user is for new ones: an old one
/// that is over it has to be read and not taken for damage.
pub fn open<'h, H: Host>(host: &'h mut H, layout: &Layout) -> Store<'h, H> {
    let limits = Limits {
        transcript_bytes: u64::MAX,
        ..Limits::default()
    };
    Store::new(host, layout, limits)
}

/// Runs a command that uses the register. When there was one and somebody has deleted it by the end, that is all there is to
/// say, whatever the command found or did: what a step of it says of a register that goes is chance (ARCHITECTURE section
/// 5.9).
pub fn with_register<M: Machine>(
    machine: &mut M,
    program: &str,
    command: impl FnOnce(&mut M) -> Answer,
) -> Answer {
    let was_there = no_register(machine, program).is_none();
    let answer = command(machine);
    let problem = no_register(machine, program).filter(|_| was_there);
    problem.map_or(answer, Answer::failed)
}

/// The words for a person when the repository has no register. None when it has one, and when nobody can tell.
pub fn no_register(machine: &mut impl Machine, program: &str) -> Option<String> {
    let has_none = machine.has_no_register();
    (has_none == Some(true)).then(|| advice::of_host(&HostError::NoStore, program))
}

/// Stops a command whose register went, with the words of [`no_register`].
pub fn still_there(machine: &mut impl Machine, program: &str) -> Result<(), String> {
    no_register(machine, program).map_or(Ok(()), Err)
}

/// Takes the lock of the store, or gives up after a while with words for a person.
pub fn take_lock(
    machine: &mut impl Machine,
    layout: &Layout,
    program: &str,
) -> Result<Locked, String> {
    match wait_for_lock_of_store(machine, layout) {
        Ok(Some(lock)) => Ok(lock),
        Ok(None) => Err("another gitregister command is running; try again.".to_string()),
        Err(error) => Err(advice::of_host(&error, program)),
    }
}

/// The answer of a lock in a register that may have no store, or none when somebody else still has it after a while.
pub fn wait_for_lock(machine: &mut impl Machine, path: &str) -> Result<Option<Locked>, HostError> {
    let sign = format!("{path}{WAIT}");
    wait_while(machine, path, &sign, Waiting::Command, |_| Ok(()))
}

/// The same for whoever needs a store. Asking for a lock creates its file, so it asks only while there is a store. The error
/// is [`HostError::NoStore`] when there is none.
pub fn wait_for_lock_of_store<M: Machine>(
    machine: &mut M,
    layout: &Layout,
) -> Result<Option<Locked>, HostError> {
    wait_for_store(machine, layout, Waiting::Command)
}

/// The same for the command `drain`: while another command waits, it does not ask before the last time.
pub fn wait_for_turn<M: Machine>(
    machine: &mut M,
    layout: &Layout,
) -> Result<Option<Locked>, HostError> {
    wait_for_store(machine, layout, Waiting::Drain)
}

/// Whether another command than `drain` waits for the lock of the store (ARCHITECTURE section 5.1). It creates nothing and follows
/// no link. Where nobody can tell, nobody waits. The question of another drain can look like a command for an instant.
pub fn is_waited_for(host: &mut impl Host, layout: &Layout) -> bool {
    is_signed(host, &sign(layout))
}

/// What is added to the path of a lock for the file that says that somebody waits for it.
const WAIT: &str = ".wait";

/// The empty file on which such a command has a lock of the system as long as it waits for the lock of the store. So
/// nothing is left of the sign when the command is killed. The file stays.
fn sign(layout: &Layout) -> String {
    format!("{}{WAIT}", layout.lock())
}

fn is_signed(host: &mut impl Host, sign: &str) -> bool {
    host.probe_lock(sign) == Ok(Some(Locked::Busy))
}

/// Says that a command waits. False when that did not work now, as when another one says it, or a drain asks at this moment.
fn give_sign(host: &mut impl Host, sign: &str) -> bool {
    // A link there would lead the lock elsewhere.
    let is_ours = match host.metadata(sign) {
        Ok(found) => found.kind == EntryKind::File,
        Err(error) => error.is_not_found(),
    };
    is_ours && host.try_lock(sign) == Ok(Locked::Held)
}

fn wait_for_store<M: Machine>(
    machine: &mut M,
    layout: &Layout,
    waiting: Waiting,
) -> Result<Option<Locked>, HostError> {
    let is_there = |machine: &mut M| match machine.has_no_store(layout)? {
        true => Err(HostError::NoStore),
        false => Ok(()),
    };
    let locked = match wait_while(machine, &layout.lock(), &sign(layout), waiting, is_there) {
        // The directory of the file went after the look.
        Err(error) if error.is_not_found() => return Err(HostError::NoStore),
        locked => locked?,
    };
    // The deletion takes the store first and the lock file later, so a lock on a new file is seen here.
    if let Err(error) = is_there(machine) {
        let _ = machine.unlock(&layout.lock());
        return Err(error);
    }
    Ok(locked)
}

/// Asks for a lock as often as `may_ask` lets it. The file `sign` says to others that somebody waits.
fn wait_while<M: Machine>(
    machine: &mut M,
    path: &str,
    sign: &str,
    waiting: Waiting,
    may_ask: impl FnMut(&mut M) -> Result<(), HostError>,
) -> Result<Option<Locked>, HostError> {
    let mut has_signed = false;
    let locked = ask(machine, path, sign, waiting, may_ask, &mut has_signed);
    if has_signed {
        // The system takes it away when this program ends, if this fails.
        let _ = machine.unlock(sign);
    }
    locked
}

fn ask<M: Machine>(
    machine: &mut M,
    path: &str,
    sign: &str,
    waiting: Waiting,
    mut may_ask: impl FnMut(&mut M) -> Result<(), HostError>,
    has_signed: &mut bool,
) -> Result<Option<Locked>, HostError> {
    for attempt in 0..LOCK_TRIES {
        if attempt > 0 {
            machine.pause(LOCK_PAUSE);
            if let Some(waits) = machine.waits() {
                waits.add(LOCK_PAUSE);
            }
        }
        may_ask(machine)?;
        // A command that is stopped and not killed keeps its sign, and may not keep every drain away with it. One that is well
        // has the lock by the last time, or finds it busy as this one does.
        let is_last = attempt + 1 == LOCK_TRIES;
        if waiting == Waiting::Drain && !is_last && is_signed(machine, sign) {
            continue;
        }
        match machine.try_lock(path)? {
            Locked::Busy if waiting == Waiting::Command => {
                if !*has_signed {
                    *has_signed = give_sign(machine, sign);
                }
                if machine.waits().is_some_and(Waits::is_due) {
                    say_wait(&mut machine.messages());
                }
            }
            Locked::Busy => {}
            lock => return Ok(Some(lock)),
        }
    }
    Ok(None)
}

/// Tells the person who typed a command that it waits, when [`Waits::is_due`] says so. An [`Answer`] would come too late,
/// at the end. The time is that of one wait, and a command can have several.
pub fn say_wait(said: &mut dyn Write) {
    let tries = u32::try_from(LOCK_TRIES).unwrap_or(u32::MAX);
    let most = LOCK_PAUSE.saturating_mul(tries).as_secs();
    let line = format!(
        "gitregister: waiting for another gitregister command to finish, for at most {most} seconds at a time.\n"
    );
    // When standard error is closed, there is nobody to tell.
    let _ = said.write_all(line.as_bytes());
}

/// None for what is not there.
pub fn there<T>(answer: Result<T, HostError>) -> Result<Option<T>, HostError> {
    match answer {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.is_not_found() => Ok(None),
        Err(error) => Err(error),
    }
}

/// What a directory holds, or none when it is not there.
pub fn list(host: &mut impl Host, path: &str) -> Result<Option<Listing>, HostError> {
    there(host.list_dir(path))
}
