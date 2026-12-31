//! What the events of a session say together.

use register_core::drain::{Parsed, SessionState, StateError};
use register_core::event::{self, Phase};

use crate::events::{ONE, TWO, path, session, time};
use crate::support::{Rng, check};

fn at(at: u64, phase: Phase, transcript: &str, cwd: &str) -> event::Session {
    event::Session {
        transcript: path(transcript),
        cwd: path(cwd),
        ..session(at, ONE, phase)
    }
}

fn fold(events: &[event::Session]) -> SessionState {
    SessionState::fold(None, events).unwrap()
}

// REQ-CAPTURE-009 (FORMATS section 6): one row for each key of the state.
#[test]
fn a_state_has_what_the_events_say_together() {
    let state = fold(&[
        at(20, Phase::Stop, "/t/b", "/w/b"),
        at(10, Phase::Start, "/t/c", "/w/a"),
        at(20, Phase::Start, "/t/a", "/w/b"),
    ]);
    assert_eq!(state.session().as_str(), ONE);
    assert_eq!((state.first(), state.last()), (time(10), time(20)));
    // Of two events in one second a stop comes after a start.
    assert_eq!(state.phase(), Phase::Stop);
    assert!(state.is_open());
    assert_eq!(state.transcript().as_str(), "/t/a");
    let directories: Vec<&str> = state.directories().map(|path| path.as_str()).collect();
    assert_eq!(directories, ["/w/a", "/w/b"]);
    assert!(!state.has_more_directories());
}

// REQ-CAPTURE-004, REQ-PRIV-004 (FORMATS section 6): one event is enough, whenever it was, and a file without the key is that
// of an older version.
#[test]
fn a_session_was_outside_once_an_event_said_so() {
    let event = |seconds, is_outside| event::Session {
        is_outside,
        ..at(seconds, Phase::Stop, "/t", "/w")
    };
    for (said, expected) in [
        ([false, false, false], false),
        ([true, false, false], true),
        ([false, true, false], true),
        ([false, false, true], true),
    ] {
        let events: Vec<_> = (5..).zip(said).map(|(at, is)| event(at, is)).collect();
        let state = fold(&events);
        assert_eq!(state.is_outside(), expected, "{said:?}");
        let bytes = state.encode().unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert_eq!(text.contains("\"outside\":true"), expected, "{text}");
        assert_eq!(text.contains("outside"), expected, "{text}");
        assert_eq!(SessionState::parse(&bytes), Ok(Parsed::Known(state)));
    }
}

// REQ-CAPTURE-009: a session is open unless its latest event is the end.
#[test]
fn the_latest_event_says_whether_a_session_is_open() {
    use Phase::{End, Start, Stop};
    let cases: &[(&[(u64, Phase)], bool)] = &[
        (&[(1, Start)], true),
        (&[(1, Start), (2, Stop)], true),
        (&[(1, Start), (2, End)], false),
        (&[(1, End), (2, Start)], true),
        (&[(1, End), (2, Stop)], true),
        (&[(2, End), (2, Start), (2, Stop)], false),
        (&[(3, End), (2, Start)], false),
    ];
    for (events, is_open) in cases {
        let events = events.iter();
        let events: Vec<_> = events
            .map(|(at, phase)| session(*at, ONE, *phase))
            .collect();
        assert_eq!(fold(&events).is_open(), *is_open, "{events:?}");
    }
}

// REQ-CAPTURE-009
#[test]
fn events_of_another_session_change_nothing() {
    let one = fold(&[session(5, ONE, Phase::Start)]);
    let other = session(9, TWO, Phase::End);
    assert_eq!(
        SessionState::fold(Some(one.clone()), [&other]),
        Some(one.clone())
    );
    assert_eq!(SessionState::fold(Some(one.clone()), []), Some(one));
    assert_eq!(SessionState::fold(None, []), None);
}

