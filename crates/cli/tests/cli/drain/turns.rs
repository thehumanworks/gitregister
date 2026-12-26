//! Whose turn it is at the lock of the store: the command `drain` gives way to every other command that waits, and the drain
//! that such a command makes first does not go on for as long as events come (ARCHITECTURE section 5.1).

use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::symlink;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use register_cli::drain::{Purpose, drain};
use register_core::json::Json;
use register_host::{Host, Locked, RealHost};

use super::{CLAUDE, CLAUDE_ID, another_prompt, claude, name};
use crate::disturbed::Disturbed;
use crate::install::drained::wait_until;
use crate::{Fixture, real, run_on, take};

/// How many rounds the stand-in of a stream of commits brings an event in, so that a drain that never gives way ends too.
const STREAM: u64 = 30;

const NOT_READ: &str = "the events that wait could not be handled now";

fn lock_of(fixture: &Fixture) -> String {
    format!("{}/lock", fixture.register())
}

fn sign_of(fixture: &Fixture) -> String {
    format!("{}/lock.wait", fixture.register())
}

fn probe(fixture: &Fixture, path: &str) -> Option<Locked> {
    real(&fixture.code).probe_lock(path).unwrap()
}

/// A machine on which each round of a drain brings one event: the session has said something more. And how many rounds there
/// were.
fn stream(fixture: &Rc<Fixture>) -> (Disturbed, Rc<Cell<u64>>) {
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    // It looks for the home directory, which is there now.
    let mut machine = Disturbed::new(&fixture.code);
    let rounds = Rc::new(Cell::new(0));
    let (of, count) = (Rc::clone(fixture), Rc::clone(&rounds));
    machine.meanwhile = Some(Box::new(move || {
        count.set(count.get() + 1);
        if count.get() < STREAM {
            let more = (0..count.get()).map(|at| another_prompt(&format!("more {at}")));
            let text = CLAUDE.to_string() + &more.collect::<String>();
            of.stop(1 + count.get(), &session, &of.place("p/s.jsonl", text));
        }
    }));
    (machine, rounds)
}

// REQ-CAPTURE-008, REQ-STORE-007: events come without end, and another command begins to wait. The drain gives the lock back
// after the round that it is in, stays away while the command waits, and does the rest when that one has had its turn.
#[test]
fn a_drain_gives_way_within_one_round_and_comes_back() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let (mut machine, rounds) = stream(&fixture);
    machine.contends = true;
    let command: Rc<RefCell<RealHost>> = Rc::new(RefCell::new(real(&fixture.code)));
    let (lock, sign) = (lock_of(&fixture), sign_of(&fixture));
    let mut bring = machine.meanwhile.take().unwrap();
    let (waits, count, at) = (Rc::clone(&command), Rc::clone(&rounds), sign.clone());
    machine.meanwhile = Some(Box::new(move || {
        bring();
        if count.get() == 3 {
            take(&mut waits.borrow_mut(), &at);
        }
    }));
    let (turn, pauses) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (at_turn, count, paused) = (Rc::clone(&turn), Rc::clone(&rounds), Rc::clone(&pauses));
    let gets = Rc::clone(&command);
    machine.instead_of_pause = Some(Box::new(move || {
        let mut host = gets.borrow_mut();
        paused.set(paused.get() + 1);
        match paused.get() {
            1 => at_turn.set(count.get()),
            // It is free all this time, and the drain does not take it.
            2..=5 => wait_until("the lock", || {
                host.probe_lock(&lock) == Ok(Some(Locked::Held))
            }),
            6 => {
                take(&mut host, &lock);
                host.unlock(&sign).unwrap();
            }
            8 => host.unlock(&lock).unwrap(),
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }));
    fixture.drain_with(&mut machine);
    assert_eq!(turn.get(), 3, "the round in which the command came");
    assert!(pauses.get() >= 8, "{pauses:?}");
    assert_eq!(rounds.get(), STREAM, "nothing is left");
    assert_eq!((fixture.queued().len(), fixture.log()), (0, String::new()));
}

