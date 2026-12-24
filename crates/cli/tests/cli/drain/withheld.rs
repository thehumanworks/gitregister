//! What holds a commit up or stops a drain, so that nothing is decided for good from half of what there is.

use std::cell::Cell;
use std::fs;
use std::rc::Rc;

use register_core::event::{Event, Phase};

use super::commits::{BEGIN, link};
use super::waiting::{DAY, at, behind};
use super::{CLAUDE, CLAUDE_ID, CODEX, CODEX_ID, claude, codex, name, spoke};
use crate::Fixture;
use crate::disturbed::{Disturbed, Fault};

// REQ-LINK-008, REQ-CAPTURE-008: the event of the session is tried again, and the commit is not decided before that is over.
#[test]
fn a_commit_waits_for_a_transcript_that_is_missing() {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(60, &["beds/north.txt"]);
    let session = claude(CLAUDE_ID);
    let transcript = fixture.of_agent("p/s.jsonl");
    fixture.queue_commit(1, 60, &commit);
    fixture.stop(2, &session, &transcript);
    // The day of the commit is over, so nothing else holds it up.
    for _ in 0..2 {
        fixture.drain_with(&mut at(&fixture, 2 * DAY));
        assert_eq!(fixture.queued(), [name(1), name(2)]);
    }
    fixture.place("p/s.jsonl", fixture.told(CLAUDE, &commit));
    fixture.drain_with(&mut at(&fixture, 2 * DAY));
    assert_eq!(fixture.queued(), [""; 0]);
    let expected = link(session, "assisted", &["files:1"]);
    assert_eq!(fixture.links(&commit), [expected]);
}

// REQ-LINK-008, REQ-QUERY-006: which sessions there are says a directory. When it cannot be listed, or has more names than
// are read, that is not the same as an empty one.
#[test]
fn no_commit_is_decided_when_the_sessions_cannot_be_listed() {
    for (is_too_many, word) in [(false, "state"), (true, "limit")] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(60, &["beds/north.txt"]);
        let session = claude(CLAUDE_ID);
        let transcript = fixture.place("p/s.jsonl", fixture.told(CLAUDE, &commit));
        fixture.stop(1, &session, &transcript);
        fixture.drain();
        fixture.queue_commit(2, 60, &commit);
        for _ in 0..4 {
            let mut machine = at(&fixture, 2 * DAY);
            machine.unlisted = Some(("/state/sessions", is_too_many));
            fixture.drain_with(&mut machine);
            assert_eq!(fixture.queued(), [name(2)], "{word}");
        }
        assert_eq!(fixture.names("events/failed"), [""; 0]);
        let logged = fixture.logged();
        assert!(
            logged.len() == 4
                && logged
                    .iter()
                    .all(|line| line.split(' ').any(|part| part == word)),
            "{word} {logged:?}"
        );
        let mut machine = at(&fixture, 2 * DAY);
        machine.unlisted = Some(("/state/sessions", is_too_many));
        machine.drains = true;
        let ran = crate::run_on(&["show", "HEAD", "--json"], &mut machine);
        assert_eq!((ran.status, ran.err.lines().count()), (0, 1), "{}", ran.err);
        assert!(ran.out.contains("\"queueNotRead\":true"), "{}", ran.out);

        fixture.drain_with(&mut at(&fixture, 2 * DAY));
        let expected = link(session, "assisted", &["files:1"]);
        assert_eq!(fixture.links(&commit), [expected]);
    }
}

// REQ-PRIV-004: somebody pauses while a drain is within its first capture. It takes no other one.
#[test]
fn a_pause_holds_back_the_next_capture() {
    let fixture = Fixture::with_store("sha1");
    let first = fixture.place("p/s.jsonl", CLAUDE);
    let second = fixture.place("c/s.jsonl", CODEX);
    fixture.stop(1, &claude(CLAUDE_ID), &first);
    fixture.stop(2, &codex(CODEX_ID), &second);
    let paused = format!("{}/state/paused", fixture.register());
    let mut machine = Disturbed::new(&fixture.code);
    let transcript = first.clone();
    let read = Rc::new(Cell::new(0));
    let count = Rc::clone(&read);
    machine.after_read = Some(Box::new(move |path| {
        if path.ends_with(".jsonl") {
            assert_eq!(path, transcript);
            count.set(count.get() + 1);
            crate::write(&paused, b"");
        }
    }));
    fixture.drain_with(&mut machine);
    assert_eq!(read.get(), 1);
    assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
    assert_eq!(fixture.stored(&codex(CODEX_ID)), [""; 0]);
    assert_eq!(
        (fixture.queued(), fixture.log()),
        (vec![name(2)], String::new())
    );
}

