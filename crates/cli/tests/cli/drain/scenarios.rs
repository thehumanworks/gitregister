//! The scenarios of the model of the queue and the drain (`verification/models/drain/Drain.tla`) in which the rules broke a
//! promise before DECISIONS D73, each under its name there: with real Git, real files, and the steps in the order of the
//! model.

use std::cell::Cell;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::rc::Rc;

use register_cli::drain::{Purpose, drain};
use register_core::drain::MAX_EVENTS;
use register_core::event::{Event, Phase};
use register_core::json::Json;

use super::commits::{BEGIN, commit_in, made};
use super::ends::{bound, line, session as key, with_sub_agent};
use super::turns::{NOT_READ, begin_again, gives_way, sign_of};
use super::waiting::at;
use super::{CLAUDE, CLAUDE_ID, CODEX, CODEX_ID, before_the_calls, claude, codex, name, spoke};
use crate::disturbed::{Disturbed, Fault};
use crate::{Fixture, copy, git, real, run_on, take};

// REQ-REDACT-003, REQ-CAPTURE-009 (ARCHITECTURE section 5.1, DECISIONS D73): the user has named a secret. One turn of a drain
// stores a session, has no room for its sub-agent and gives way, and the user names one more secret. No event has come when the
// next turn begins. In it the session stops, with nothing new in its transcript. What the first turn stored was captured without
// the new secret, so it does not do for that event. The snapshot from before stays beside the new one until `scrub`.
// model: Drain.NoEventIsLost (BetweenSecrets)
#[test]
fn between_secrets() {
    const SECRETS: [&str; 2] = ["the-first-secret", "the-second-secret"];
    let (fixture, transcript) = with_sub_agent();
    fixture.configure("register.redact.literal", SECRETS[0]);
    let mut file = OpenOptions::new().append(true).open(&transcript).unwrap();
    let said = line('a', &fixture.code, 2, &SECRETS.join(" and "));
    file.write_all(said.as_bytes()).unwrap();
    let fixture = Rc::new(fixture);
    let mut machine = at(&fixture, 10);
    let (of, mut rounds) = (Rc::clone(&fixture), 0);
    machine.meanwhile = Some(Box::new(move || {
        rounds += 1;
        match rounds {
            1 => {
                let add = ["config", "--add", "register.redact.literal", SECRETS[1]];
                git(&of.code, &add);
            }
            2 => of.says(2, 4, Phase::Stop, 'a', &of.code),
            _ => {}
        }
    }));
    gives_way(&mut machine, &fixture, &[1], || ());
    fixture.drain_with(&mut machine);
    assert!(machine.pauses >= 3, "it gave way");
    drop(machine);
    // What had no room in the first drain has it in the next one.
    fixture.drain_with(&mut at(&fixture, 20));
    assert_eq!(fixture.queued(), [""; 0]);
    let stored = fixture.stored(&key('a'));
    assert!(stored.iter().all(|text| !text.contains(SECRETS[0])));
    assert!(stored.iter().any(|text| !text.contains(SECRETS[1])));
}

// REQ-CAPTURE-009, REQ-QUERY-006 (ARCHITECTURE section 5.1, DECISIONS D73): somebody asks for the sessions. A round has room
// for one of them and not for its sub-agent beside it. In each round its agent writes on, and another session begins. The
// command leaves the events alone that came after its first look, so it ends, and it says that events wait.
// model: Drain.ADrainEnds, Drain.AnAnswerSaysWhatItLacks (LateStarts)
#[test]
fn late_starts() {
    let (fixture, transcript) = with_sub_agent();
    let fixture = Rc::new(fixture);
    let mut machine = at(&fixture, 10);
    machine.drains = true;
    let (of, rounds) = (Rc::clone(&fixture), Rc::new(Cell::new(0)));
    let count = Rc::clone(&rounds);
    machine.meanwhile = Some(Box::new(move || {
        count.set(count.get() + 1);
        let mut file = OpenOptions::new().append(true).open(&transcript).unwrap();
        let line = line('a', &of.code, 3, "more");
        file.write_all(line.as_bytes()).unwrap();
        of.says(1 + count.get(), 4, Phase::Start, 'b', &of.code);
    }));
    // The queue of its first look: one event, of a session with a sub-agent.
    bound(&mut machine, (1, 2));
    let done = drain(&mut &mut machine, &fixture.layout(), Purpose::Answer).unwrap();
    assert_eq!((done.rounds, done.is_unread), (2, true));
    assert_eq!(fixture.queued(), [name(1), name(2), name(3)]);
    assert!(!fixture.states().iter().any(|state| state.contains("b1e6")));

    // The next command finds those too, and does them. Again it leaves what comes later.
    bound(&mut machine, (3, 3));
    let ran = run_on(&["sessions", "--json"], &mut machine);
    assert_eq!((ran.status, ran.err.lines().count()), (0, 1));
    assert!(ran.err.contains(NOT_READ), "{}", ran.err);
    assert_eq!(ran.json().get("queueNotRead"), Some(&Json::Bool(true)));
    let left = fixture.queued();
    assert!(left.contains(&name(1)) && !left.contains(&name(2)) && !left.contains(&name(3)));

    // Everybody is quiet, and the next drain does it all.
    machine.meanwhile = None;
    bound(&mut machine, (left.len(), 3));
    let done = drain(&mut &mut machine, &fixture.layout(), Purpose::Answer).unwrap();
    assert!(!done.is_unread);
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-LINK-008, REQ-CAPTURE-001, REQ-STORE-007 (ARCHITECTURE section 5.1, step 3, DECISIONS D73): an agent without hooks made a
// commit whose marker names it, and its transcript does not reach that far yet. The drain ends after any of its writes, also
// between `tried` and `captured/`, or cannot write `captured/` or `facts/`. When the transcript has grown, the next drain
// captures it and settles the commit.
// model: Drain.QuietQueueIsDecided (Silent)
#[test]
fn silent() {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(60, &["x"]);
    let place = format!("p/{CLAUDE_ID}.jsonl");
    let text = fixture.told(CLAUDE, &commit);
    let begun = before_the_calls(&text);
    let transcript = fixture.place(&place, begun);
    let markers = [("claude-code", Some(CLAUDE_ID))];
    fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let mut machine = at(&fixture, 61);
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.queued(), [name(1)]);
    assert_eq!(fixture.states().len(), 3);

    // Whether what it learned of the transcript is on the disk, when `tried` calls the commit decided.
    let mut seen = Vec::new();
    let ends = machine.changes.iter().map(|at| (Some(*at), None));
    let unwritten = ["/state/captured/", "/state/facts/"].map(|part| (None, Some(part)));
    for (at_call, part) in ends.chain(unwritten) {
        copy(&start, &register);
        fixture.place(&place, begun);
        let mut machine = at(&fixture, 61);
        machine.fault = at_call.map(|at| (at, Fault::EndsAfter));
        machine.unwritten = part;
        fixture.drain_with(&mut machine);
        drop(machine);
        assert_eq!(fixture.queued(), [name(1)]);
        if fixture.tried().contains(&name(1)) {
            seen.push(fixture.states().len() - 1);
        }

        fixture.place(&place, &text);
        let mut machine = at(&fixture, 1_000);
        fixture.drain_with(&mut machine);
        let what = format!("{at_call:?} {part:?}");
        assert_eq!(machine.reads_of(&transcript), 1, "{what}");
        assert_eq!(
            (fixture.queued(), fixture.log()),
            Default::default(),
            "{what}"
        );
        assert_eq!(
            fixture.stored(&claude(CLAUDE_ID)),
            [text.as_str()],
            "{what}"
        );
        assert_eq!(fixture.links(&commit).len(), 1, "{what}");
    }
    // After `tried`, `captured/`, `facts/` and the lock, and then without one of the two files.
    assert_eq!(seen, [0, 1, 2, 2, 1, 1]);
}

