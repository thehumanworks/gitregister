//! Without locks each drain announces itself with a directory that no later drain uses (D41, D85).
//! The directory is also what authorizes each rename. Taking it away stops a writer that slept for an hour.
//! A repair waits for the announcements from its first look. Every later drain sees the repair (D94).

use crate::machine::Machine;
use crate::place::there;
use register_host::{EntryKind, Host, HostError, Layout, MAX_DIR_ENTRIES};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

const HOUR: u64 = 3_600_000_000_000;
const TRIES: usize = 3;

pub fn directory(layout: &Layout) -> String {
    format!("{}/state/drains", layout.register())
}

pub struct Announced {
    pub name: String,
    pub age: u64,
    pub is_directory: bool,
}

impl Announced {
    pub fn is_running(&self) -> bool {
        self.age <= HOUR
    }

    /// Files of older versions used their start time. The age of a directory is that of its last change.
    fn look(
        host: &mut impl Host,
        base: &str,
        name: &str,
        kind: EntryKind,
    ) -> Result<Option<Self>, HostError> {
        let is_directory = kind == EntryKind::Dir;
        let start = match kind {
            EntryKind::File => name
                .split_once('-')
                .and_then(|(time, _)| time.parse::<u64>().ok()),
            _ => None,
        };
        let changed = match start {
            Some(at) => at,
            None => match there(host.metadata(&format!("{base}/{name}")))? {
                Some(info) => info.modified,
                None => return Ok(None),
            },
        };
        Ok(Some(Self {
            name: name.to_string(),
            age: host.now().abs_diff(changed),
            is_directory,
        }))
    }

    pub fn take(&self, host: &mut impl Host, base: &str) -> Result<(), HostError> {
        let path = format!("{base}/{}", self.name);
        let removed = if self.is_directory {
            end(host, &path)
        } else {
            host.remove_file(&path)
        };
        there(removed).map(|_| ())
    }
}

/// The announcements at the first look. A partial listing cannot authorize a writer.
pub fn announced(host: &mut impl Host, layout: &Layout) -> Result<Vec<Announced>, HostError> {
    let base = directory(layout);
    let mut names = Vec::new();
    let visited = host.visit_dir(&base, &mut |name, kind| {
        if let Some(name) = name {
            names.push((name.to_string(), kind));
        }
        names.len() < MAX_DIR_ENTRIES
    });
    there(visited)?;
    let mut all = Vec::new();
    for (name, kind) in names {
        all.extend(Announced::look(host, &base, &name, kind)?);
    }
    Ok(all)
}

/// Nothing recreates this directory. Its private temporary names are taken away with it by remove_dir.
pub fn end(host: &mut impl Host, path: &str) -> Result<(), HostError> {
    host.remove_dir(path)
}

