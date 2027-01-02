//! The sync that nobody typed (ARCHITECTURE section 5.5, "Auto"; DECISIONS D103; model `AutoSync`): the one that `pre-push`
//! starts, and the further round that any `sync` makes for a push that ended while it was at work.
//!
//! It asks nobody and prints nothing. A failure that stays until somebody acts keeps it away, and so does another run that waits
//! for the key of the remote: that run looks for the pushes that are over when it is done.

use std::time::Duration;

use register_core::event::{ProcessId, RemoteName};
use register_core::sync::pushes::FIXED_WAIT;
use register_core::sync::{Reason, RemoteError};
use register_host::log::{self, Entry, Kind};
use register_host::{Layout, Limits};

use super::command::sync;
use super::leaving;
use super::markers::Markers;
use super::receive::{By, Outcome, Run};
use super::settings::Settings;
use super::state::Name;
use super::stop::Stop;
use super::synced::{Asking, Published, Synced, Wish};
use crate::drain;
use crate::machine::Machine;
use crate::place::{StoreState, enter, open, store_state};

/// The name of such a sync in the log.
const OPERATION: &str = "auto-sync";

/// How long to wait between two looks at the Git that pushes, and how often it is looked at: ten minutes in all.
const PAUSE: Duration = Duration::from_millis(200);
const LOOKS: usize = 3000;

/// What the hook hands over.
#[derive(Debug, Clone, Copy)]
pub struct Pushed<'a> {
    /// The remote that is pushed to.
    pub to: &'a str,
    /// The process ID of the Git that pushes, when the hook could learn it.
    pub by: Option<&'a str>,
}

/// Waits for the end of a push, then synchronises with each remote that takes its commits from there and that is to be followed.
/// There is nobody to tell anything, so what came of it is a line in the log for each remote.
pub fn run(machine: &mut impl Machine, pushed: &Pushed<'_>, limits: Limits, program: &str) {
    let Some(to) = RemoteName::new(pushed.to) else {
        return;
    };
    machine.ask_nobody(true);
    let by = pushed.by.and_then(|id| id.parse::<ProcessId>().ok());
    let is_over = wait(machine, by);
    let Ok(layout) = enter(machine, program) else {
        return;
    };
    if store_state(machine, &layout) != Ok(StoreState::Present) {
        return;
    }
    if !is_over {
        // The marker stays, and `status` shows it.
        return note(machine, &layout, &line(log::Synced::NotTried));
    }
    let settings = match Settings::read(machine) {
        Ok(settings) => settings,
        Err(error) => {
            let _ = log::write(machine, &layout, &Entry::of(OPERATION, &error));
            return;
        }
    };
    let mut remotes = settings.followers(&to);
    remotes.retain(|remote| settings.of(remote).is_auto);
    if remotes.is_empty() {
        return;
    }
    machine.keep_ssh_quiet(!settings.has_ssh_command);
    let markers = Markers::read(machine, &layout);
    let is_drained = drain::before_reading(machine);
    let markers = markers.after_drain(is_drained);
    // What a purge has not finished in this clone comes before anything else, as in every sync.
    let again = leaving::again(machine, &layout, program);
    let asking = Asking {
        by: By::Nobody,
        wish: Wish::Plain,
        is_dry: false,
        limits,
        program,
        before: Some(&again.before),
    };
    for remote in &remotes {
        let done = sync(machine, &layout, remote, &asking);
        if machine.has_no_register() == Some(true) {
            // Nothing is to be there again, a line in the log neither.
            return;
        }
        note(machine, &layout, &entry(&done));
        if done.is_finished {
            go_on(machine, &layout, remote, &asking, markers.clone());
        }
    }
}

/// Waits until the Git that pushes is gone. False when it still runs after ten minutes. Of a push that nobody can look at it waits
/// the fixed time.
fn wait(machine: &mut impl Machine, by: Option<ProcessId>) -> bool {
    for _ in 0..LOOKS {
        match by.and_then(|id| machine.is_running(id)) {
            Some(false) => return true,
            Some(true) => machine.pause(PAUSE),
            None => {
                machine.pause(Duration::from_secs(FIXED_WAIT));
                return true;
            }
        }
    }
    false
}

/// What a run does when it has finished at a remote (model `AutoSync`, rule 10). It takes away the markers that it read before its
/// drain. Then it looks once more: a push that ended since can have stepped back for this run, so it goes on at the remote for that
/// push, until there is no such push. `markers` are those that the run read.
pub(super) fn go_on(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    asking: &Asking<'_>,
    markers: Markers,
) {
    let mut before = markers;
    loop {
        before.clear(machine, layout, remote);
        let now = Markers::read(machine, layout);
        if !now.has_new(remote, &before) {
            return;
        }
        // Where no push is followed there is nothing to go on with, and the marker stays for the next `sync`.
        let settings = Settings::read(machine);
        let Some(settings) = settings.ok().filter(|settings| settings.of(remote).is_auto) else {
            return;
        };
        machine.keep_ssh_quiet(!settings.has_ssh_command);
        let is_drained = drain::before_reading(machine);
        before = now.after_drain(is_drained);
        let asking = Asking {
            by: By::Nobody,
            wish: Wish::Plain,
            before: None,
            ..*asking
        };
        let done = sync(machine, layout, remote, &asking);
        if machine.has_no_register() == Some(true) {
            return;
        }
        note(machine, layout, &entry(&done));
        if !done.is_finished {
            return;
        }
    }
}

