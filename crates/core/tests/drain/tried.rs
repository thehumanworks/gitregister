//! How often an event may fail.

use std::collections::BTreeSet;

use register_core::drain::{Parsed, StateError, Tried};
use register_core::event::EventName;

use crate::events::name;

fn names(numbers: impl IntoIterator<Item = u64>) -> BTreeSet<EventName> {
    numbers.into_iter().map(name).collect()
}

// REQ-CAPTURE-008: tried again by the next two drains, then set aside.
#[test]
fn the_third_failure_sets_an_event_aside() {
    let present = names([1, 2]);
    let none = names([]);
    let (one, aside) = Tried::new().after(&names([1]), &present);
    assert_eq!((one.count(&name(1)), aside), (1, none.clone()));
    // A round in which it did not fail does not change the count.
    let (same, aside) = one.after(&none, &present);
    assert_eq!((&same, aside), (&one, none.clone()));
    let (two, aside) = one.after(&names([1, 2]), &present);
    assert_eq!((two.count(&name(1)), two.count(&name(2))), (2, 1));
    assert_eq!(aside, none);
    let (three, aside) = two.after(&names([1]), &present);
    assert_eq!((three.count(&name(1)), three.count(&name(2))), (0, 1));
    assert_eq!(aside, names([1]));
}

// REQ-CAPTURE-008: an entry whose event is gone is dropped.
#[test]
fn the_counts_are_those_of_events_that_are_there() {
    let (both, _) = Tried::new().after(&names([1, 2]), &names([1, 2]));
    let (one, _) = both.after(&names([]), &names([2, 3]));
    assert_eq!((one.count(&name(1)), one.count(&name(2))), (0, 1));
}

// REQ-NFR-008: 10,000 entries, which fit in the file.
#[test]
fn the_file_has_room_for_ten_thousand_events() {
    let events = names((0..=10_000).map(|n| u64::MAX - n));
    let (full, aside) = Tried::new().after(&events, &events);
    assert!(aside.is_empty());
    let first = events.first().unwrap();
    let last = events.last().unwrap();
    assert_eq!((full.count(first), full.count(last)), (1, 0));
    let bytes = full.encode().unwrap();
    assert_eq!(Tried::parse(&bytes), Ok(Parsed::Known(full.clone())));
    // Those that are in it are still counted, and one that leaves makes room.
    let (twice, _) = full.after(&events, &events);
    assert_eq!((twice.count(first), twice.count(last)), (2, 0));
    let (third, aside) = twice.after(&BTreeSet::from([*first, *last]), &events);
    assert_eq!((third.count(first), third.count(last)), (0, 1));
    assert_eq!(aside, BTreeSet::from([*first]));
    // One more is not a file of this version.
    let more = String::from_utf8(bytes).unwrap();
    let entry = format!("\"{}\":1,", name(1));
    let more = more.replacen("\"events\":{", &format!("\"events\":{{{entry}"), 1);
    assert_eq!(
        Tried::parse(more.as_bytes()),
        Err(StateError::BadField("events"))
    );
}

// REQ-NFR-008 (FORMATS section 6): the names of the commits are sorted, distinct, and at most 10,000.
#[test]
fn the_names_of_the_decided_commits_are_checked() {
    let parse = |names: &[String]| {
        let names: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
        let names = names.join(",");
        let text = format!("{{\"decided\":[{names}],\"events\":{{}},\"t\":\"tried\",\"v\":1}}");
        Tried::parse(text.as_bytes()).map(|parsed| match parsed {
            Parsed::Known(tried) => {
                assert_eq!(tried.encode().unwrap(), text.as_bytes());
                tried
            }
            Parsed::Newer => panic!("{text}"),
        })
    };
    let of = |numbers: std::ops::Range<u64>| -> Vec<String> {
        numbers.map(|n| name(n).to_string()).collect()
    };
    let two = parse(&of(1..3)).unwrap();
    assert!(two.is_decided(&name(1)) && two.is_decided(&name(2)) && !two.is_decided(&name(3)));
    assert_eq!(two.count(&name(1)), 0);
    assert!(parse(&of(0..10_000)).is_ok());
    let turned: Vec<String> = of(1..3).into_iter().rev().collect();
    let twice = [of(1..2), of(1..2)].concat();
    for names in [of(0..10_001), turned, twice, vec!["x".to_string()]] {
        assert_eq!(parse(&names), Err(StateError::BadField("decided")));
    }
    for other in ["", "\"decided\":{},", "\"decided\":[1],"] {
        let text = format!("{{{other}\"events\":{{}},\"t\":\"tried\",\"v\":1}}");
        let refused = Tried::parse(text.as_bytes());
        assert_eq!(refused, Err(StateError::BadField("decided")), "{other}");
    }
    // One whose event is gone is dropped, and so is one that failed.
    let (after, _) = two.after(&names([]), &names([2, 3]));
    assert!(!after.is_decided(&name(1)) && after.is_decided(&name(2)));
    let (after, _) = two.after(&names([2]), &names([1, 2]));
    assert!(after.is_decided(&name(1)) && !after.is_decided(&name(2)));
}
