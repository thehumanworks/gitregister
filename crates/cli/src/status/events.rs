//! The events that wait in `events/` (FORMATS section 6): counted by their names, and by what they are about.

use std::collections::BTreeSet;

use register_core::drain::{Parsed as State, Tried};
use register_core::event::{self, Body, EventName, Parsed};
use register_host::{EntryKind, Host, HostError};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use super::{Count, unwritten};

/// What waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub events: Count,
    /// Remotes with at least one marker. Several pushes can wait for the same remote.
    pub pushed: BTreeSet<String>,
    pub without_process: bool,
    /// Those that were given up, in `events/failed`.
    pub failed: Count,
    /// Entries of both directories that are no events.
    pub others: Count,
    /// Of the events: those of a session, of a commit, of a rewrite and of a push.
    pub sessions: Count,
    pub commits: Count,
    pub rewrites: Count,
    pub pushes: Count,
    /// The events that failed before and are tried again by the next drain.
    pub tried_again: Count,
    /// The events of sessions whose state file cannot be written, and the commits that name such a session. They wait for as long as
    /// that is so.
    pub unwritten: Count,
    /// The commits that wait for a transcript.
    pub undecided: Count,
}

/// How much is looked at.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    /// The events, and the other entries, of a directory.
    pub entries: usize,
    /// The events that are opened. The oldest are first.
    pub opened: usize,
}

/// Counts the entries of the two directories. The events and the other entries have a bound of their own, so that other
/// entries do not make the number of events a lower bound before there are as many of them. `tried` is what the drains
/// remember of the events, or none when it cannot be read.
pub fn count(
    host: &mut impl Host,
    register: &str,
    bounds: Bounds,
    tried: Option<&Tried>,
) -> Result<Waiting, HostError> {
    let directory = format!("{register}/events");
    let events = of_directory(host, &directory, bounds.entries)?;
    let failed = of_directory(host, &format!("{directory}/failed"), bounds.entries)?;
    let mut waiting = Waiting {
        pushed: BTreeSet::new(),
        without_process: false,
        events: events.count(events.names.len()),
        failed: failed.count(failed.names.len()),
        others: Count {
            number: events.others.saturating_add(failed.others),
            is_exact: events.is_exact && failed.is_exact,
        },
        sessions: events.count(0),
        commits: events.count(0),
        rewrites: events.count(0),
        pushes: events.count(0),
        tried_again: events.count(0),
        unwritten: events.count(0),
        undecided: events.count(0),
    };
    let mut bodies = Vec::new();
    for name in events.names.iter().take(bounds.opened) {
        let of_kind =
            match host.read_file(&format!("{directory}/{name}"), MAX_CANONICAL_BYTES as u64) {
                Ok(bytes) => match event::parse(&bytes) {
                    Ok(Parsed::Known(event)) => match event.body() {
                        body @ Body::Session(_) => {
                            bodies.push(body.clone());
                            &mut waiting.sessions
                        }
                        body @ Body::Commit(_) => {
                            bodies.push(body.clone());
                            // A rewrite that waits for such a commit is named beside it, and waits for no transcript itself.
                            let is_waiting = tried.is_some_and(|tried| tried.is_decided(name));
                            waiting.undecided.number += u64::from(is_waiting);
                            &mut waiting.commits
                        }
                        Body::Rewrite(_) => &mut waiting.rewrites,
                        Body::Pushed(push) => {
                            waiting.pushed.insert(push.remote.as_str().to_string());
                            waiting.without_process |= push.pusher.is_none();
                            &mut waiting.pushes
                        }
                    },
                    // It is of a newer version or damaged, and the next drain says so. It counts as an event and no more.
                    Ok(Parsed::Newer) | Err(_) => continue,
                },
                // A drain has handled it since the directory was read.
                Err(error) if error.is_not_found() => continue,
                Err(_) => {
                    for kind in [
                        &mut waiting.sessions,
                        &mut waiting.commits,
                        &mut waiting.rewrites,
                        &mut waiting.pushes,
                        &mut waiting.undecided,
                        &mut waiting.unwritten,
                    ] {
                        kind.is_exact = false;
                    }
                    continue;
                }
            };
        of_kind.number = of_kind.number.saturating_add(1);
    }
    if events.names.len() > bounds.opened {
        waiting.sessions.is_exact = false;
        waiting.commits.is_exact = false;
        waiting.rewrites.is_exact = false;
        waiting.pushes.is_exact = false;
        waiting.undecided.is_exact = false;
        waiting.unwritten.is_exact = false;
    }
    waiting.unwritten.number = unwritten::count(host, register, &bodies)?;
    let names = events.names.iter();
    match tried {
        Some(tried) => {
            let tried_again = names.filter(|name| tried.count(name) > 0);
            waiting.tried_again = events.count(tried_again.count());
        }
        None => {
            waiting.tried_again.is_exact = false;
            waiting.undecided.is_exact = false;
        }
    }
    Ok(waiting)
}

/// What one directory has.
struct Seen {
    /// The events, the oldest first.
    names: Vec<EventName>,
    others: u64,
    /// False when there was more of either than the limit, because the rest was not looked at.
    is_exact: bool,
}

impl Seen {
    /// A number of these events.
    fn count(&self, number: usize) -> Count {
        Count {
            number: number as u64,
            is_exact: self.is_exact,
        }
    }
}