// REQ-CAPTURE-009: 64 directories, and a mark when there was another one.
#[test]
fn the_directories_have_a_limit() {
    let events = |count: usize| -> Vec<event::Session> {
        let directory = |n| at(5, Phase::Stop, "/t", &format!("/w/{n:02}"));
        (0..count).rev().map(directory).collect()
    };
    let most = fold(&events(64));
    assert_eq!(
        (most.directories().count(), most.has_more_directories()),
        (64, false)
    );
    let more = fold(&events(65));
    assert_eq!(
        (more.directories().count(), more.has_more_directories()),
        (64, true)
    );
    assert!(more.directories().eq(most.directories()));
    // The mark stays, and it means what it says: a list that is not full has none.
    let bytes = more.encode().unwrap();
    assert_eq!(SessionState::parse(&bytes), Ok(Parsed::Known(more)));
    let one = fold(&events(1)).encode().unwrap();
    let marked = String::from_utf8(one).unwrap().replace("false", "true");
    let refused = SessionState::parse(marked.as_bytes());
    assert_eq!(refused, Err(StateError::BadField("more")));
}

// REQ-NFR-008: paths as long as an event can have are written and read.
#[test]
fn a_state_with_the_longest_paths_has_a_file() {
    let long = |n: usize| format!("/{n:02}{}", "\u{1}".repeat(10_000));
    let events: Vec<event::Session> = (0..70)
        .map(|n| at(5, Phase::Stop, "/t", &long(n)))
        .collect();
    let state = fold(&events);
    let bytes = state.encode().unwrap();
    assert!(bytes.len() > 64 * 60_000);
    assert_eq!(SessionState::parse(&bytes), Ok(Parsed::Known(state)));
}

// REQ-NFR-008: what the vectors do not have.
#[test]
fn a_state_that_no_events_make_is_refused() {
    let text = String::from_utf8(fold(&[at(5, Phase::Stop, "/t", "/w")]).encode().unwrap());
    let text = text.unwrap();
    let cases = [
        ("\"/w\"", "\"w\"", "dirs"),
        ("[\"/w\"]", "[]", "dirs"),
        ("[\"/w\"]", "{}", "dirs"),
        ("\"/t\"", "\"t\"", "transcript"),
        ("\"stop\"", "\"pause\"", "phase"),
        (
            "\"transcript_at\":5",
            "\"transcript_at\":4",
            "transcript_at",
        ),
        (
            "\"transcript_at\":5",
            "\"transcript_at\":6",
            "transcript_at",
        ),
        ("\"first\":5", "\"first\":6", "first"),
        ("\"first\":5", "\"first\":99999999999999", "first"),
        ("\"native\":\"one\"", "\"native\":\"\"", "native"),
        // The colon would make another key.
        ("\"native\":\"one\"", "\"native\":\"o:ne\"", "native"),
        ("\"claude-code\"", "\"Claude\"", "provider"),
        ("false", "0", "more"),
    ];
    for (from, to, key) in cases {
        assert!(text.contains(from), "{from}");
        let bytes = text.replace(from, to).into_bytes();
        assert_eq!(
            SessionState::parse(&bytes),
            Err(StateError::BadField(key)),
            "{to}"
        );
    }
}

fn some_events(rng: &mut Rng, size: usize) -> Vec<event::Session> {
    let phases = [Phase::Start, Phase::Stop, Phase::End];
    let one = |rng: &mut Rng| {
        let (transcript, cwd) = (rng.below(4), rng.below(90));
        let phase = *rng.pick(&phases);
        let times = 1 + rng.below(6) as u64;
        let (transcript, cwd) = (format!("/t/{transcript}"), format!("/w/{cwd:02}"));
        event::Session {
            is_outside: rng.below(40) == 0,
            ..at(times, phase, &transcript, &cwd)
        }
    };
    (0..size).map(|_| one(rng)).collect()
}

