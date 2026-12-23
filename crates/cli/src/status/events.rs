//! The events that wait in `events/`, counted by their names (FORMATS section 6).

use register_core::event::EventName;
use register_host::{EntryKind, Host, HostError};

use super::Count;

/// What waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    pub events: Count,
    /// Those that were given up, in `events/failed`.
    pub failed: Count,
    /// Entries of both directories that are no events.
    pub others: Count,
}

/// Counts the entries of the two directories. In each it looks at no more than `limit` events and `limit` other entries.
/// The two have a bound of their own, so that other entries do not make the number of events a lower bound before there
/// are as many of them.
pub fn count(host: &mut impl Host, register: &str, limit: usize) -> Result<Waiting, HostError> {
    let (events, others) = of_directory(host, &format!("{register}/events"), limit)?;
    let (failed, more) = of_directory(host, &format!("{register}/events/failed"), limit)?;
    Ok(Waiting {
        events,
        failed,
        others: Count {
            number: others.number.saturating_add(more.number),
            is_exact: others.is_exact && more.is_exact,
        },
    })
}

/// The events in one directory, and the other entries. Both are lower bounds when there was more of either than `limit`,
/// because the rest was not looked at.
fn of_directory(
    host: &mut impl Host,
    path: &str,
    limit: usize,
) -> Result<(Count, Count), HostError> {
    let (mut events, mut others) = (0, 0);
    let seen = host.visit_dir(path, &mut |name, kind| {
        match (name, kind) {
            (Some(name), EntryKind::File) if EventName::parse(name).is_some() => events += 1,
            // The directory of the events that were given up.
            (Some("failed"), EntryKind::Dir) => {}
            _ => others += 1,
        }
        events <= limit && others <= limit
    });
    match seen {
        Err(error) if !error.is_not_found() => return Err(error),
        _ => {}
    }
    let is_exact = events <= limit && others <= limit;
    let count = |number: usize| Count {
        number: number.min(limit) as u64,
        is_exact,
    };
    Ok((count(events), count(others)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use register_host::fake::FakeHost;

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
            host.append(&format!("/r/events/{name}"), b"").unwrap();
            let waiting = count(&mut host, "/r", 9).unwrap();
            let expected = (exact(u64::from(is_event)), exact(u64::from(!is_event)));
            assert_eq!((waiting.events, waiting.others), expected, "{name}");
        }
    }

    // REQ-QUERY-009: events and other entries have a bound of their own, and only when one was passed is a number too low.
    #[test]
    fn a_directory_is_looked_at_up_to_a_bound() {
        let mut host = FakeHost::new();
        let nothing = Waiting {
            events: exact(0),
            failed: exact(0),
            others: exact(0),
        };
        assert_eq!(count(&mut host, "/r", 3), Ok(nothing));
        // In the order of the names it comes first.
        host.append("/r/events/.x", b"").unwrap();
        let event = |number: u64| format!("{number:020}-{:010}-{:06}", 1, 0);
        for number in 0..3 {
            let path = format!("/r/events/{}", event(number));
            host.append(&path, b"").unwrap();
        }
        let path = format!("/r/events/failed/{}", event(7));
        host.append(&path, b"").unwrap();
        host.append("/r/events/failed/x", b"").unwrap();
        // The name of an event that is a directory or a link is none.
        host.append(&format!("/r/events/{}/x", event(8)), b"")
            .unwrap();
        let link = format!("/r/events/{}", event(9));
        host.links.insert(link, path);
        let expected = Waiting {
            events: exact(3),
            failed: exact(1),
            others: exact(4),
        };
        assert_eq!(count(&mut host, "/r", 3), Ok(expected));

        // One event too many.
        let mut more = host.clone();
        more.append(&format!("/r/events/{}", event(3)), b"")
            .unwrap();
        let waiting = count(&mut more, "/r", 3).unwrap();
        assert_eq!((waiting.events, waiting.failed), (least(3), exact(1)));
        assert!(!waiting.others.is_exact);
        assert_eq!(count(&mut more, "/r", 4).unwrap().events, exact(4));

        // One other entry too many, before every event.
        host.append("/r/events/.y", b"").unwrap();
        host.append("/r/events/.z", b"").unwrap();
        host.append("/r/events/.zz", b"").unwrap();
        let expected = Waiting {
            events: least(0),
            failed: exact(1),
            others: least(4),
        };
        assert_eq!(count(&mut host, "/r", 3), Ok(expected));
    }
}