fn of_directory(host: &mut impl Host, path: &str, limit: usize) -> Result<Seen, HostError> {
    let (mut names, mut others) = (Vec::new(), 0);
    let seen = host.visit_dir(path, &mut |name, kind| {
        match (name, kind) {
            (Some(text), EntryKind::File) => match EventName::parse(text) {
                Some(event) => names.push(event),
                None => others += 1,
            },
            // The directory of the events that were given up.
            (Some("failed"), EntryKind::Dir) => {}
            _ => others += 1,
        }
        names.len() <= limit && others <= limit
    });
    match seen {
        Err(error) if !error.is_not_found() => return Err(error),
        _ => {}
    }
    let is_exact = names.len() <= limit && others <= limit;
    names.truncate(limit);
    names.sort_unstable();
    Ok(Seen {
        names,
        others: others.min(limit) as u64,
        is_exact,
    })
}

/// What the drains remember, as far as it can be used.
pub fn known<E>(tried: Result<State<Tried>, E>) -> Option<Tried> {
    match tried {
        Ok(State::Known(tried)) => Some(tried),
        // The next drain begins with nothing in the place of a damaged file.
        Err(_) => Some(Tried::new()),
        Ok(State::Newer) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use register_host::fake::FakeHost;

    const BOUNDS: Bounds = Bounds {
        entries: 9,
        opened: 9,
    };

    /// The events, those that were given up and the other entries, looked at up to a bound.
    fn in_directories(host: &mut FakeHost, entries: usize) -> [Count; 3] {
        let bounds = Bounds { entries, ..BOUNDS };
        let waiting = count(host, "/r", bounds, Some(&Tried::new())).unwrap();
        [waiting.events, waiting.failed, waiting.others]
    }

    fn exact(number: u64) -> Count {
        Count {
            number,
            is_exact: true,
        }
    }

    fn least(number: u64) -> Count {
        Count {
            number,
            is_exact: false,
        }
    }

    // REQ-QUERY-009: the names of FORMATS section 6 and nothing else.
    #[test]
    fn an_event_is_known_by_its_name() {
        for (name, is_event) in [
            ("01766430000123456789-0000000042-000001", true),
            ("00000000000000000000-0000000000-000000", true),
            ("18446744073709551615-4294967295-999999", true),
            ("18446744073709551616-4294967295-999999", false),
            ("18446744073709551615-4294967296-999999", false),
            ("1766430000123456789-0000000042-000001", false),
            ("01766430000123456789-000000042-000001", false),
            ("01766430000123456789-0000000042-00001", false),
            ("01766430000123456789-0000000042-000001-", false),
            ("+1766430000123456789-0000000042-000001", false),
            ("01766430000123456789-0000000042-00000a", false),
            ("01766430000123456789_0000000042_000001", false),
            ("01766430000123456789-0000000042", false),
        ] {
            let mut host = FakeHost::new();
            host.write_file_atomic(&format!("/r/events/{name}"), b"")
                .unwrap();
            let waiting = count(&mut host, "/r", BOUNDS, None).unwrap();
            let expected = (exact(u64::from(is_event)), exact(u64::from(!is_event)));
            assert_eq!((waiting.events, waiting.others), expected, "{name}");
        }
    }

    // REQ-QUERY-009: an event that was not opened can be one that waits for a state file.
    #[test]
    fn what_was_not_opened_makes_a_number_a_lower_bound() {
        let mut host = FakeHost::new();
        for number in 0..2 {
            let path = format!("/r/events/{number:020}-{:010}-{:06}", 1, 0);
            host.write_file_atomic(&path, b"").unwrap();
        }
        for (opened, expected) in [(1, least(0)), (2, exact(0))] {
            let bounds = Bounds { opened, ..BOUNDS };
            let waiting = count(&mut host, "/r", bounds, Some(&Tried::new())).unwrap();
            assert_eq!(waiting.unwritten, expected);
            assert_eq!(waiting.pushes, expected);
            assert_eq!((waiting.sessions, waiting.undecided), (expected, expected));
        }
    }

    // REQ-QUERY-009: events and other entries have a bound of their own, and only when one was passed is a number too low.
    #[test]
    fn a_directory_is_looked_at_up_to_a_bound() {
        let mut host = FakeHost::new();
        let nothing = [exact(0), exact(0), exact(0)];
        assert_eq!(in_directories(&mut host, 3), nothing);
        // In the order of the names it comes first.
        host.write_file_atomic("/r/events/.x", b"").unwrap();
        let event = |number: u64| format!("{number:020}-{:010}-{:06}", 1, 0);
        for number in 0..3 {
            let path = format!("/r/events/{}", event(number));
            host.write_file_atomic(&path, b"").unwrap();
        }
        let path = format!("/r/events/failed/{}", event(7));
        host.write_file_atomic(&path, b"").unwrap();
        host.write_file_atomic("/r/events/failed/x", b"").unwrap();
        // The name of an event that is a directory or a link is none.
        host.write_file_atomic(&format!("/r/events/{}/x", event(8)), b"")
            .unwrap();
        let link = format!("/r/events/{}", event(9));
        host.links.insert(link, path);
        let expected = [exact(3), exact(1), exact(4)];
        assert_eq!(in_directories(&mut host, 3), expected);

        // One event too many.
        let mut more = host.clone();
        more.write_file_atomic(&format!("/r/events/{}", event(3)), b"")
            .unwrap();
        let [events, failed, others] = in_directories(&mut more, 3);
        assert_eq!((events, failed), (least(3), exact(1)));
        assert!(!others.is_exact);
        assert_eq!(in_directories(&mut more, 4)[0], exact(4));

        // One other entry too many, before every event.
        host.write_file_atomic("/r/events/.y", b"").unwrap();
        host.write_file_atomic("/r/events/.z", b"").unwrap();
        host.write_file_atomic("/r/events/.zz", b"").unwrap();
        let expected = [least(0), exact(1), least(4)];
        assert_eq!(in_directories(&mut host, 3), expected);
    }
}
