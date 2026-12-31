//! `status`: one screen about the register. It reads, takes no lock and writes nothing.

mod events;
mod last_failure;
pub mod recorded;
mod remotes;
mod show;
mod unwritten;

use register_core::install::agent::Agent;
use register_host::{EntryKind, Host, HostError, Layout, MAX_DIR_ENTRIES, StoreError};

use crate::advice;
use crate::drain;
use crate::install::agents;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{StoreState, enter, store_state, there};
use crate::sync::purging::{self, Notes};
use crate::sync::{diagnosis, settings::Settings};
use events::{Bounds, Waiting};
use last_failure::Failure;
use recorded::Recorded;

/// The most directory entries that are looked at to add up the disk space.
const MAX_WALK: usize = 50_000;

/// How much of the queue is looked at. As many events are opened as the drains remember.
const QUEUE: Bounds = Bounds {
    entries: MAX_DIR_ENTRIES,
    opened: 10_000,
};

/// A number that may be a lower bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Count {
    number: u64,
    is_exact: bool,
}

/// What is known about the content of the store.
#[derive(Debug)]
enum Counted {
    Recorded(Recorded),
    /// Nothing, and what to say about it. A number that is not known is never told as 0.
    Unknown {
        problem: String,
        is_damaged: bool,
    },
}

/// Everything that `status` says.
#[derive(Debug)]
struct Facts {
    layout: Layout,
    store: StoreState,
    paused: bool,
    /// The agents that have hooks of gitregister.
    hooked: Vec<&'static str>,
    recorded: Counted,
    waiting: Waiting,
    remotes: Vec<remotes::Row>,
    /// The deletions of sessions that are not finished.
    purging: Notes,
    /// For how many nanoseconds a drain seems to run, where the filesystem has no locks. Elsewhere nothing says it.
    draining: Option<u64>,
    blocked: Option<String>,
    ref_lock: Option<String>,
    last_failure: Option<Failure>,
    disk: Count,
}

/// The answer of `gitregister status`.
pub fn run(machine: &mut impl Machine, program: &str) -> Answer {
    let layout = match enter(machine, program) {
        Ok(layout) => layout,
        Err(problem) => return Answer::failed(problem),
    };
    match gather(machine, layout, program) {
        Ok(facts) => show::answer(facts, program),
        Err(error) => Answer::failed(advice::of_host(&error, program)),
    }
}

fn gather(machine: &mut impl Machine, layout: Layout, program: &str) -> Result<Facts, HostError> {
    let register = layout.register();
    let store = store_state(machine, &layout)?;
    let tried = events::known(drain::tried(machine, &layout));
    let waiting = events::count(machine, &register, QUEUE, tried.as_ref())?;
    let purging = purging::all(machine, &layout)?;
    let settings = Settings::for_status(machine)?;
    let rows = diagnosis::read(machine, &layout, &settings, &purging)?;
    let mut remotes: Vec<_> = rows
        .into_iter()
        .map(|row| remotes::Row::new(machine, &layout, row, &waiting))
        .collect();
    let recorded = match store {
        StoreState::Absent => Counted::Recorded(Recorded::default()),
        StoreState::Broken => Counted::Unknown {
            problem: advice::of_broken_store(&layout, program),
            is_damaged: true,
        },
        StoreState::Present => count(machine, &layout, program, &mut remotes),
    };
    if matches!(recorded, Counted::Unknown { .. }) {
        for row in &mut remotes {
            row.unknown();
        }
    }
    Ok(Facts {
        store,
        paused: there(machine.metadata(&format!("{register}/state/paused")))?.is_some(),
        hooked: hooked(machine),
        recorded,
        waiting,
        purging,
        remotes,
        // Not to know it takes nothing from the rest of the answer.
        draining: drain::running(machine, &layout).unwrap_or(None),
        blocked: drain::announce::blocked(machine, &layout).unwrap_or(None),
        ref_lock: crate::place::open(machine, &layout)
            .ref_lock()
            .unwrap_or(None),
        last_failure: last_failure::read(machine, &register)?,
        disk: disk(machine, &register, MAX_WALK)?,
        layout,
    })
}

/// The names of the agents whose file has a hook of gitregister for any event.
fn hooked(host: &mut impl Host) -> Vec<&'static str> {
    let places = Agent::ALL.map(|agent| agents::place(host, agent));
    let hooked = places.iter().flatten().filter(|place| place.has_ours());
    hooked.map(|place| place.agent.name()).collect()
}

fn count(
    host: &mut impl Host,
    layout: &Layout,
    program: &str,
    remotes: &mut [remotes::Row],
) -> Counted {
    match recorded::read_for(host, layout, recorded::MAX_OPENED, remotes) {
        Ok(recorded) => Counted::Recorded(recorded),
        Err(error) => Counted::Unknown {
            problem: advice::of_unreadable_store(&error, layout, program),
            is_damaged: matches!(error, StoreError::Damaged { .. }),
        },
    }
}

/// The bytes in all files below `top`. After `limit` entries it stops, and the number is what it saw until then.
fn disk(host: &mut impl Host, top: &str, limit: usize) -> Result<Count, HostError> {
    let mut disk = Count {
        number: 0,
        is_exact: true,
    };
    let mut seen = 0;
    let mut directories = vec![top.to_string()];
    while let Some(directory) = directories.pop() {
        if seen > limit {
            disk.is_exact = false;
            break;
        }
        let listing = match host.list_dir(&directory) {
            Ok(listing) => listing,
            // Git and other commands work at the same time, so a directory can be gone by now.
            Err(error) if error.is_not_found() => continue,
            Err(HostError::TooManyEntries { .. }) => {
                disk.is_exact = false;
                continue;
            }
            Err(error) => return Err(error),
        };
        // Nothing here writes such names, so what they are and how large is not known.
        disk.is_exact &= listing.not_utf8 == 0;
        seen += listing.entries.len();
        for entry in listing.entries {
            match entry.kind {
                EntryKind::File => disk.number = disk.number.saturating_add(entry.size),
                EntryKind::Dir => directories.push(format!("{directory}/{}", entry.name)),
                EntryKind::Link | EntryKind::Other => {}
            }
        }
    }
    Ok(disk)
}

#[cfg(test)]
mod tests {
    use super::*;
    use register_host::fake::FakeHost;

    fn tree() -> FakeHost {
        let mut host = FakeHost::new();
        for (path, size) in [("/r/a", 1), ("/r/b/c", 20), ("/r/b/d/e", 300), ("/s", 4000)] {
            host.write_file_atomic(path, &vec![b'x'; size]).unwrap();
        }
        host
    }

    // REQ-QUERY-009
    #[test]
    fn the_disk_space_is_that_of_every_file_below() {
        let mut host = tree();
        let exact = |number| Count {
            number,
            is_exact: true,
        };
        assert_eq!(disk(&mut host, "/r", 99), Ok(exact(321)));
        assert_eq!(disk(&mut host, "/r", 4), Ok(exact(321)));
        assert_eq!(disk(&mut host, "/none", 99), Ok(exact(0)));
    }

    // REQ-QUERY-009: past the limit it says so and does not go on.
    #[test]
    fn a_large_tree_is_not_walked_to_its_end() {
        let mut host = tree();
        let least = Count {
            number: 1,
            is_exact: false,
        };
        assert_eq!(disk(&mut host, "/r", 1), Ok(least));
    }
}
