//! Drains on a filesystem without locks (DECISIONS D41): each announces itself in `state/drains/` and gives way to another.

use std::fs;
use std::rc::Rc;

use register_core::event::Phase;
use register_core::json::Json;

use super::{CLAUDE, CLAUDE_ID, claude, name, said};
use crate::Fixture;
use crate::disturbed::Disturbed;

const HOUR: u64 = 3_600_000_000_000;

fn machine(fixture: &Fixture) -> Disturbed {
    let mut machine = Disturbed::new(&fixture.code);
    machine.without_locks = true;
    machine
}

impl Fixture {
    /// What the file of another drain is, which began this long before the clock of the test.
    fn announce(&self, age: u64) -> String {
        let began = Disturbed::new(&self.code).now - age;
        let path = format!(
            "{}/state/drains/{began:020}-0011223344556677",
            self.register()
        );
        crate::write(&path, b"");
        path
    }
}

// REQ-STORE-007, REQ-CAPTURE-009: a drain is at the end of a turn of a session when its end arrives, and the hook of that starts
// another drain. If both worked, the first one would write its older state over that of the second, whose event is gone.
#[test]
fn a_second_drain_gives_way_without_locks() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.queue(1, said(Phase::Stop, &session, &transcript));
    let mut first = machine(&fixture);
    let of = Rc::clone(&fixture);
    let ended = claude(CLAUDE_ID);
    let mut is_done = false;
    first.meanwhile = Some(Box::new(move || {
        if std::mem::replace(&mut is_done, true) {
            return;
        }
        of.queue(2, said(Phase::End, &ended, &of.of_agent("p/s.jsonl")));
        let mut second = machine(&of);
        of.drain_with(&mut second);
        assert_eq!(second.git.iter().find(|one| one.contains("Store")), None);
        assert_eq!(of.queued(), [name(1), name(2)]);
        assert_eq!(of.names("state/drains").len(), 1);
    }));
    fixture.drain_with(&mut first);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert_eq!(fixture.stored(&session), [CLAUDE]);
    let id = session.id();
    let state = format!("{}/state/sessions/{}", fixture.register(), id.as_str());
    let state = fs::read_to_string(state).unwrap();
    assert!(state.contains("\"phase\":\"end\""), "{state}");
    assert_eq!(fixture.names("state/drains"), [""; 0]);
}

// REQ-CAPTURE-009: of two that announce themselves at the same moment each sees the other one. What one does, both do.
#[test]
fn two_drains_that_begin_together_both_give_way() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let mut first = machine(&fixture);
    let of = Rc::clone(&fixture);
    first.announced = Some(Box::new(move || {
        of.announce(0);
    }));
    let before = fixture.states();
    fixture.drain_with(&mut first);
    assert_eq!((fixture.refs(), fixture.log()), Default::default());
    assert_eq!(
        (fixture.queued(), fixture.states()),
        (vec![name(1)], before)
    );
    // Only the file of the other one is left.
    let left = fixture.names("state/drains");
    assert!(
        left.len() == 1 && left[0].ends_with("-0011223344556677"),
        "{left:?}"
    );
}

// REQ-CAPTURE-009: a drain that was killed is in the way for an hour.
#[test]
fn the_file_of_a_killed_drain_goes_by_its_age() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    let young = fixture.announce(HOUR);
    fixture.drain_with(&mut machine(&fixture));
    assert_eq!(fixture.refs(), "");
    fs::remove_file(young).unwrap();
    fixture.announce(HOUR + 1);
    fixture.announce(30 * HOUR);
    fixture.drain_with(&mut machine(&fixture));
    assert_eq!(fixture.stored(&session), [CLAUDE]);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert_eq!(fixture.names("state/drains"), [""; 0]);
}

// REQ-CAPTURE-009: also a drain that fails takes its file away.
#[test]
fn a_drain_that_fails_is_no_longer_announced() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let mut machine = machine(&fixture);
    machine.unwritten = Some("/state/tried");
    machine.refuses = Some("fast-import");
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.queued(), [name(1)]);
    assert!(!fixture.log().is_empty());
    assert_eq!(fixture.names("state/drains"), [""; 0]);
}

// REQ-CAPTURE-009: with locks nothing is announced.
#[test]
fn with_locks_nothing_is_announced() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    fixture.drain();
    assert_eq!(fixture.queued(), [""; 0]);
    assert!(!fs::exists(format!("{}/state/drains", fixture.register())).unwrap());
}

// REQ-QUERY-009: `status` says how long a drain seems to run, as long as it can be one.
#[test]
fn status_tells_of_a_drain_that_seems_to_run() {
    let fixture = Fixture::with_store("sha1");
    let told = || {
        let ran = crate::run_on(&["status"], &mut machine(&fixture));
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let line = ran.out.lines().find(|line| line.contains("a drain"));
        line.map(|line| line.trim().to_string())
    };
    // The key is there in any case (FORMATS section 8).
    let running = || {
        let drain = crate::run_on(&["status", "--json"], &mut machine(&fixture)).json();
        let drain = drain.get("drain").cloned().unwrap();
        (drain != Json::Null).then(|| drain.get("runningSeconds").and_then(Json::as_u64).unwrap())
    };
    assert_eq!((told(), running()), (None, None));
    let minute = HOUR / 60;
    for (age, expected) in [
        (0, Some("less than a minute")),
        (minute, Some("1 minute")),
        (HOUR, Some("60 minutes")),
        (HOUR + 1, None),
    ] {
        let path = fixture.announce(age);
        let line = expected.map(|time| format!("a drain seems to have been running for {time}"));
        assert_eq!(told(), line);
        let seconds = expected.map(|_| age / 1_000_000_000);
        assert_eq!(running(), seconds);
        assert!(fs::exists(&path).unwrap());
        fs::remove_file(path).unwrap();
    }
}