// REQ-CAPTURE-008, REQ-CAPTURE-009: a drain waits for a command no longer than for the lock. The command has the lock or
// waits for it all the time, and what the drain leaves waits for the next one.
#[test]
fn a_drain_that_is_kept_away_ends() {
    // Once from the beginning, and once from the second round on.
    for from in [0, 2] {
        let fixture = Rc::new(Fixture::with_store("sha1"));
        let command = Rc::new(RefCell::new(real(&fixture.code)));
        let (lock, sign) = (lock_of(&fixture), sign_of(&fixture));
        let (mut machine, rounds) = stream(&fixture);
        machine.contends = true;
        if from == 0 {
            take(&mut command.borrow_mut(), &sign);
            take(&mut command.borrow_mut(), &lock);
        } else {
            let mut bring = machine.meanwhile.take().unwrap();
            let (waits, count, at) = (Rc::clone(&command), Rc::clone(&rounds), sign.clone());
            machine.meanwhile = Some(Box::new(move || {
                bring();
                if count.get() == from {
                    take(&mut waits.borrow_mut(), &at);
                }
            }));
            let (gets, at, mut has_lock) = (Rc::clone(&command), lock.clone(), false);
            machine.instead_of_pause = Some(Box::new(move || {
                if !std::mem::replace(&mut has_lock, true) {
                    take(&mut gets.borrow_mut(), &at);
                }
            }));
        }
        fixture.drain_with(&mut machine);
        assert_eq!((rounds.get(), machine.pauses), (from, 199));
        // It asks at the last time, and before that only where nobody waited.
        assert_eq!(machine.locked, 1 + usize::from(from > 0));
        assert_eq!(fixture.queued(), [name(1 + from)]);
        assert_eq!(fixture.log(), "");
        for held in [&sign, &lock] {
            command.borrow_mut().unlock(held).unwrap();
        }
        drop(machine);
        fixture.drain();
        assert_eq!(fixture.queued(), [""; 0]);
    }
}

// REQ-CAPTURE-009, REQ-STORE-007 (ARCHITECTURE section 5.1): a command that waited was stopped and not killed, so it keeps its
// sign and never takes the lock. A drain asks for the lock at the last time whatever the sign says, and each of its turns
// does a round.
#[test]
fn a_command_that_is_stopped_does_not_keep_the_drains_away() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let (mut command, sign) = (real(&fixture.code), sign_of(&fixture));
    take(&mut command, &sign);
    let (mut machine, rounds) = stream(&fixture);
    fixture.drain_with(&mut machine);
    let turns = usize::try_from(STREAM).unwrap();
    assert_eq!(rounds.get(), STREAM);
    assert_eq!((machine.locked, machine.pauses), (turns, 199 * turns));
    assert_eq!((fixture.queued().len(), fixture.log()), (0, String::new()));
    command.unlock(&sign).unwrap();
}

/// A stream of events in which commands come to wait in these rounds, each for a few pauses, and what each does then.
fn interrupted(
    fixture: &Rc<Fixture>,
    waiting_in: &'static [u64],
    mut turn: impl FnMut() + 'static,
) -> Disturbed {
    let (mut machine, rounds) = stream(fixture);
    machine.contends = true;
    let command = Rc::new(RefCell::new(real(&fixture.code)));
    let sign = sign_of(fixture);
    let mut bring = machine.meanwhile.take().unwrap();
    let (waits, at) = (Rc::clone(&command), sign.clone());
    machine.meanwhile = Some(Box::new(move || {
        bring();
        if waiting_in.contains(&rounds.get()) {
            take(&mut waits.borrow_mut(), &at);
        }
    }));
    let mut pauses = 0;
    machine.instead_of_pause = Some(Box::new(move || {
        pauses += 1;
        if pauses % 3 == 0 {
            turn();
            command.borrow_mut().unlock(&sign).unwrap();
        }
        // The system can need a moment until nobody sees the sign any more.
        std::thread::sleep(Duration::from_millis(5));
    }));
    machine
}

/// Queues an event of a session whose transcript is not there.
fn stop_without_transcript(fixture: &Fixture, number: u64) {
    fixture.stop(number, &claude("gone"), &fixture.of_agent("p/gone"));
}

// REQ-CAPTURE-008 (ARCHITECTURE section 5.1): a drain that gave way is still one drain. It does not try again what failed in an
// earlier turn, and counts it once. The next two drains try it as always.
#[test]
fn what_failed_is_tried_once_in_a_drain_that_gives_way() {
    for waiting_in in [&[][..], &[3], &[3, 7], &[2, 4, 6, 8]] {
        let fixture = Rc::new(Fixture::with_store("sha1"));
        // It comes before all others.
        stop_without_transcript(&fixture, 0);
        let mut machine = interrupted(&fixture, waiting_in, || ());
        fixture.drain_with(&mut machine);
        assert!(machine.pauses >= 3 * waiting_in.len());
        drop(machine);
        for tries in 1..=2 {
            let what = format!("{waiting_in:?} {tries}");
            assert_eq!(fixture.queued(), [name(0)], "{what}");
            assert_eq!(fixture.names("events/failed"), [""; 0], "{what}");
            let counted = format!("\"events\":{{\"{}\":{tries}}}", name(0));
            assert!(fixture.tried().contains(&counted), "{}", fixture.tried());
            assert_eq!(fixture.logged().len(), tries, "{what}");
            fixture.drain();
        }
        assert_eq!(fixture.queued(), [""; 0]);
        assert_eq!(fixture.names("events/failed"), [name(0)]);
    }
}