// REQ-CAPTURE-009, REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D73): as many commits as a round takes wait for an idle
// session, and a command that waits for the lock was stopped, so that the drain gives way after every round. The commit behind
// them has its turn all the same: those that wait gave up their place in the first one.
// model: Drain.QuietQueueIsDecided (FullBatch)
#[test]
fn full_batch() {
    let fixture = Fixture::with_store("sha1");
    let side = fixture.dir.at("side");
    git(&fixture.code, &["worktree", "add", "-q", &side, "side"]);
    let session = claude(CLAUDE_ID);
    let idle = fixture.place("p/s.jsonl", before_the_calls(CLAUDE));
    for (number, phase) in [(1, Phase::Start), (2, Phase::Stop)] {
        let event = spoke(&fixture.code, BEGIN + 5, phase, &session, &idle);
        fixture.queue(number, event);
    }
    let commit = fixture.commit(60, &["x"]);
    let event = Event::new(made(&fixture.code, 60, &commit, &[])).unwrap();
    let events = format!("{}/events", fixture.register());
    for number in (3..).take(MAX_EVENTS) {
        fs::write(format!("{events}/{}", name(number)), event.encode()).unwrap();
    }
    fixture.drain_with(&mut at(&fixture, 61));
    assert_eq!(fixture.queued().len(), MAX_EVENTS);

    let behind = commit_in(&side, 62, &["y"]);
    fixture.queue(100_000, made(&side, 62, &behind, &[]));
    let mut command = real(&fixture.code);
    take(&mut command, &sign_of(&fixture));
    let mut machine = at(&fixture, 63);
    fixture.drain_with(&mut machine);
    assert_eq!((machine.locked, machine.pauses), (2, 2 * 199));
    assert_eq!(fixture.queued().len(), MAX_EVENTS);
    assert!(!fixture.queued().contains(&name(100_000)));
    assert_eq!(fixture.log(), "");
}

// REQ-CAPTURE-008, REQ-LINK-001 (ARCHITECTURE section 5.1): one turn stores a session. While the drain gives way, the register is
// deleted and made again, the session ends, and a commit names it. The next turn begins anew: it stores the session before it
// links the commit to it.
// model: Drain.NoLinkWithoutItsSession (Recreated)
#[test]
fn recreated() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let commit = fixture.commit(60, &["x"]);
    let text = fixture.told(CLAUDE, &commit);
    let transcript = fixture.place("p/s.jsonl", &text);
    let session = claude(CLAUDE_ID);
    let other = fixture.place("c/s.jsonl", CODEX);
    fixture.stop(1, &session, &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    let (of, mut rounds) = (Rc::clone(&fixture), 0);
    machine.meanwhile = Some(Box::new(move || {
        rounds += 1;
        if rounds == 1 {
            // It leaves something to do.
            of.stop(2, &codex(CODEX_ID), &other);
        }
    }));
    let (of, made_by_it, path) = (Rc::clone(&fixture), commit.clone(), transcript.clone());
    gives_way(&mut machine, &fixture, &[1], move || {
        assert_eq!(of.ledger().sessions().len(), 1);
        begin_again(&of);
        of.said_here(3, Phase::End, &claude(CLAUDE_ID), &path);
        let marker = [("claude-code", Some(CLAUDE_ID))];
        of.queue(4, made(&of.code, 60, &made_by_it, &marker));
    });
    fixture.drain_with(&mut machine);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert_eq!(fixture.links(&commit).len(), 1);
    assert_eq!(fixture.stored(&session), [text]);
    assert_eq!(fixture.current(&session).len(), 1);
}