// REQ-NFR-007, FORMATS section 3.0: Git cannot say which format the ledger has. That is no fault of the events.
#[test]
fn a_ledger_whose_format_is_not_known_stops_the_drain() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    fixture.drain();
    fixture.place(
        "p/s.jsonl",
        [CLAUDE, &super::another_prompt("More.")].concat(),
    );
    fixture.stop(2, &session, &transcript);
    let before = (fixture.refs(), fixture.states());
    let refusing = || {
        let mut machine = Disturbed::new(&fixture.code);
        machine.refuses = Some(":format");
        machine
    };
    for drains in 1..=4 {
        fixture.drain_with(&mut refusing());
        assert_eq!(fixture.logged(), vec!["drain-queue format"; drains]);
    }
    let mut machine = refusing();
    machine.drains = true;
    let ran = crate::run_on(&["sessions", "--json"], &mut machine);
    assert!(ran.err.contains("the events that wait"), "{}", ran.err);
    assert_eq!((fixture.refs(), fixture.states()), before);
    assert_eq!(
        (fixture.queued(), fixture.names("events/failed").len()),
        (vec![name(2)], 0)
    );
    assert!(!fixture.tried().contains(&name(2)), "{}", fixture.tried());
    fixture.drain();
    assert_eq!(
        (fixture.queued(), fixture.current(&session).len()),
        (vec![], 1)
    );
}

/// A commit that waits for a transcript, and the event that brings the rest of it.
fn with_news() -> (Fixture, register_core::ids::CommitId) {
    let (fixture, commit, transcript, text) = behind();
    let session = codex(CODEX_ID);
    let stopped = |at| {
        spoke(
            &fixture.code,
            BEGIN + at,
            Phase::Stop,
            &session,
            &transcript,
        )
    };
    fixture.queue(3, stopped(12));
    fixture.drain_with(&mut at(&fixture, 20));
    assert_eq!(fixture.queued(), [name(2)]);
    fixture.place("c/s.jsonl", text);
    fixture.queue(5, stopped(100));
    (fixture, commit)
}

// REQ-LINK-008, REQ-CAPTURE-009: the write of the ledger failed, so the commit is tried again, and `tried` still says that
// it was decided. If the event of the session went before `tried` is on the disk, nothing would be news for the commit.
#[test]
fn an_event_stays_until_it_is_noted_what_it_was_news_for() {
    let expected = link(codex(CODEX_ID), "agent", &["tool-commit"]);
    let (fixture, commit) = with_news();
    let mut machine = at(&fixture, 101);
    machine.unwritten = Some("/state/tried");
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.queued(), [name(2), name(5)]);
    assert_eq!(fixture.logged(), ["drain-write io os=13"]);
    fixture.drain_with(&mut at(&fixture, 102));
    assert_eq!(fixture.queued(), [""; 0]);
    assert_eq!(fixture.links(&commit), std::slice::from_ref(&expected));

    // The same when the drain is killed after any of its changes.
    let (fixture, _) = with_news();
    let mut machine = at(&fixture, 101);
    fixture.drain_with(&mut machine);
    let changes = machine.changes;
    assert!(changes.len() > 5, "{changes:?}");
    for change in changes {
        let (fixture, commit) = with_news();
        let mut machine = at(&fixture, 101);
        machine.fault = Some((change, Fault::EndsAfter));
        fixture.drain_with(&mut machine);
        // Its lock goes with it.
        drop(machine);
        fixture.drain_with(&mut at(&fixture, 102));
        assert_eq!(fixture.queued(), [""; 0], "{change}");
        assert_eq!(
            fixture.links(&commit),
            std::slice::from_ref(&expected),
            "{change}"
        );
    }
}

// REQ-LINK-008, REQ-CAPTURE-009: the queue has more events of sessions than a round takes, and the one that matters to the
// commit is the last. The day of the commit is over, so nothing else would hold it up.
#[test]
fn a_commit_waits_for_the_events_behind_a_full_round() {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(11, &["x"]);
    let session = codex(CODEX_ID);
    let transcript = fixture.place("c/s.jsonl", fixture.told(CODEX, &commit));
    let other = fixture.place("p/s.jsonl", CLAUDE);
    fixture.queue_commit(1, 11, &commit);
    let many = register_core::drain::MAX_EVENTS as u64;
    let started = spoke("/work", BEGIN, Phase::Start, &claude(CLAUDE_ID), &other);
    let started = Event::new(started).unwrap();
    let events = format!("{}/events", fixture.register());
    for number in 2..2 + many {
        fs::write(format!("{events}/{}", name(number)), started.encode()).unwrap();
    }
    fixture.stop(2 + many, &session, &transcript);
    fixture.drain_with(&mut at(&fixture, 2 * DAY));
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    let expected = link(session, "agent", &["tool-commit"]);
    assert_eq!(fixture.links(&commit), [expected]);
}

