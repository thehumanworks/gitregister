//! How often an event may fail.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::{Parsed, StateError, Tried};
use register_core::event::EventName;
use register_core::ids::Time;
use register_kernel::limits::MAX_TIME;

use crate::events::{name, time};

fn names(numbers: impl IntoIterator<Item = u64>) -> BTreeSet<EventName> {
    numbers.into_iter().map(name).collect()
}

// REQ-CAPTURE-008: tried again by the next two drains, then set aside.
// model: Drain.OnlyFailuresCount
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

/// Notes about these events, each with the time.
fn notes(events: impl IntoIterator<Item = u64>, at: u64) -> BTreeMap<EventName, Time> {
    let events = events.into_iter();
    events.map(|event| (name(event), time(at))).collect()
}

fn read(text: &str) -> Result<Tried, StateError> {
    Tried::parse(text.as_bytes()).map(|parsed| match parsed {
        Parsed::Known(tried) => tried,
        Parsed::Newer => panic!("{text}"),
    })
}

// REQ-LINEAGE-001, REQ-NFR-008 (FORMATS section 6): when a drain first found that nothing reaches a commit. A file without such
// notes has the bytes that it had before there were any, and no more than 10,000 are read.
#[test]
fn the_notes_about_unreached_commits_are_checked() {
    let of =
        |notes: &str| format!("{{\"decided\":[],\"events\":{{}},\"t\":\"tried\"{notes},\"v\":1}}");
    let none = Tried::new().with_unreached(BTreeMap::new());
    assert_eq!(none.encode().unwrap(), of("").as_bytes());
    let two = Tried::new().with_unreached(notes([1, 2], 70));
    let (one, next) = (name(1), name(2));
    let text = of(&format!(",\"unreached\":{{\"{one}\":70,\"{next}\":70}}"));
    assert_eq!(two.encode().unwrap(), text.as_bytes());
    assert_eq!(read(&text), Ok(two.clone()));
    assert_eq!(two.unreached(), &notes([1, 2], 70));

    let entries = |count: u64| {
        let entries = (0..count).map(|n| format!("\"{}\":{MAX_TIME}", name(n)));
        let entries = entries.collect::<Vec<_>>().join(",");
        of(&format!(",\"unreached\":{{{entries}}}"))
    };
    let most = read(&entries(10_000)).unwrap();
    assert_eq!(most.unreached().len(), 10_000);
    assert_eq!(most.encode().unwrap(), entries(10_000).as_bytes());
    let wrong = [
        entries(10_001),
        entries(0),
        of(&format!(",\"unreached\":{{\"{one}\":{}}}", MAX_TIME + 1)),
        of(&format!(",\"unreached\":{{\"{one}\":\"5\"}}")),
        of(",\"unreached\":{\"x\":5}"),
        of(&format!(",\"unreached\":[\"{one}\"]")),
    ];
    for text in wrong {
        let refused = read(&text);
        assert_eq!(
            refused,
            Err(StateError::BadField("unreached")),
            "{text:.200}"
        );
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-008: a note goes with its event, also when that is set aside, and stays when it fails.
#[test]
fn a_note_goes_with_its_event() {
    let mut tried = Tried::new().with_unreached(notes([1, 2, 3], 70));
    for _ in 0..2 {
        (tried, _) = tried.after(&names([2]), &names([1, 2]));
        assert_eq!(tried.unreached(), &notes([1, 2], 70));
        assert!(tried.names(&name(1)) && !tried.names(&name(3)));
    }
    let (tried, aside) = tried.after(&names([2]), &names([1, 2]));
    assert_eq!(aside, names([2]));
    assert_eq!(tried.unreached(), &notes([1], 70));
}

// REQ-CAPTURE-008: an event is known by a count, by its name among those that wait, or by a note.
#[test]
fn what_is_said_of_an_event_is_known() {
    let waits = format!(
        "{{\"decided\":[\"{}\"],\"events\":{{\"{}\":1}},\"t\":\"tried\",\"v\":1}}",
        name(1),
        name(2)
    );
    let tried = read(&waits).unwrap().with_unreached(notes([3], 70));
    let known = [1, 2, 3, 4].map(|n| tried.names(&name(n)));
    assert_eq!(known, [true, true, true, false]);
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): the event is kept for less than 60 seconds after the note, and a time that is still
// to come counts as now.
#[test]
fn a_note_counts_for_a_minute() {
    let tried = Tried::new().with_unreached(notes([1], 1000));
    for (now, awaits) in [
        (0, true),
        (999, true),
        (1000, true),
        (1059, true),
        (1060, false),
        (9999, false),
    ] {
        assert_eq!(tried.awaits_pair(&name(1), time(now)), awaits, "{now}");
        assert!(!tried.awaits_pair(&name(2), time(now)), "{now}");
    }
}

// REQ-NFR-008: however much the file says, it can be written, and says nothing wrong: of a commit whose note has no place it says
// nothing. The oldest have one first.
#[test]
fn the_notes_leave_room_for_the_rest() {
    let of = |from: u64| (0..10_000).map(move |n| u64::MAX - from - n);
    let events: Vec<String> = of(0).rev().map(|n| format!("\"{}\":2", name(n))).collect();
    let decided: Vec<String> = of(0).rev().map(|n| format!("\"{}\"", name(n))).collect();
    let (events, decided) = (events.join(","), decided.join(","));
    let full =
        format!("{{\"decided\":[{decided}],\"events\":{{{events}}},\"t\":\"tried\",\"v\":1}}");
    let all = notes(of(10_000), MAX_TIME);
    let both = read(&full).unwrap().with_unreached(all.clone());
    let count = both.unreached().len();
    assert!((3_000..10_000).contains(&count), "{count}");
    assert!(both.unreached().iter().eq(all.iter().take(count)));
    let bytes = both.encode().unwrap();
    assert!(
        bytes.len() <= 1 << 20 && bytes.len() > (1 << 20) - 200,
        "{}",
        bytes.len()
    );
    assert_eq!(Tried::parse(&bytes), Ok(Parsed::Known(both.clone())));

    // Failures that are counted afterwards take their places from the notes.
    let waiting = format!("{{\"decided\":[{decided}],\"events\":{{}},\"t\":\"tried\",\"v\":1}}");
    let some = read(&waiting).unwrap().with_unreached(all.clone());
    assert_eq!(some.unreached(), &all);
    let failed = names(of(20_000));
    let present = names(of(0).chain(of(10_000)).chain(of(20_000)));
    let (after, _) = some.after(&failed, &present);
    assert_eq!(after.count(failed.last().unwrap()), 1);
    assert_eq!(after.unreached(), both.unreached());
    assert!(after.encode().is_some());
}

// REQ-CAPTURE-008, REQ-NFR-007, REQ-NFR-008. One observation of a silent session is bound to
// both the decision it can wake and the exact state that identifies its transcript.
// model: Watching.TypeOK, Watching.UnknownStays
#[test]
fn observations_of_a_decision_have_one_encoding() {
    let (event, other) = (name(1), name(2));
    let (state, files) = ("a".repeat(64), "b".repeat(64));
    let row = |n: u8| format!(r#"["{event}","{n:064x}",["{state}","{files}"]]"#);
    let text = |rows: Vec<String>| {
        let rows = rows.join(",");
        format!(
            r#"{{"decided":["{event}"],"events":{{"{other}":2}},"t":"tried","v":2,"watch":[{rows}]}}"#
        )
    };
    for n in 1..=64 {
        let bytes = text((0..n).map(row).collect());
        let tried = read(&bytes).unwrap();
        assert_eq!(tried.count(&other), 2);
        assert_eq!(tried.encode().unwrap(), bytes.as_bytes());
    }
    let bytes = text(vec![row(1)]);
    for bad in [
        text(vec![]),
        text(vec![row(2), row(1)]),
        text(vec![row(1), row(1)]),
        text(vec![row(1), row(1).replace(&files, &state)]),
        text((0..65).map(row).collect()),
        text(vec![row(1).replace(&event.to_string(), &other.to_string())]),
        bytes.replace(&state, "bad"),
        bytes.replace(&files, &files.to_uppercase()),
        bytes.replace(&format!("{:064x}", 1), "codex:1"),
        text(vec!["true".to_string()]),
        bytes.replace("\"v\":2", "\"v\":1"),
        bytes.replace("\"watch\"", "\"other\""),
        format!(r#"{{"decided":["{event}"],"events":{{}},"t":"tried","v":2}}"#),
    ] {
        assert!(Tried::parse(bad.as_bytes()).is_err(), "{bad}");
    }
    assert_eq!(
        Tried::parse(bytes.replace("\"v\":2", "\"v\":3").as_bytes()),
        Ok(Parsed::Newer)
    );
    assert_eq!(
        Tried::parse(br#"{"t":"session-state","v":2}"#),
        Ok(Parsed::Newer)
    );
}

// REQ-CAPTURE-008, REQ-PRIV-004. No unrelated failure is pardoned by import, removal or a change of filesystem.
// model: Watching.RetryCountStays, Watching.NoPrivateEvidence
#[test]
fn forgetting_a_watch_keeps_unrelated_failures() {
    use register_core::ids::SessionId;
    let (event, other) = (name(1), name(2));
    let (a, b, c) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
    let bytes = format!(
        r#"{{"decided":["{event}"],"events":{{"{other}":2}},"t":"tried","v":2,"watch":[["{event}","{a}",["{b}","{c}"]]]}}"#
    );
    let tried = read(&bytes).unwrap();
    assert_eq!(tried.after(&names([]), &names([1, 2])).0, tried);
    assert_eq!(
        tried.without_watches(&BTreeSet::from([SessionId::new(&b).unwrap()])),
        None
    );
    let purged = tried
        .without_watches(&BTreeSet::from([SessionId::new(&a).unwrap()]))
        .unwrap();
    for after in [
        purged,
        tried.with_news().unwrap(),
        tried.after(&names([]), &names([2])).0,
    ] {
        assert_eq!(after.count(&other), 2);
        assert_eq!(
            String::from_utf8(after.encode().unwrap()).unwrap(),
            format!(r#"{{"decided":[],"events":{{"{other}":2}},"t":"tried","v":1}}"#)
        );
    }
}
