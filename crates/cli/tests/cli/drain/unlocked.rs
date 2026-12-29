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
// model: Announce.NoTwoFoldAtOnce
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
// model: Announce.WhoGivesWayTouchesNothing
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
// model: Announce.AKilledDrainIsInTheWayForAnHour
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
// model: Announce.NoFileWithoutItsDrain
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
        let line = expected.map(|time| {
            format!("a drain or another gitregister command seems to have been running for {time}")
        });
        assert_eq!(told(), line);
        let seconds = expected.map(|_| age / 1_000_000_000);
        assert_eq!(running(), seconds);
        assert!(fs::exists(&path).unwrap());
        fs::remove_file(path).unwrap();
    }
}

// REQ-CAPTURE-009, REQ-STORE-007. Model's Slept trace. Git has already made its objects and the
// directory is taken away before the first drain can replace its state.
// model: Announce.NoTwoFoldAtOnce
// model: Announce.NoEventIsLost
#[test]
fn a_drain_that_was_taken_over_replaces_nothing() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.queue(1, said(Phase::Stop, &session, &transcript));
    let mut first = machine(&fixture);
    let of = Rc::clone(&fixture);
    let state = format!(
        "{}/state/sessions/{}",
        fixture.register(),
        session.id().as_str()
    );
    let phase = || {
        fs::read_to_string(&state)
            .unwrap()
            .contains("\"phase\":\"end\"")
    };
    let when = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    first.now = when;
    let reached = Rc::new(std::cell::Cell::new(false));
    let ran = Rc::clone(&reached);
    first.before_git = Some(Box::new(move |args| {
        if !args.contains(&"update-ref") || ran.replace(true) {
            return;
        }
        of.queue(2, said(Phase::End, &session, &transcript));
        let mut second = machine(&of);
        second.now = when + 61 * HOUR / 60;
        of.drain_with(&mut second);
        assert!(of.queued().is_empty());
    }));
    fixture.drain_with(&mut first);
    assert!(reached.get());
    assert!(phase(), "the first drain wrote over the end of the session");
    assert!(fixture.queued().is_empty());
    assert!(fixture.names("state/drains").is_empty());
    assert!(fixture.log().contains("drain-write"));
}

// REQ-STORE-007, REQ-CAPTURE-009. No state changes beside a drain that stays. The only writes are the
// announcement itself and its retirement. A drain that ends during the wait lets repair continue.
// model: Announce.WhoGivesWayTouchesNothing
// model: Announce.WhatWasSetAsideComesBack
#[test]
fn a_repair_waits_for_the_first_drain_before_putting_events_back() {
    let fixture = Fixture::with_store("sha1");
    let directory = format!("{}/state/drains", fixture.register());
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    let session = claude(CLAUDE_ID);
    fixture.stop(1, &session, &transcript);
    let event = name(1);
    let queue = format!("{}/events", fixture.register());
    fs::create_dir_all(format!("{queue}/failed")).unwrap();
    fs::rename(
        format!("{queue}/{event}"),
        format!("{queue}/failed/{event}"),
    )
    .unwrap();
    let path = fixture.announce(0);
    crate::write(&fixture.layout().lock(), b"");
    let before = fixture.everything();
    let mut held = machine(&fixture);
    held.drains = true;

    let ran = crate::run_on(&["repair"], &mut held);
    assert_eq!(ran.status, 2, "{ran:?}");
    assert!(
        ran.err.contains("another gitregister") && ran.err.contains("repair --nothing-running"),
        "{ran:?}"
    );
    assert!(held.pauses >= 199);
    assert_eq!(fixture.everything(), before);
    let mut released = machine(&fixture);
    released.drains = true;

    let mut gone = false;
    released.instead_of_pause = Some(Box::new(move || {
        if !std::mem::replace(&mut gone, true) {
            fs::remove_file(&path).unwrap();
        }
    }));
    let ran = crate::run_on(&["repair"], &mut released);
    assert_eq!(ran.status, 0, "{ran:?}");
    assert!((1..199).contains(&released.pauses));
    assert_eq!(fixture.stored(&session), [CLAUDE]);
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
    assert!(fixture.queued().is_empty());
}