// REQ-NFR-004, REQ-CAPTURE-010: a family is captured in parts when its transcripts are too large to be held together, and
// its event stays until all of them are captured. What is held is counted by what the drain reads between two writes.
#[test]
fn a_large_family_is_captured_in_parts() {
    // Of a file behind a link the state files cannot say that it did not change.
    for is_linked in [false, true] {
        const MIB: usize = 1024 * 1024;
        let fixture = Fixture::with_store("sha1");
        let session = claude(CLAUDE_ID);
        let line = super::another_prompt(&"a word, ".repeat(8000));
        let grow = |text: &str| text.to_string() + &line.repeat(10 * MIB / line.len() + 1);
        let transcript = fixture.place("p/s.jsonl", grow(CLAUDE));
        let subs = ["a", "b", "c", "d"];
        for sub in subs {
            let text = grow(&super::CLAUDE_SUB.replace("a1b2c3d4e5f60718", sub));
            let place = format!("p/s/subagents/agent-{sub}.jsonl");
            if is_linked {
                fixture.place("p/s/subagents/notes.txt", "");
                let real = fixture.place(&format!("p/real/{sub}.jsonl"), text);
                std::os::unix::fs::symlink(real, fixture.of_agent(&place)).unwrap();
            } else {
                fixture.place(&place, text);
            }
        }
        fixture.stop(1, &session, &transcript);
        let mut machine = Disturbed::new(&fixture.code);
        let (held, most) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (now, highest) = (Rc::clone(&held), Rc::clone(&most));
        machine.after_read = Some(Box::new(move |path| {
            if path.ends_with(".jsonl") {
                let size = fs::metadata(path).unwrap().len();
                now.set(now.get() + size);
                highest.set(highest.get().max(now.get()));
            }
        }));
        machine.meanwhile = Some(Box::new(move || held.set(0)));
        fixture.drain_with(&mut machine);
        // 64 MiB, in which every transcript counts twice.
        assert_eq!(most.get() / MIB as u64, 30, "{is_linked}");
        assert_eq!(fixture.ledger().sessions().len(), 1 + subs.len());
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        // Each was read once.
        let read = machine
            .read
            .iter()
            .filter(|(path, _)| path.ends_with(".jsonl"));
        assert_eq!(read.count(), 1 + subs.len(), "{is_linked}");
    }
}

// REQ-CAPTURE-001, REQ-LINK-005: a session that only began is read for one commit, which is not its own, and so nothing of
// it is written. The commit that it made comes while that round runs.
#[test]
fn a_session_that_was_only_looked_at_is_captured_for_a_later_commit() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let session = codex(CODEX_ID);
    let own = fixture.commit(11, &["x"]);
    let other = fixture.commit(3000, &["y"]);
    let text = fixture.told(CODEX, &own);
    let transcript = fixture.place("c/s.jsonl", &text);
    let started = spoke(&fixture.code, BEGIN, Phase::Start, &session, &transcript);
    fixture.queue(1, started);
    fixture.queue_commit(2, 3000, &other);
    let mut machine = Disturbed::new(&fixture.code);
    let (of, commit) = (Rc::clone(&fixture), own.clone());
    machine.after_read = Some(Box::new(move |path| {
        if path == transcript && of.names("events").len() == 2 {
            of.queue_commit(3, 11, &commit);
        }
    }));
    fixture.drain_with(&mut machine);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert_eq!(fixture.links(&other), []);
    let expected = link(session.clone(), "agent", &["tool-commit"]);
    assert_eq!(fixture.links(&own), [expected]);
    assert_eq!(fixture.stored(&session), [text]);
}

// REQ-NFR-004, REQ-CAPTURE-001: a transcript that has no room beside another is taken when nothing else is held.
#[test]
fn a_transcript_larger_than_the_room_is_captured() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let line = super::another_prompt(&"a word, ".repeat(8000));
    let text = CLAUDE.to_string() + &line.repeat(33 * 1024 * 1024 / line.len());
    fixture.stop(1, &session, &fixture.place("p/s.jsonl", &text));
    fixture.drain();
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert_eq!(fixture.ledger().sessions().len(), 1);
}