/// Writes the line of a run at one remote. It has no name of the remote, because a line has no place for text.
fn note(machine: &mut impl Machine, layout: &Layout, entry: &Entry) {
    let _ = log::write(machine, layout, entry);
}

fn line(ended: log::Synced) -> Entry {
    Entry::new(OPERATION, Kind::Synced(ended))
}

/// How a run ended at a remote, and how much it sent. What is none is left out.
fn entry(done: &Synced) -> Entry {
    let sent = [
        ("records", done.sent.paths.len()),
        ("transcripts", done.sent.transcripts.len()),
    ];
    let sent = sent.into_iter().filter(|(_, count)| *count > 0);
    sent.fold(line(word(done)), |entry, (name, count)| {
        entry.with_number(name, count as u64)
    })
}

/// The word of the log for how a run ended.
fn word(done: &Synced) -> log::Synced {
    match done.published {
        Published::Done => log::Synced::Done,
        // A dry run has no line.
        Published::NothingToSend | Published::NotSent => log::Synced::NothingToSend,
        Published::NotShared => log::Synced::NotShared,
        Published::ShareAgain(_) => log::Synced::ShareAgain,
        Published::NotTried => match done.received.outcome {
            Outcome::Unreachable => log::Synced::Unreachable,
            Outcome::Unfit => log::Synced::Unfit,
            _ => log::Synced::NotTried,
        },
        Published::NotSigned => log::Synced::NotSigned,
        Published::Refused => log::Synced::Refused,
        Published::KeptMoving => log::Synced::KeptMoving,
        Published::Unreachable => log::Synced::Unreachable,
        Published::Unfit => log::Synced::Unfit,
        Published::LeftToAnother => log::Synced::LeftToAnother,
    }
}

impl Run<'_> {
    /// Whether the run goes to the remote at all, or how it ends there (model `AutoSync`, rule 5). What is remembered of a failure
    /// keeps a run away that nobody typed. A person runs `sync` to try again, so it is forgotten then, whatever it is.
    pub(super) fn begin(&self, machine: &mut impl Machine) -> Result<Option<Published>, Stop> {
        let has_files = self.files.of_other().is_none();
        let link = self.files.link(machine);
        // The receiving half says what is wrong with them.
        if self.asked.is_dry || !has_files || !link.is_ok_and(|link| link.is_none()) {
            return Ok(None);
        }
        match self.asked.by {
            By::Nobody => self.is_kept_away(machine),
            By::Person => {
                let removed = self.files.remove(machine, Name::Error);
                removed.map(|_| None).map_err(|error| self.of_host(error))
            }
            By::OtherCommand => Ok(None),
        }
    }

    /// Whether a run that nobody typed has to leave the remote alone because of a failure that stays, or because it is not wanted
    /// any more.
    fn is_kept_away(&self, machine: &mut impl Machine) -> Result<Option<Published>, Stop> {
        let of_host = |error| self.of_host(error);
        let file = self.files.read(machine, Name::Error).map_err(of_host)?;
        if let Some(file) = file.filter(|file| !RemoteError::is_tried_again(Some(file))) {
            return Ok(Some(match RemoteError::reason_of(&file) {
                Reason::Unsigned => Published::NotSigned,
                Reason::Refused => Published::Refused,
                Reason::Invalid | Reason::Replaced | Reason::Missing | Reason::Incomplete => {
                    Published::NotTried
                }
            }));
        }
        let settings = Settings::read(machine).map_err(of_host)?;
        Ok((!settings.of(self.remote).is_auto).then_some(Published::NotTried))
    }

    /// The same before the key is asked (model `AutoSync`, rule 6), and whether another run waits for the key already. The caller
    /// has the lock in which it makes the directory that says so for this run. Without it two runs could both find nobody, and
    /// one could miss the No that the other has just got.
    pub(super) fn steps_back(&self, machine: &mut impl Machine) -> Result<Option<Published>, Stop> {
        if self.asked.by != By::Nobody {
            return Ok(None);
        }
        let is_awaited = open(machine, self.layout).is_key_awaited(self.remote);
        if is_awaited.map_err(|error| self.of_store(error))? {
            return Ok(Some(Published::LeftToAnother));
        }
        self.is_kept_away(machine)
    }
}
