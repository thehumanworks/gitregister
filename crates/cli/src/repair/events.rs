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

/// The events that are in the queue again.
pub struct Back {
    moved: BTreeSet<EventName>,
    /// What kept an event from being tried this time.
    deferred: bool,
    /// A queued event, with or without one from failed/.
    waiting: bool,
    /// How many files are no event, and stay.
    others: u64,
    remaining: Vec<Remaining>,
}

impl Back {
    pub fn is_empty(&self) -> bool {
        !self.waiting && self.moved.is_empty()
    }
}

/// Moves the events that were set aside back into the queue, as if they had never been tried. The lock is held.
pub fn put_back(machine: &mut impl Machine, place: &Place<'_>, announcement: Option<&str>) -> Back {
    let mut back = Back {
        moved: BTreeSet::new(),
        others: 0,
        waiting: false,
        deferred: false,
        remaining: Vec::new(),
    };
    if let Err(error) = move_back(machine, place, &mut back, announcement) {
        let what = "the events that failed cannot be tried again";
        back.remaining.push(of_host(what, &error, place));
    }
    back
}

fn move_back(
    machine: &mut impl Machine,
    place: &Place<'_>,
    back: &mut Back,
    announcement: Option<&str>,
) -> Result<(), HostError> {
    let queue = queue(place);
    let aside = format!("{queue}/{FAILED}");
    let waiting = names(machine, &queue)?.0;
    back.waiting = !waiting.is_empty();
    let (failed, others) = names(machine, &aside)?;
    back.others = others;
    if (back.waiting || !failed.is_empty())
        && let Err(error) = place.open(machine).before_retry(place.lock, place.is_alone)
    {
        back.waiting = false;
        back.deferred = true;
        if !matches!(
            error,
            register_host::StoreError::PackWaits { .. }
                | register_host::StoreError::PackWithoutIndex { .. }
        ) {
            back.remaining.push(Remaining::failed(
                "the events could not be read",
                &error,
                place.program,
            ));
        }
        return Ok(());
    }
    if failed.is_empty() {
        return Ok(());
    }
    if let Some(tried) = tried(machine, place) {
        // Those that are in neither place have no use for an entry.
        let waiting = waiting.difference(&failed).copied().collect();
        let (new, _) = tried.after(&BTreeSet::new(), &waiting);
        if let Some(bytes) = new.encode().filter(|_| new != tried) {
            match announcement {
                Some(directory) => machine.write_from(directory, &tried_path(place), &bytes)?,
                None => machine.write_unsynced(&tried_path(place), &bytes)?,
            }
        }
    }
    for event in failed {
        machine.rename(&format!("{aside}/{event}"), &format!("{queue}/{event}"))?;
        back.moved.insert(event);
    }
    Ok(())
}

/// Runs a drain when there is something for it, and says what became of the events. The lock is free.
pub fn settle(machine: &mut impl Machine, place: &Place<'_>, back: Back) -> Step {
    let mut step = Step::new("events", "none had failed");
    if back.deferred {
        step.done = "not looked at, because a pack has no index".to_string();
    }
    let should_drain = !back.is_empty();
    step.remaining = back.remaining;
    let what = if back.moved.is_empty() {
        "the queued events could not be processed"
    } else {
        "the events that failed cannot be tried again"
    };
    if should_drain {
        match drain::drain(machine, place.layout, Purpose::Answer) {
            Err(stopped) => {
                let why = of_drain(machine, &stopped, place);
                let failed = Remaining::new(format!("{what}: {why}"), "then run this again");
                step.remaining.push(failed);
            }
            Ok(done) if done.is_unread && back.waiting => {
                step.remaining.push(Remaining::new(
                    "some queued events have not been read",
                    format!("see '{} status', then run this again", place.program),
                ));
            }
            Ok(_) => {}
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
            let aside = format!("{}/{FAILED}", queue(place));
            remaining.push(Remaining::new(
                format!("{} failed again", things(failed, "event")),
                format!(
                    "'{} status' shows what failed last; when it is put right, run this again, and remove from {aside:?} what cannot be",
                    place.program
                ),
            ));
        }
        let all = settled.saturating_add(waiting).saturating_add(failed);
        let wait = if waiting == 1 { "waits" } else { "wait" };
        format!(
            "put back {}: {settled} settled, {waiting} {wait}, {failed} failed again",
            things(all, "event")
        )
    }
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