fn begin(host: &mut impl Host, layout: &Layout) -> Result<Option<String>, HostError> {
    let base = directory(layout);
    for _ in 0..TRIES {
        let path = format!("{base}/{:020}-{:016x}", host.now(), random());
        if host.create_directory(&path)? {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

fn neighbours(
    host: &mut impl Host,
    layout: &Layout,
    own: &str,
) -> Result<Vec<Announced>, HostError> {
    let base = directory(layout);
    let mut all = announced(host, layout)?;
    if all.len() >= MAX_DIR_ENTRIES {
        return Err(HostError::TooManyEntries {
            path: base,
            limit: MAX_DIR_ENTRIES,
        });
    }
    all.retain(|one| format!("{base}/{}", one.name) != own);
    Ok(all)
}

/// Withdrawing the directory on every exit except a successful start is part of GivesWay in Announce.tla.
pub fn announce(host: &mut impl Host, layout: &Layout) -> Result<Option<String>, HostError> {
    let Some(own) = begin(host, layout)? else {
        return Ok(None);
    };
    let base = directory(layout);
    let all = neighbours(host, layout, &own);
    let giving_way = match &all {
        Ok(others) => others
            .iter()
            .any(|one| one.is_running() || one.take(host, &base).is_err()),
        Err(_) => true,
    };
    if giving_way {
        end(host, &own)?;
        all?;
        return Ok(None);
    }
    Ok(Some(own))
}

/// Announce a repair before it changes anything. Wait for those who came before it, for ten seconds at most.
/// The count is for the report of leftovers. Only --nothing-running can retire the young ones after that wait.
pub fn for_repair(
    machine: &mut impl Machine,
    layout: &Layout,
    alone: bool,
) -> Result<Option<(String, u64)>, HostError> {
    let Some(own) = begin(machine, layout)? else {
        return Ok(None);
    };
    let waited = wait(machine, layout, &own, alone);
    if let Ok(Some(count)) = waited {
        return Ok(Some((own, count)));
    }
    end(machine, &own)?;
    waited?;
    Ok(None)
}

fn wait(
    machine: &mut impl Machine,
    layout: &Layout,
    own: &str,
    alone: bool,
) -> Result<Option<u64>, HostError> {
    let base = directory(layout);
    let mut initial = neighbours(machine, layout, own)?;
    let mut count = 0u64;
    for attempt in 0..=200 {
        let mut waiting = Vec::new();
        for one in initial {
            let path = format!("{base}/{}", one.name);
            let Some(info) = there(machine.metadata(&path))? else {
                continue;
            };
            let Some(now) = Announced::look(machine, &base, &one.name, info.kind)? else {
                continue;
            };
            if !now.is_running() || alone && attempt == 200 {
                now.take(machine, &base)?;
                count = count.saturating_add(1);
            } else {
                waiting.push(one);
            }
        }
        if waiting.is_empty() {
            let held =
                there(machine.metadata(own))?.is_some_and(|info| info.kind == EntryKind::Dir);
            return Ok(held.then_some(count));
        }
        if attempt == 200 {
            break;
        }
        machine.pause(Duration::from_millis(50));
        initial = waiting;
    }
    Ok(None)
}

/// What a later writer sees. A reader only reports it.
pub fn running(host: &mut impl Host, layout: &Layout) -> Result<Option<u64>, HostError> {
    let all = announced(host, layout)?;
    Ok(all
        .into_iter()
        .filter(Announced::is_running)
        .map(|one| one.age)
        .min())
}

/// D85. Only directories in which the hooks and drains write. Leave an active writer its temporary file.
/// The private temporaries inside announcements are retired with their own directory.
pub fn tidy(host: &mut impl Host, layout: &Layout) -> Result<u64, HostError> {
    let mut count = 0u64;
    for relative in [
        "events",
        "events/failed",
        "state",
        "state/sessions",
        "state/facts",
        "state/captured",
    ] {
        let path = format!("{}/{relative}", layout.register());
        let removed = there(host.remove_temporaries(&path, HOUR))?;
        count = count.saturating_add(removed.unwrap_or_default());
    }
    Ok(count)
}

/// No writer can retire an old announcement with unexpected contents. Report the first to a reader,
/// without trying to remove anything. Hidden temporary files alone are no obstacle.
pub fn blocked(host: &mut impl Host, layout: &Layout) -> Result<Option<String>, HostError> {
    let base = directory(layout);
    for one in announced(host, layout)? {
        if !one.is_directory || one.is_running() {
            continue;
        }
        let path = format!("{base}/{}", one.name);
        let full = match there(host.list_dir(&path)) {
            Ok(None) => continue,
            Ok(Some(list)) => list.not_utf8 > 0 || !list.entries.is_empty(),
            Err(_) => true,
        };
        if full
            || [base.as_str(), &path].iter().any(|at| {
                host.metadata(at)
                    .is_ok_and(|info| info.mode & 0o300 != 0o300)
            })
        {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// A number that no other process has: the standard library asks the system for the keys of its hash maps.
fn random() -> u64 {
    RandomState::new().build_hasher().finish()
}

#[cfg(test)]
mod tests {
    use register_host::fake::FakeHost;
    use register_host::{GitVersion, ObjectFormat};

    use super::*;

    const DRAINS: &str = "/c/.git/register/state/drains";

    fn layout() -> Layout {
        Layout {
            git_dir: "/c/.git".to_string(),
            common_dir: "/c/.git".to_string(),
            worktree: Some("/c".to_string()),
            object_format: ObjectFormat::Sha1,
            git_version: GitVersion {
                major: 2,
                minor: 50,
            },
            is_bare: false,
        }
    }

    fn names(host: &mut FakeHost) -> Vec<String> {
        let announced = announced(host, &layout()).unwrap();
        announced.into_iter().map(|one| one.name).collect()
    }

    // REQ-CAPTURE-009, DECISIONS D41: one that is alone runs, a second one gives way and leaves the first one's file.
    #[test]
    fn a_drain_gives_way_to_a_young_one() {
        let mut host = FakeHost::new();
        host.now = 5 * HOUR;
        assert_eq!(running(&mut host, &layout()), Ok(None));
        let own = announce(&mut host, &layout()).unwrap().unwrap();
        let name = own.strip_prefix(&format!("{DRAINS}/")).unwrap().to_string();
        let (time, random) = name.split_once('-').unwrap();
        assert_eq!((time.len(), time.parse()), (20, Ok(host.now)));
        assert!(random.len() == 16 && random.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(host.metadata(&own).unwrap().kind, EntryKind::Dir);
        for (later, is_young) in [(1, true), (HOUR, true), (HOUR + 1, false)] {
            let mut host = host.clone();
            host.now += later;
            let running = running(&mut host, &layout()).unwrap();
            assert_eq!(running, is_young.then_some(later));
            let second = announce(&mut host, &layout()).unwrap();
            assert_eq!(second.is_none(), is_young);
            // The stale one is gone, and the young one is all there is.
            let names = names(&mut host);
            assert_eq!((names.len(), names[0] == name), (1, is_young));
        }
        // Of two that seem to run the last one is told of.
        let mut two = host.clone();
        two.now += HOUR / 2;
        two.write_file_atomic(&format!("{DRAINS}/{:020}-0", two.now), b"")
            .unwrap();
        assert_eq!(running(&mut two, &layout()), Ok(Some(0)));
        // The clock was set back by more than an hour, so nobody knows how old it is.
        host.now -= HOUR + 1;
        assert!(announce(&mut host, &layout()).unwrap().is_some());
        assert_eq!(names(&mut host).len(), 1);
    }

    // REQ-CAPTURE-009: a file that cannot be seen among too many can be that of a drain that runs, so none works then, and
    // nothing is left of the try.
    #[test]
    fn too_many_files_are_no_reason_to_work() {
        let mut host = FakeHost::new();
        host.now = 5 * HOUR;
        for number in 0..MAX_DIR_ENTRIES - 1 {
            let path = format!("{DRAINS}/{number:020}-0");
            host.write_file_atomic(&path, b"").unwrap();
        }
        let before = names(&mut host);
        let announced = announce(&mut host, &layout());
        let is_too_many = matches!(announced, Err(HostError::TooManyEntries { .. }));
        assert!(is_too_many, "{announced:?}");
        assert_eq!(names(&mut host), before);
    }

    // REQ-CAPTURE-009: a file with another name counts by its time, and is as well removed when it is old.
    #[test]
    fn a_strange_file_counts_by_its_time() {
        let mut host = FakeHost::new();
        host.now = HOUR;
        host.write_file_atomic(&format!("{DRAINS}/x-y"), b"")
            .unwrap();
        assert_eq!(running(&mut host, &layout()), Ok(Some(0)));
        assert_eq!(announce(&mut host, &layout()), Ok(None));
        assert_eq!(names(&mut host), ["x-y"]);
        // A directory counts too. The unexpected child prevents a safe takeover.
        let mut host = FakeHost::new();
        host.now = HOUR;
        host.write_file_atomic(&format!("{DRAINS}/directory/x"), b"")
            .unwrap();
        assert_eq!(running(&mut host, &layout()), Ok(Some(0)));
        assert_eq!(announce(&mut host, &layout()), Ok(None));
    }
}
