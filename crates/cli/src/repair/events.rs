//! The events that were set aside after their last try, and one more try for them (ARCHITECTURE section 5.1).

use std::collections::BTreeSet;

use register_core::drain::{FAILED, Parsed, Tried};
use register_core::event::EventName;
use register_host::{EntryKind, Host, HostError, MAX_DIR_ENTRIES};

use super::{Place, Remaining, Step};
use crate::advice;
use crate::config;
use crate::drain::{self, Purpose, Stopped};
use crate::machine::Machine;
use crate::place::there;
use crate::words::things;

/// What is said when no event was set aside.
pub const NONE: &str = "none had failed";

/// The events that are in the queue again.
pub struct Back {
    moved: BTreeSet<EventName>,
    /// How many files are no event, and stay.
    others: u64,
    remaining: Vec<Remaining>,
}

/// Whether an event waits or was set aside, or nobody can tell. This asks the file system alone and needs no lock.
pub fn has_any(host: &mut impl Host, place: &Place<'_>) -> bool {
    let queue = queue(place);
    let aside = names(host, &format!("{queue}/{FAILED}"));
    let has_aside = aside.map_or(true, |(events, others)| !events.is_empty() || others > 0);
    has_aside || names(host, &queue).map_or(true, |(events, _)| !events.is_empty())
}

/// Moves the events that were set aside back into the queue, as if they had never been tried. The lock is held.
pub fn put_back(machine: &mut impl Machine, place: &Place<'_>) -> Back {
    let mut back = Back {
        moved: BTreeSet::new(),
        others: 0,
        remaining: Vec::new(),
    };
    if let Err(error) = move_back(machine, place, &mut back) {
        let what = "the events that failed cannot be tried again";
        back.remaining.push(of_host(what, &error, place));
    }
    back
}

fn move_back(
    machine: &mut impl Machine,
    place: &Place<'_>,
    back: &mut Back,
) -> Result<(), HostError> {
    let queue = queue(place);
    let aside = format!("{queue}/{FAILED}");
    let (failed, others) = names(machine, &aside)?;
    back.others = others;
    if failed.is_empty() {
        return Ok(());
    }
    if let Some(tried) = tried(machine, place) {
        // Those that are in neither place have no use for an entry.
        let waiting = names(machine, &queue)?.0;
        let waiting = waiting.difference(&failed).copied().collect();
        let (new, _) = tried.after(&BTreeSet::new(), &waiting);
        if let Some(bytes) = new.encode().filter(|_| new != tried) {
            machine.write_unsynced(&tried_path(place), &bytes)?;
        }
    }
    for event in failed {
        machine.rename(&format!("{aside}/{event}"), &format!("{queue}/{event}"))?;
        back.moved.insert(event);
    }
    Ok(())
}

/// Runs a drain for whatever waits, and says what became of the events that were put back. The lock is free.
pub fn settle(machine: &mut impl Machine, place: &Place<'_>, back: Back) -> Step {
    let mut step = Step::new("events", NONE);
    step.remaining = back.remaining;
    let what = match back.moved.is_empty() {
        true => "the events that wait cannot be handled",
        false => "the events that failed cannot be tried again",
    };
    let waiting =
        names(machine, &queue(place)).map_or_else(|_| BTreeSet::new(), |(events, _)| events);
    let waiting = waiting.difference(&back.moved).copied().collect();
    let earlier = tried(machine, place).unwrap_or_default();
    match drain::drain(machine, place.layout, Purpose::Answer) {
        Ok(_) => {
            let failed = failed_now(machine, place, &waiting, &earlier);
            if failed > 0 {
                let what = format!("{} that waited failed", things(failed, "event"));
                step.remaining.push(failed_again(what, place));
            }
        }
        Err(stopped) => {
            let why = of_drain(machine, &stopped, place);
            let failed = Remaining::new(format!("{what}: {why}"), "then run this again");
            step.remaining.push(failed);
        }
    }
    if !back.moved.is_empty() {
        step.done = match sort(machine, place, &back.moved) {
            Ok(sorted) => sorted.told(&mut step.remaining, place),
            Err(error) => {
                step.remaining.push(of_host(what, &error, place));
                format!(
                    "put back {}",
                    things(u64::try_from(back.moved.len()).unwrap_or(u64::MAX), "event")
                )
            }
        };
    }
    if back.others > 0 {
        let others = things(back.others, "file");
        let verb = if back.others == 1 { "is" } else { "are" };
        step.done
            .push_str(&format!("; {others} that {verb} no event left"));
    }
    step
}