// REQ-STORE-007. An unexpected directory cannot be treated as a successful removal.
// model: Announce.AKilledDrainIsInTheWayForAnHour
#[test]
fn an_old_announcement_that_stays_keeps_a_drain_out() {
    let fixture = Fixture::with_store("sha1");
    let path = format!("{}/state/drains/stuck", fixture.register());
    fs::create_dir_all(format!("{path}/another-directory")).unwrap();
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let mut drain = machine(&fixture);
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_nanos(drain.now - HOUR - 1);
    fs::File::open(&path).unwrap().set_modified(time).unwrap();
    fixture.drain_with(&mut drain);
    assert_eq!(fixture.queued(), [name(1)]);
    assert_eq!(fixture.names("state/drains"), ["stuck"]);
    for command in ["status", "doctor"] {
        let mut reading = machine(&fixture);
        reading.runs = true;
        let ran = crate::run_on(&[command], &mut reading);
        assert!(
            ran.out.contains(&path) || ran.err.contains(&path),
            "{ran:?}"
        );
    }
}

mod schedules;

// REQ-STORE-007, REQ-CAPTURE-009. Run a second or third drain inside another at any Host call.
// model: Announce.WhoWritesHasSeenWhatIsThere
// model: Announce.NoEventIsLost
// model: Announce.EveryEventIsTaken
// model: Announce.ADrainEnds
#[test]
fn drains_without_locks_in_any_order_lose_no_event() {
    let cases = std::env::var("GITREGISTER_ANNOUNCE_CASES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(500);
    for seed in 0..cases {
        schedules::run(seed);
    }
}

// REQ-CAPTURE-009, REQ-PRIV-004, REQ-STORE-007. The hooks publish two different events and pause
// replaces one common file. Force both writers past the check before either can publish. The host
// unit test forces Unsupported at the file operation itself, before either writer drops its probe.
#[test]
fn two_hooks_and_two_pauses_at_once_lose_no_write() {
    use crate::machines::{Writes, watched};
    use std::sync::mpsc::{Receiver, Sender, channel};
    let fixture = Fixture::with_store("sha1");
    let paused = format!("{}/state/paused", fixture.register());
    let code = &fixture.code;
    let pair = |args: &[&str]| {
        let write = |arrived: Sender<()>, other: Receiver<()>| {
            let mut machine = watched(crate::real(code));
            machine.without_locks = true;
            machine.writes = Writes::Kept;
            let mut waited = false;
            machine.before_write = Some(Box::new(move || {
                if !std::mem::replace(&mut waited, true) {
                    arrived.send(()).unwrap();
                    other
                        .recv_timeout(std::time::Duration::from_secs(30))
                        .unwrap();
                }
            }));
            let ran = crate::run_on(args, &mut machine);
            assert_eq!(ran.status, 0, "{ran:?}");
            assert!(ran.err.is_empty(), "{ran:?}");
        };
        std::thread::scope(|scope| {
            let (a, from_a) = channel();
            let (b, from_b) = channel();
            let one = scope.spawn(move || write(a, from_b));
            write(b, from_a);
            one.join().unwrap();
        });
    };
    for n in 1..=200 {
        pair(&["hook", "pre-push", "origin", "x"]);
        assert_eq!(fixture.queued().len(), n * 2, "pair {n}: {}", fixture.log());
        pair(&["pause"]);
        fs::remove_file(&paused).unwrap();
    }
    assert_eq!(fixture.log(), "");
}

// REQ-STORE-007. Leave the young temporary of each writer alone. Only the old ones in a drain's places go.
#[test]
fn repair_removes_old_temporaries_of_drains_and_hooks() {
    let fixture = Fixture::with_store("sha1");
    let mut left = Vec::new();
    for relative in [
        "state",
        "events",
        "state/sessions",
        "state/facts",
        "state/captured",
        "events/failed",
    ] {
        let base = format!("{}/{relative}/.gitregister.tmp.23", fixture.register());
        for n in [1, 2] {
            crate::write(&format!("{base}.{n}"), b"interrupted");
        }
        fs::File::open(format!("{base}.1"))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        left.push(base);
    }
    let ran = crate::run_on(&["repair"], crate::real(&fixture.code));
    assert_eq!(ran.status, 0, "{ran:?}");
    for base in left {
        assert!(!fs::exists(format!("{base}.1")).unwrap(), "{base}");
        assert_eq!(fs::read(format!("{base}.2")).unwrap(), b"interrupted");
    }
}