// REQ-CAPTURE-008, REQ-LINK-008: an event fails in one turn. While the drain gives way, its transcript comes and another
// command does the event. What that command did counts, so the commit that comes then is not held up by the failure.
#[test]
fn what_another_command_did_between_two_turns_counts() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let id = format!("{}9", &CLAUDE_ID[..35]);
    let commit = fixture.commit(60, &["beds/north.txt"]);
    fixture.stop(0, &claude(&id), &fixture.of_agent(&format!("p/{id}.jsonl")));
    let (of, made) = (Rc::clone(&fixture), commit.clone());
    let mut machine = interrupted(&fixture, &[3], move || {
        let text = of.told(CLAUDE, &made).replace(CLAUDE_ID, &id);
        of.place(&format!("p/{id}.jsonl"), text);
        // It gives no sign and is not kept away by one.
        let ran = of.run(&["sessions"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert!(!of.queued().contains(&name(0)));
        of.queue_commit(100, 60, &made);
    });
    fixture.drain_with(&mut machine);
    assert!(!fixture.links(&commit).is_empty());
    assert_eq!(fixture.logged().len(), 1, "{:?}", fixture.logged());
}

// REQ-CAPTURE-009, REQ-QUERY-006: a command that answers from the store does what waited when it began, and not what comes for
// as long as it comes. It says that something waits.
#[test]
fn a_reader_does_not_wait_for_the_end_of_a_stream() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let (mut machine, rounds) = stream(&fixture);
    machine.drains = true;
    // It does not give way either.
    let mut other = real(&fixture.code);
    take(&mut other, &sign_of(&fixture));
    let ran = run_on(&["sessions", "--json"], &mut machine);
    assert_eq!((ran.status, rounds.get(), machine.pauses), (0, 1, 0));
    assert!(ran.err.contains(NOT_READ) && ran.err.lines().count() == 1);
    assert_eq!(ran.json().get("queueNotRead"), Some(&Json::Bool(true)));
    assert!(ran.out.contains(CLAUDE_ID));
    assert_eq!(fixture.queued(), [name(2)]);

    machine.meanwhile = None;
    let ran = run_on(&["sessions", "--json"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(ran.json().get("queueNotRead"), Some(&Json::Bool(false)));
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-CAPTURE-009, REQ-NFR-004: what waited when the command began can need several rounds. It gets them all, and what came
// in the last of them gets none.
#[test]
fn a_reader_does_all_that_waited_when_it_began() {
    const SIZE: usize = 34 * 1024 * 1024;
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let line = another_prompt(&"a word, ".repeat(8000));
    let ids = ["1", "2", "3"].map(|end| format!("{}{end}", &CLAUDE_ID[..35]));
    let place = |id: &str, size: usize| {
        let text = CLAUDE.to_string() + &line.repeat(size / line.len() + 1);
        fixture.place(&format!("p/{id}.jsonl"), text.replace(CLAUDE_ID, id))
    };
    for (number, id) in (1..).zip(&ids[..2]) {
        fixture.stop(number, &claude(id), &place(id, SIZE));
    }
    let late = (claude(&ids[2]), place(&ids[2], 0));
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    let (of, mut rounds) = (Rc::clone(&fixture), 0);
    machine.meanwhile = Some(Box::new(move || {
        rounds += 1;
        if rounds == 2 {
            of.stop(3, &late.0, &late.1);
        }
    }));
    let done = drain(&mut &mut machine, &fixture.layout(), Purpose::Answer).unwrap();
    assert_eq!((done.rounds, done.is_unread), (2, true));
    assert_eq!(fixture.ledger().sessions().len(), 2);
    assert_eq!(fixture.queued(), [name(3)]);
}

// REQ-STORE-007, REQ-CAPTURE-008: two commands wait at once. While the first one has its turn, the second one says that it
// waits, so the drain comes after both.
#[test]
fn of_two_commands_that_wait_each_gets_its_turn_before_the_drain() {
    let fixture = Fixture::with_store("sha1");
    let code = &fixture.code;
    fixture.stop(1, &claude(CLAUDE_ID), &fixture.place("p/s.jsonl", CLAUDE));
    let files = ["1", "2"].map(|end| {
        let id = format!("{}{end}", &CLAUDE_ID[..35]);
        fixture.place(&format!("p/{id}.jsonl"), CLAUDE.replace(CLAUDE_ID, &id))
    });
    let mut holder = real(code);
    take(&mut holder, &lock_of(&fixture));
    let turns: Arc<Mutex<Vec<&str>>> = Arc::default();
    let waiting: Arc<AtomicUsize> = Arc::default();
    let start = |who: &'static str, sign: String| {
        let mut machine = Disturbed::new(code);
        machine.contends = true;
        let (at_turn, mut looks, mut is_there) = (Arc::clone(&turns), real(code), false);
        machine.meanwhile = Some(Box::new(move || {
            if std::mem::replace(&mut is_there, true) {
                return;
            }
            at_turn.lock().unwrap().push(who);
            if at_turn.lock().unwrap().len() == 1 {
                // The question of the drain looks like a command too, but only for an instant.
                wait_until("the sign of the second command", || {
                    (0..5).all(|_| {
                        std::thread::sleep(Duration::from_millis(2));
                        looks.probe_lock(&sign) == Ok(Some(Locked::Busy))
                    })
                });
            }
        }));
        let (waits, mut has_paused) = (Arc::clone(&waiting), false);
        machine.instead_of_pause = Some(Box::new(move || {
            if !std::mem::replace(&mut has_paused, true) {
                waits.fetch_add(1, Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_millis(50));
        }));
        machine
    };
    std::thread::scope(|scope| {
        for file in &files {
            let (start, sign) = (&start, sign_of(&fixture));
            scope.spawn(move || {
                let ran = run_on(&["import", file], &mut start("command", sign));
                assert_eq!((ran.status, ran.err.as_str()), (0, ""));
            });
        }
        wait_until("both commands", || waiting.load(Ordering::SeqCst) == 2);
        let (fixture, start, sign) = (&fixture, &start, sign_of(&fixture));
        let code = code.clone();
        scope.spawn(move || {
            let ran = run_on(&["drain"], &mut with_drain(start("drain", sign)));
            assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{code}");
            assert_eq!(fixture.queued(), [""; 0]);
        });
        wait_until("the drain", || waiting.load(Ordering::SeqCst) == 3);
        holder.unlock(&lock_of(fixture)).unwrap();
    });
    assert_eq!(*turns.lock().unwrap(), ["command", "command", "drain"]);
    assert_eq!(fixture.ledger().sessions().len(), 3);
}

fn with_drain(mut machine: Disturbed) -> Disturbed {
    machine.drains = true;
    machine
}

// REQ-STORE-007: a command says that it waits only as long as it does, whether it gets the lock or not. A drain that waits
// does not say so, and no question creates the file.
#[test]
fn the_sign_is_there_while_a_command_waits_and_not_after() {
    let fixture = Fixture::with_store("sha1");
    let file = fixture.place("p/s.jsonl", CLAUDE);
    let sign = sign_of(&fixture);
    fixture.stop(1, &claude(CLAUDE_ID), &file);
    let mut machine = Disturbed::new(&fixture.code);
    machine.busy = 3;
    fixture.drain_with(&mut machine);
    assert_eq!((machine.pauses, fixture.queued().len()), (3, 0));
    assert!(!fs::exists(&sign).unwrap());

    for (busy, status, pauses) in [(0, 0, 0), (3, 0, 3), (usize::MAX, 2, 199)] {
        // An import of what is there already takes no lock.
        fixture.place(
            "p/s.jsonl",
            [CLAUDE, &another_prompt(&"x".repeat(pauses + 1))].concat(),
        );
        let mut machine = Disturbed::new(&fixture.code);
        machine.busy = busy;
        let (code, at) = (fixture.code.clone(), sign.clone());
        machine.instead_of_pause = Some(Box::new(move || {
            assert_eq!(real(&code).probe_lock(&at), Ok(Some(Locked::Busy)));
        }));
        assert_eq!(run_on(&["import", &file], &mut machine).status, status);
        assert_eq!(machine.pauses, pauses);
        assert_eq!(fs::exists(&sign).unwrap(), busy > 0);
        if busy > 0 {
            wait_until("the end of the sign", || {
                probe(&fixture, &sign) == Some(Locked::Held)
            });
            assert_eq!(fs::read(&sign).unwrap(), b"");
        }
        drop(machine);
    }
}

// REQ-STORE-007: somebody else asks about the sign at the moment when a command wants to give it. The command tries again
// with its next request for the lock.
#[test]
fn a_command_that_cannot_give_the_sign_tries_again() {
    let fixture = Fixture::with_store("sha1");
    let file = fixture.place("p/s.jsonl", CLAUDE);
    let sign = sign_of(&fixture);
    let mut other = real(&fixture.code);
    take(&mut other, &sign);
    let mut machine = Disturbed::new(&fixture.code);
    machine.busy = 40;
    let (code, mut pauses) = (fixture.code.clone(), 0);
    machine.instead_of_pause = Some(Box::new(move || {
        pauses += 1;
        match pauses {
            2 => other.unlock(&sign).unwrap(),
            // Only the command can have it now.
            40 => assert_eq!(real(&code).probe_lock(&sign), Ok(Some(Locked::Busy))),
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }));
    assert_eq!(run_on(&["import", &file], &mut machine).status, 0);
    assert_eq!(machine.pauses, 40);
}

// REQ-STORE-007, ARCHITECTURE section 7.2: what has the name of the sign and is no regular file is not used and not refused.
// Behind a link nothing is created and nothing is locked, and what is locked there keeps no drain away.
#[test]
fn a_sign_that_is_no_file_is_not_used() {
    let fixture = Fixture::with_store("sha1");
    let file = fixture.place("p/s.jsonl", CLAUDE);
    let sign = sign_of(&fixture);
    let (nothing, theirs) = (fixture.dir.at("nothing"), fixture.dir.at("theirs"));
    fs::write(&theirs, "theirs").unwrap();
    let mut other = real(&fixture.code);
    for target in [Some(&nothing), Some(&theirs), None] {
        match target {
            Some(target) => symlink(target, &sign).unwrap(),
            None => fs::create_dir(&sign).unwrap(),
        }
        let what = fs::symlink_metadata(&sign).unwrap().file_type();
        // An import of what is there already takes no lock.
        fixture.place(
            "p/s.jsonl",
            [CLAUDE, &another_prompt(&format!("{target:?}"))].concat(),
        );
        let mut machine = Disturbed::new(&fixture.code);
        machine.busy = 3;
        let (code, at) = (fixture.code.clone(), theirs.clone());
        machine.instead_of_pause = Some(Box::new(move || {
            assert_eq!(real(&code).probe_lock(&at), Ok(Some(Locked::Held)));
        }));
        let ran = run_on(&["import", &file], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert_eq!(machine.pauses, 3);

        take(&mut other, &theirs);
        fixture.stop(1, &claude(CLAUDE_ID), &file);
        let mut machine = Disturbed::new(&fixture.code);
        fixture.drain_with(&mut machine);
        assert_eq!((machine.pauses, fixture.queued().len()), (0, 0));
        other.unlock(&theirs).unwrap();
        // A moment later nobody has it, whatever another test starts.
        take(&mut other, &theirs);
        other.unlock(&theirs).unwrap();

        assert!(!fs::exists(&nothing).unwrap());
        assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs");
        assert_eq!(fs::symlink_metadata(&sign).unwrap().file_type(), what);
        match target {
            Some(_) => fs::remove_file(&sign).unwrap(),
            None => fs::remove_dir(&sign).unwrap(),
        }
    }
}

// REQ-STORE-007, REQ-INST-004: the register is deleted while a command waits. The sign does not bring it back.
#[test]
fn a_register_that_is_deleted_during_the_wait_stays_deleted() {
    let fixture = Fixture::with_store("sha1");
    let file = fixture.place("p/s.jsonl", CLAUDE);
    for at in [1, 2] {
        let mut machine = Disturbed::new(&fixture.code);
        machine.busy = usize::MAX;
        let (register, mut pauses) = (fixture.register(), 0);
        machine.instead_of_pause = Some(Box::new(move || {
            pauses += 1;
            if pauses == at {
                let _ = fs::remove_dir_all(&register);
            }
        }));
        assert_eq!(run_on(&["import", &file], &mut machine).status, 2);
        assert!(!fs::exists(fixture.register()).unwrap());
    }
}
