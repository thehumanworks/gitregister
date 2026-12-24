//! Where the filesystem has no locks, a drain announces itself in `state/drains/` and gives way to another one that has done
//! so (DECISIONS D41). An announcement is an empty file. Its name says when the drain began, and nothing else. `repair` and
//! `status` look at them through here, so that all three mean the same by a drain that seems to run.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use register_host::{EntryKind, Host, HostError, Layout, MAX_DIR_ENTRIES};

use crate::place::there;

/// After this time a drain that did not remove its announcement counts as killed, in nanoseconds.
const HOUR: u64 = 3_600_000_000_000;

/// How many names are tried. Each is new with near certainty.
const TRIES: usize = 3;

/// The directory of the announcements.
pub fn directory(layout: &Layout) -> String {
    format!("{}/state/drains", layout.register())
}

/// What a drain said of itself.
pub struct Announced {
    /// The name of the file.
    pub name: String,
    /// How long ago the drain began, in nanoseconds. A time that is still to come is as far from now as one that is over,
    /// because the clock was set in between.
    pub age: u64,
}

impl Announced {
    /// Whether the drain seems to run. If not, it was killed, and the file keeps nobody from working.
    pub fn is_running(&self) -> bool {
        self.age <= HOUR
    }
}

/// The announcements, no more than are read of a directory. What is no file is none.
pub fn announced(host: &mut impl Host, layout: &Layout) -> Result<Vec<Announced>, HostError> {
    let directory = directory(layout);
    let now = host.now();
    let mut names = Vec::new();
    // A drain gives its file a name that is text.
    let visited = host.visit_dir(&directory, &mut |name, kind| {
        if let Some(name) = name.filter(|_| kind != EntryKind::Dir) {
            names.push(name.to_string());
        }
        names.len() < MAX_DIR_ENTRIES
    });
    there(visited)?;
    let mut announced = Vec::new();
    for name in names {
        let began = match name.split_once('-').map(|(time, _)| time.parse()) {
            Some(Ok(time)) => time,
            // Nothing here gives such a name.
            _ => match there(host.metadata(&format!("{directory}/{name}")))? {
                Some(metadata) => metadata.modified,
                None => continue,
            },
        };
        let age = now.abs_diff(began);
        announced.push(Announced { name, age });
    }
    Ok(announced)
}

/// Announces a drain. The path of the announcement, or none when another drain seems to run. Then nothing is announced any
/// more, and of two that begin at the same moment both may end this way.
pub fn announce(host: &mut impl Host, layout: &Layout) -> Result<Option<String>, HostError> {
    let directory = directory(layout);
    let mut own = None;
    for _ in 0..TRIES {
        let name = format!("{:020}-{:016x}", host.now(), random());
        if host.create_unsynced(&format!("{directory}/{name}"), b"")? {
            own = Some(name);
            break;
        }
    }
    let Some(own) = own else {
        return Ok(None);
    };
    // Whoever announces itself after this look sees the own one.
    let path = format!("{directory}/{own}");
    let all = announced(host, layout).and_then(|all| match all.len() < MAX_DIR_ENTRIES {
        true => Ok(all),
        // One that is not among them can be of a drain that runs.
        false => Err(HostError::TooManyEntries {
            path: directory.clone(),
            limit: MAX_DIR_ENTRIES,
        }),
    });
    match all {
        Ok(all) => {
            let others = all.iter().filter(|one| one.name != own);
            let (young, stale): (Vec<_>, Vec<_>) = others.partition(|one| one.is_running());
            for one in stale {
                // One that stays is removed by the next drain.
                let _ = host.remove_file(&format!("{directory}/{}", one.name));
            }
            if young.is_empty() {
                return Ok(Some(path));
            }
            host.remove_file(&path)?;
            Ok(None)
        }
        Err(error) => {
            let _ = host.remove_file(&path);
            Err(error)
        }
    }
}

/// For how long the drain has run that began last and seems to run still, in nanoseconds.
pub fn running(host: &mut impl Host, layout: &Layout) -> Result<Option<u64>, HostError> {
    let announced = announced(host, layout)?.into_iter();
    let running = announced.filter(Announced::is_running);
    Ok(running.map(|one| one.age).min())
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
        assert_eq!(host.file(&own), Some(&b""[..]));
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
        // A directory is nothing that a drain makes, and none could remove it.
        let mut host = FakeHost::new();
        host.now = HOUR;
        host.write_file_atomic(&format!("{DRAINS}/directory/x"), b"")
            .unwrap();
        assert_eq!(running(&mut host, &layout()), Ok(None));
        assert!(announce(&mut host, &layout()).unwrap().is_some());
    }
}
