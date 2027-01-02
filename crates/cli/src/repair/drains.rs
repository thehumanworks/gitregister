//! What drains say of themselves in `state/drains` on a file system without locks (DECISIONS D41). A file there keeps the
//! other drains from working for an hour, whether the drain that made it runs or was killed.

use register_host::Host;

use super::{Place, Remaining};
use crate::advice;
use crate::drain;
use crate::words::{duration, things};

/// What became of the files.
#[derive(Default)]
pub struct Drains {
    removed: u64,
    /// Those that were left, because the drains seem to run.
    left: u64,
    /// For how long the first of these runs, in nanoseconds.
    oldest: u64,
    /// What could not be read or removed.
    failed: Vec<Remaining>,
}

/// Removes the files of the drains that were killed, as the next drain would, and all of them when the person said that
/// nothing else is at work.
pub fn look(host: &mut impl Host, place: &Place<'_>) -> Drains {
    let mut drains = Drains::default();
    let directory = drain::announcements(place.layout);
    let announced = match drain::announced(host, place.layout) {
        Ok(announced) => announced,
        Err(error) => {
            let error = advice::of_host(&error, place.program);
            let what = format!("{directory:?} cannot be read: {error}");
            drains
                .failed
                .push(Remaining::new(what, "then run this again"));
            return drains;
        }
    };
    for one in announced {
        if one.is_running() && !place.has_word {
            drains.left += 1;
            drains.oldest = drains.oldest.max(one.age);
            continue;
        }
        let path = format!("{directory}/{}", one.name);
        match host.remove_file(&path) {
            Ok(()) => drains.removed += 1,
            // The drain has ended since, or another one removed its file.
            Err(error) if error.is_not_found() => {}
            Err(error) => {
                let error = advice::of_host(&error, place.program);
                let what = format!("{path:?} could not be removed: {error}");
                drains
                    .failed
                    .push(Remaining::new(what, "then run this again"));
            }
        }
    }
    drains
}

/// So many files that were removed, if there were any.
pub fn told(removed: u64) -> Option<String> {
    match removed {
        0 => None,
        1 => Some("1 note of a drain".to_string()),
        removed => Some(format!("{} of drains", things(removed, "note"))),
    }
}

impl Drains {
    /// How many files were removed.
    pub fn removed(&self) -> u64 {
        self.removed
    }

    /// What remains. `alone` is what the person can do about the files that were left.
    pub fn remaining(self, alone: &str) -> Vec<Remaining> {
        let mut remaining = self.failed;
        if self.left > 0 {
            let age = duration(self.oldest / 1_000_000_000);
            let since = match self.left {
                1 => format!("is running, for {age}"),
                _ => format!("are running, the oldest for {age}"),
            };
            let drains = things(self.left, "drain");
            remaining.push(Remaining::new(
                format!(
                    "{drains} that state/drains says {since}; one that was killed keeps others from working for an hour"
                ),
                alone,
            ));
        }
        remaining
    }
}