// REQ-CAPTURE-009: the state is the same for any order in which two drains see the events, as long as each event is
// seen, and applying a batch twice changes nothing.
#[test]
fn neither_the_order_nor_a_repeat_matters() {
    let case = |rng: &mut Rng, size| {
        let events = some_events(rng, size);
        let mut turned = events.clone();
        for index in (1..turned.len()).rev() {
            turned.swap(index, rng.below(index + 1));
        }
        let cut = rng.below(turned.len() + 1);
        (events, turned, cut)
    };
    check(4000, 120, case, |(events, turned, cut)| {
        let whole = fold(events);
        let (first, second) = turned.split_at(*cut);
        // The state goes through its file between the two drains.
        let between = SessionState::fold(None, first).map(|state| {
            match SessionState::parse(&state.encode().unwrap()) {
                Ok(Parsed::Known(read)) => read,
                other => panic!("{other:?}"),
            }
        });
        let split = SessionState::fold(between, second).unwrap();
        let again = SessionState::fold(Some(split.clone()), second).unwrap();
        let repeated = SessionState::fold(Some(whole.clone()), turned).unwrap();
        split == whole && again == whole && repeated == whole
    });
}

// ARCHITECTURE section 5.2, "Decided again": a session of which only markers told is silent, however many they are.
#[test]
fn a_session_is_silent_while_it_only_began() {
    for (events, is_silent) in [
        (&[(5, Phase::Start)][..], true),
        (&[(5, Phase::Start), (6, Phase::Start)], true),
        (&[(5, Phase::Stop), (6, Phase::Start)], true),
        (&[(5, Phase::Stop)], false),
        (&[(5, Phase::End)], false),
        (&[(5, Phase::Start), (6, Phase::Stop)], false),
        (&[(5, Phase::Start), (5, Phase::Stop)], false),
    ] {
        let events = events.iter();
        let events: Vec<_> = events
            .map(|(at, phase)| session(*at, ONE, *phase))
            .collect();
        assert_eq!(fold(&events).is_silent(), is_silent, "{events:?}");
    }
}

// model: SessionEvidence.OnlyKnownChildEnds, SessionEvidence.EveryCaseIsDecided
// REQ-CAPTURE-009. A child-end can neither invent a session nor carry a working directory over from its parent.
#[test]
fn only_the_current_child_can_be_ended() {
    use register_core::event::{Body, Event};

    let mut end = at(11, Phase::ChildEnd, "/t/sub", "/else");
    end.session = crate::events::key("claude-code:one.sub");
    assert_eq!(SessionState::fold(None, [&end]), None);
    let child = |when, file| {
        let mut entry = at(when, Phase::Start, file, "/w");
        entry.session = end.session.clone();
        fold(&[entry])
    };
    for before in [
        child(12, "/t/sub"),
        child(10, "/t/other"),
        fold(&[at(10, Phase::Start, "/t/sub", "/w")]),
    ] {
        assert_eq!(
            SessionState::fold(Some(before.clone()), [&end]),
            Some(before)
        );
    }
    let ended = SessionState::fold(Some(child(10, "/t/sub")), [&end, &end]).unwrap();
    assert_eq!(ended.phase(), Phase::End);
    assert_eq!((ended.first(), ended.last()), (time(10), time(11)));
    assert_eq!(
        ended.directories().cloned().collect::<Vec<_>>(),
        [path("/w")]
    );

    let event = Event::new(Body::Session(end.clone())).unwrap();
    let text = std::str::from_utf8(event.encode()).unwrap();
    assert!(text.contains(r#""t":"child-end""#), "{text}");
    assert_eq!(
        event::parse(event.encode()).unwrap(),
        event::Parsed::Known(event.clone())
    );
    for wrong in [
        text.replace(r#""phase":"end""#, r#""phase":"stop""#),
        text.replace(r#""phase":"end""#, r#""outside":true,"phase":"end""#),
        text.replace(r#""phase":"end""#, r#""outside":false,"phase":"end""#),
        text.replace("claude-code", "unknown"),
        text.replace("one.sub", "one"),
        text.replace("/t/sub", "relative"),
    ] {
        assert!(event::parse(wrong.as_bytes()).is_err(), "{wrong}");
    }
    let later = text.replace(r#""v":1"#, r#""v":2"#);
    assert_eq!(event::parse(later.as_bytes()), Ok(event::Parsed::Newer));
    end.is_outside = true;
    assert!(Event::new(Body::Session(end)).is_err());
}
