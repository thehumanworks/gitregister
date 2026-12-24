//! What drains say of themselves in `state/drains` on a file system without locks (DECISIONS D41). A file there keeps the
//! other drains from working for an hour, whether the drain that made it runs or was killed.

use register_host::{EntryKind, Host, HostError, MAX_DIR_ENTRIES};

use super::{Place, Remaining};
use crate::advice;
use crate::place::there;
use crate::words::{duration, things};

/// What became of the files.
#[derive(Default)]
pub struct Drains {
    removed: u64,
    /// Those that were left, because somebody could be at work.
    left: u64,
    /// The time of the oldest of them, in nanoseconds.
    oldest: Option<u64>,
    /// What could not be read or removed.
    failed: Vec<Remaining>,
}

/// Removes the files when the person said that nothing else is at work, and else looks how old they are.
pub fn look(host: &mut impl Host, place: &Place<'_>) -> Drains {
    let mut drains = Drains::default();
    let directory = format!("{}/state/drains", place.layout.register());
    let files = match files(host, &directory) {
        Ok(files) => files,
        Err(error) => {
            let error = advice::of_host(&error, place.program);
            let what = format!("{directory:?} cannot be read: {error}");
            drains
                .failed
                .push(Remaining::new(what, "then run this again"));
            return drains;
        }
    };
    for name in files {
        let path = format!("{directory}/{name}");
        if place.is_alone {
            match host.remove_file(&path) {
                Ok(()) => drains.removed += 1,
                Err(error) => {
                    let error = advice::of_host(&error, place.program);
                    let what = format!("{path:?} could not be removed: {error}");
                    drains
                        .failed
                        .push(Remaining::new(what, "then run this again"));
                }
            }
            continue;
        }
        // The file of a drain that has ended since is gone.
        if let Ok(found) = host.metadata(&path) {
            drains.left += 1;
            let oldest = drains.oldest.unwrap_or(found.modified);
            drains.oldest = Some(oldest.min(found.modified));
        }
    }
    drains
}

/// The names in the directory, but for those of other directories. A drain gives its file a name that is text.
fn files(host: &mut impl Host, directory: &str) -> Result<Vec<String>, HostError> {
    let mut files = Vec::new();
    let visited = host.visit_dir(directory, &mut |name, kind| {
        if let Some(name) = name
            && kind != EntryKind::Dir
        {
            files.push(name.to_string());
        }
        files.len() < MAX_DIR_ENTRIES
    });
    there(visited)?;
    Ok(files)
}

impl Drains {
    /// What was removed, if anything was.
    pub fn removed(&self) -> Option<String> {
        match self.removed {
            0 => None,
            1 => Some("1 note of a drain".to_string()),
            removed => Some(format!("{} of drains", things(removed, "note"))),
        }
    }

    /// What remains at a time. `alone` is what the person can do about the files that were left.
    pub fn remaining(self, now: u64, alone: &str) -> Vec<Remaining> {
        let mut remaining = self.failed;
        if let Some(oldest) = self.oldest {
            let age = duration(now.saturating_sub(oldest) / 1_000_000_000);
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