/// How many of these events, which waited, a drain has just tried and could not handle. They wait for the next try or were set
/// aside. `earlier` is what was known of their tries before.
fn failed_now(
    machine: &mut impl Machine,
    place: &Place<'_>,
    waiting: &BTreeSet<EventName>,
    earlier: &Tried,
) -> u64 {
    let now = tried(machine, place).unwrap_or_default();
    let aside = names(machine, &format!("{}/{FAILED}", queue(place)));
    let aside = aside.map_or_else(|_| BTreeSet::new(), |(events, _)| events);
    let has_failed =
        |event: &&EventName| now.count(event) > earlier.count(event) || aside.contains(event);
    let failed = waiting.iter().filter(has_failed).count();
    u64::try_from(failed).unwrap_or(u64::MAX)
}

/// What became of the events that were put back.
#[derive(Default)]
struct Sorted {
    settled: u64,
    waiting: u64,
    failed: u64,
}

fn sort(
    machine: &mut impl Machine,
    place: &Place<'_>,
    moved: &BTreeSet<EventName>,
) -> Result<Sorted, HostError> {
    let queue = queue(place);
    let tried = tried(machine, place).unwrap_or_default();
    let mut sorted = Sorted::default();
    for event in moved {
        let mut is_in = |directory: &str| {
            let found = machine.metadata(&format!("{directory}/{event}"));
            there(found).map(|found| found.is_some())
        };
        let place = if tried.count(event) > 0 || is_in(&format!("{queue}/{FAILED}"))? {
            &mut sorted.failed
        } else if is_in(&queue)? {
            &mut sorted.waiting
        } else {
            &mut sorted.settled
        };
        *place = place.saturating_add(1);
    }
    Ok(sorted)
}

impl Sorted {
    fn told(&self, remaining: &mut Vec<Remaining>, place: &Place<'_>) -> String {
        let Sorted {
            settled,
            waiting,
            failed,
        } = *self;
        if failed > 0 {
            let what = format!("{} failed again", things(failed, "event"));
            remaining.push(failed_again(what, place));
        }
        let all = settled.saturating_add(waiting).saturating_add(failed);
        let wait = if waiting == 1 { "waits" } else { "wait" };
        format!(
            "put back {}: {settled} settled, {waiting} {wait}, {failed} failed again",
            things(all, "event")
        )
    }
}

/// What there is to say of events of which a try failed.
fn failed_again(what: String, place: &Place<'_>) -> Remaining {
    let aside = format!("{}/{FAILED}", queue(place));
    Remaining::new(
        what,
        format!(
            "'{} status' shows what failed last; when it is put right, run this again, and remove from {aside:?} what cannot be",
            place.program
        ),
    )
}

fn queue(place: &Place<'_>) -> String {
    format!("{}/events", place.layout.register())
}

fn tried_path(place: &Place<'_>) -> String {
    format!("{}/state/tried", place.layout.register())
}

/// What `state/tried` says, unless a newer version or nobody wrote it. The drain leaves such a file alone.
fn tried(machine: &mut impl Machine, place: &Place<'_>) -> Option<Tried> {
    match drain::tried(machine, place.layout) {
        Ok(Parsed::Known(tried)) => Some(tried),
        Ok(Parsed::Newer) | Err(_) => None,
    }
}

/// The events in a directory, and how many other files there are. Of more than a listing may have it takes that many, and
/// the next run finds others.
fn names(host: &mut impl Host, directory: &str) -> Result<(BTreeSet<EventName>, u64), HostError> {
    let mut events = BTreeSet::new();
    let mut others = 0u64;
    let visited = host.visit_dir(directory, &mut |name, kind| {
        match name.and_then(EventName::parse) {
            Some(event) if kind == EntryKind::File => {
                events.insert(event);
            }
            _ => others = others.saturating_add(1),
        }
        events.len() < MAX_DIR_ENTRIES
    });
    there(visited)?;
    Ok((events, others))
}

fn of_host(what: &str, error: &HostError, place: &Place<'_>) -> Remaining {
    let error = advice::of_host(error, place.program);
    Remaining::new(format!("{what}: {error}"), "then run this again")
}

/// Why a drain did not come to its end.
fn of_drain(host: &mut impl Host, stopped: &Stopped, place: &Place<'_>) -> String {
    match stopped {
        Stopped::Busy => "another gitregister command is running".to_string(),
        Stopped::Link(link) => advice::of_link(link),
        Stopped::Broken => advice::of_broken_store(place.layout, place.program),
        // Which one it is only the configuration says.
        Stopped::Config => match config::read(host) {
            Err(error) => advice::of_config(&error, place.program),
            Ok(_) => "a setting could not be used".to_string(),
        },
        Stopped::Newer => {
            "a newer gitregister wrote the ledger, and this one cannot add to it. Update gitregister".to_string()
        }
        Stopped::Format => {
            "Git could not say which format the ledger has, so nothing was added to it".to_string()
        }
        Stopped::Clock => "the clock of this machine is wrong. Set it right".to_string(),
        Stopped::Host(_, error) => advice::of_host(error, place.program),
    }
}
