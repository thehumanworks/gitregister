//! Whose turn it is at the lock of the store: the command `drain` gives way to every other command that waits, and the drain
//! that such a command makes first does not go on for as long as events come (ARCHITECTURE section 5.1).

use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::symlink;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use register_cli::drain::{Purpose, drain};
use register_core::event::Phase;
use register_core::json::Json;
use register_host::{Host, Locked, RealHost};

use super::commits::BEGIN;
use super::ends::{large, line};
use super::waiting::at;
use super::{CLAUDE, CLAUDE_ID, another_prompt, before_the_calls, claude, name, spoke};
use crate::disturbed::Disturbed;
use crate::install::drained::wait_until;
use crate::{Fixture, git, is_free, real, run_on, take};

/// How many rounds the stand-in of a stream of commits brings an event in, so that a drain that never gives way ends too.
const STREAM: u64 = 30;

pub const NOT_READ: &str = "the events that wait could not be handled now";

fn lock_of(fixture: &Fixture) -> String {
    format!("{}/lock", fixture.register())
}

pub fn sign_of(fixture: &Fixture) -> String {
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
pub fn interrupted(
    fixture: &Rc<Fixture>,
    waiting_in: &'static [u64],
    turn: impl FnMut() + 'static,
) -> Disturbed {
    let (mut machine, _) = stream(fixture);
    gives_way(&mut machine, fixture, waiting_in, turn);
    machine
}

/// Commands come to wait in these rounds of a drain on the machine, of those that write to the store. Each waits for a few
/// pauses, and then does this once.
pub fn gives_way(
    machine: &mut Disturbed,
    fixture: &Fixture,
    waiting_in: &'static [u64],
    mut turn: impl FnMut() + 'static,
) {
    machine.contends = true;
    let command = Rc::new(RefCell::new(real(&fixture.code)));
    let sign = sign_of(fixture);
    let mut before = machine.meanwhile.take();
    let is_waiting = Rc::new(Cell::new(false));
    let (waits, at, comes) = (Rc::clone(&command), sign.clone(), Rc::clone(&is_waiting));
    let mut rounds = 0;
    machine.meanwhile = Some(Box::new(move || {
        if let Some(before) = &mut before {
            before();
        }
        rounds += 1;
        if waiting_in.contains(&rounds) {
            take(&mut waits.borrow_mut(), &at);
            comes.set(true);
        }
    }));
    let mut pauses = 0;
    machine.instead_of_pause = Some(Box::new(move || {
        pauses += 1;
        if pauses % 3 == 0 && is_waiting.replace(false) {
            turn();
            command.borrow_mut().unlock(&sign).unwrap();
        }
        // The system can need a moment until nobody sees the sign any more.
        std::thread::sleep(Duration::from_millis(5));
    }));
}

/// Queues an event of a session whose transcript is not there.
fn stop_without_transcript(fixture: &Fixture, number: u64) {
    fixture.stop(number, &claude("gone"), &fixture.of_agent("p/gone"));
}

// REQ-CAPTURE-008 (ARCHITECTURE section 5.1): a drain that gave way is still one drain. It does not try again what failed in an
// earlier turn, and counts it once. The next two drains try it as always.
// model: Drain.OnlyFailuresCount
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

// REQ-CAPTURE-008, REQ-NFR-004 (ARCHITECTURE section 5.1, DECISIONS D73): what one turn learned of a transcript is not read again
// in the next one, for a commit that came while the drain gave way. When the user has changed a setting that says what is read,
// or a secret, it is.
#[test]
fn a_transcript_is_read_once_in_a_drain_that_gives_way() {
    const SECRET: [&str; 2] = ["register.redact.literal", "a-word-of-the-user"];
    const OTHER: [&str; 2] = [SECRET[0], "another-word-of-the-user"];
    let settings = [
        (false, &[][..], 1),
        (false, &["register.maxTranscriptBytes", "1000000"], 2),
        (false, &["register.exclude", "nothing/**"], 2),
        (false, &SECRET, 2),
        (true, &[], 1),
        (true, &SECRET, 1),
        (true, &OTHER, 2),
    ];
    for (has_secrets, setting, reads) in settings {
        let fixture = Rc::new(Fixture::with_store("sha1"));
        if has_secrets {
            fixture.configure(SECRET[0], SECRET[1]);
        }
        // Its file is that of another session, so the store has nothing of it.
        let (other, text) = (claude(&format!("{}9", &CLAUDE_ID[..35])), CLAUDE);
        let transcript = fixture.place("p/other.jsonl", text);
        let began = spoke(&fixture.code, BEGIN + 5, Phase::Start, &other, &transcript);
        let commits = [60, 61].map(|at| fixture.commit(at, &[&format!("f{at}")]));
        let (of, [first, second]) = (Rc::clone(&fixture), commits);
        let mut machine = interrupted(&fixture, &[3], move || of.queue_commit(200, 61, &second));
        let (mut bring, of) = (machine.meanwhile.take().unwrap(), Rc::clone(&fixture));
        let mut rounds = 0;
        machine.meanwhile = Some(Box::new(move || {
            rounds += 1;
            if rounds <= 3 {
                bring();
            }
            if let ([key, value], 3) = (setting, rounds) {
                git(&of.code, &["config", key, value]);
            }
        }));
        fixture.queue(100, began);
        fixture.queue_commit(101, 60, &first);
        fixture.drain_with(&mut machine);
        let read = machine.reads_of(&transcript);
        assert_eq!(read, reads, "{has_secrets} {setting:?}");
    }
}

/// Deletes the register and makes a new one, which knows of nothing.
pub fn begin_again(fixture: &Fixture) {
    fs::remove_dir_all(fixture.register()).unwrap();
    let ran = fixture.run(&["init", "--no-agents"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
}

// REQ-CAPTURE-008, REQ-LINK-001 (ARCHITECTURE section 5.1): one turn stored a session. While the drain gives way, the register
// is deleted and made again, and there is one more event of the session, and a commit that it made. The next turn stores it
// again: no commit is linked to a session that the store does not have.
// model: Drain.NoLinkWithoutItsSession
#[test]
fn what_was_stored_in_a_register_that_is_gone_is_stored_again() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let id = format!("{}9", &CLAUDE_ID[..35]);
    let commit = fixture.commit(60, &["beds/north.txt"]);
    let text = fixture.told(CLAUDE, &commit).replace(CLAUDE_ID, &id);
    let transcript = fixture.place(&format!("p/{id}.jsonl"), &text);
    fixture.stop(0, &claude(&id), &transcript);
    let (of, made, other) = (Rc::clone(&fixture), commit.clone(), claude(&id));
    let mut machine = interrupted(&fixture, &[3], move || {
        assert!(!of.ledger().sessions().is_empty());
        begin_again(&of);
        of.stop(100, &other, &transcript);
        of.queue_commit(101, 60, &made);
    });
    fixture.drain_with(&mut machine);
    assert!(!fixture.links(&commit).is_empty());
    let sessions = fixture.ledger().sessions();
    let stored = sessions.iter().find(|one| *one.session() == claude(&id));
    assert!(stored.is_some_and(|one| one.current().len() == 1));
    assert!(!fixture.run(&["sessions"]).out.contains("never captured"));
    assert_eq!((fixture.queued().len(), fixture.log()), (0, String::new()));
}

// REQ-CAPTURE-008 (ARCHITECTURE section 5.1): it is the same register, and the store has lost what one turn stored of a session.
// The next turn stores it again for the next event, as a first drain does.
// model: Drain.NoLinkWithoutItsSession
#[test]
fn what_the_store_has_lost_between_two_turns_is_stored_again() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let id = format!("{}9", &CLAUDE_ID[..35]);
    let text = CLAUDE.replace(CLAUDE_ID, &id);
    let transcript = fixture.place(&format!("p/{id}.jsonl"), &text);
    fixture.stop(0, &claude(&id), &transcript);
    let (of, other) = (Rc::clone(&fixture), claude(&id));
    let mut machine = interrupted(&fixture, &[3], move || {
        let store = format!("{}/store.git", of.register());
        let refs = git(&store, &["for-each-ref", "--format=%(refname)"]);
        let its = refs.lines().find(|one| one.contains(other.id().as_str()));
        git(&store, &["update-ref", "-d", its.unwrap()]);
        of.stop(100, &other, &transcript);
    });
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.stored(&claude(&id)), [text]);
}

// REQ-LINK-008, REQ-STORE-007 (ARCHITECTURE section 5.1): in the new register a commit was judged without the session that made
// it, and waits. Then a second commit names that session. The next turn stores it, which is news for the first commit, although
// the turn before had told of the same snapshot.
#[test]
fn what_is_stored_in_a_new_register_is_news() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let id = format!("{}9", &CLAUDE_ID[..35]);
    let files = [(60, "beds/north.txt"), (61, "beds/south.txt")];
    let [first, second] = files.map(|(at, file)| fixture.commit(at, &[file]));
    let text = fixture.told(CLAUDE, &first).replace(CLAUDE_ID, &id);
    let transcript = fixture.place(&format!("p/{id}.jsonl"), &text);
    // It says nothing that is later than the commits.
    let idle = fixture.place("p/s.jsonl", before_the_calls(CLAUDE));
    fixture.stop(1, &claude(&id), &transcript);
    let mut machine = at(&fixture, 70);
    // It leaves something to do.
    let (of, stopped, path) = (Rc::clone(&fixture), claude(&id), transcript.clone());
    let mut number = 1;
    machine.meanwhile = Some(Box::new(move || {
        number += 1;
        of.stop(number, &stopped, &path);
    }));
    let (of, made, named) = (Rc::clone(&fixture), first.clone(), id.clone());
    gives_way(&mut machine, &fixture, &[1], move || {
        begin_again(&of);
        let start = spoke(&of.code, BEGIN + 5, Phase::Start, &claude(CLAUDE_ID), &idle);
        of.queue(100, start);
        of.queue_commit(101, 60, &made);
        let mut other = at(&of, 70);
        other.drains = true;
        assert_eq!(run_on(&["sessions"], &mut other).status, 0);
        assert_eq!(of.queued(), [name(101)]);
        let marker = [("claude-code", Some(named.as_str()))];
        of.queue(102, super::commits::made(&of.code, 61, &second, &marker));
    });
    fixture.drain_with(&mut machine);
    drop(machine);
    let links = fixture.links_at(&first, 72);
    assert!(
        links.iter().any(|(of, _, _)| *of == claude(&id)),
        "{links:?}"
    );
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
    // It is let go of by word, so that no program that another test starts keeps it.
    let other = fs::File::open(&theirs).unwrap();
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
        let at = theirs.clone();
        machine.instead_of_pause = Some(Box::new(move || {
            assert!(is_free(&at), "the lock behind the sign was taken");
        }));
        let ran = run_on(&["import", &file], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert_eq!(machine.pauses, 3);

        other.try_lock().unwrap();
        fixture.stop(1, &claude(CLAUDE_ID), &file);
        let mut machine = Disturbed::new(&fixture.code);
        fixture.drain_with(&mut machine);
        assert_eq!((machine.pauses, fixture.queued().len()), (0, 0));
        other.unlock().unwrap();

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

// REQ-LINK-008, REQ-STORE-007, REQ-CAPTURE-009 (ARCHITECTURE section 5.1, step 3): a drain finds that the commit of a session waits
// for it. Meanwhile the session's next event tells of a transcript of 34 MiB that reaches past the commit. The drain gives way to a
// command that reads, which drains. Its first round captures the session, has no room for another one, and notes that the commit does not wait any
// more. There it is killed. The first drain goes on, and does what it finds noted.
// model: Drain.QuietQueueIsDecided
#[test]
fn what_a_killed_drain_noted_between_two_turns_is_news() {
    let fixture = Fixture::with_store("sha1");
    let side = fixture.dir.at("side");
    git(&fixture.code, &["worktree", "add", "-q", &side, "side"]);
    let mut text = large('a', &fixture.code, 3, 34);
    fixture.tells('a', &text);
    fixture.says(1, 3, Phase::Stop, 'a', &fixture.code);
    fixture.drain_with(&mut at(&fixture, 5));
    assert_eq!(fixture.queued(), [""; 0]);
    let commit = fixture.made_by(2, 10, &fixture.code, Some('a'));
    // So the first round writes to the store.
    fixture.tells('d', &line('d', &side, 11, "elsewhere"));
    fixture.says(3, 11, Phase::Stop, 'd', &side);
    text += &line('a', &fixture.code, 12, "after the commit");

    let fixture = Rc::new(fixture);
    let mut machine = at(&fixture, 13);
    let (of, mut is_told) = (Rc::clone(&fixture), false);
    machine.meanwhile = Some(Box::new(move || {
        if !std::mem::replace(&mut is_told, true) {
            of.tells('a', &text);
            of.says(4, 12, Phase::Stop, 'a', &of.code);
            of.tells('b', &line('b', &side, 12, "elsewhere"));
            of.says(5, 12, Phase::Stop, 'b', &side);
        }
    }));
    let (of, was_killed) = (Rc::clone(&fixture), Rc::new(Cell::new(false)));
    let killed = Rc::clone(&was_killed);
    gives_way(&mut machine, &fixture, &[1], move || {
        assert_eq!(of.queued(), [name(2), name(4), name(5)]);
        assert!(of.tried().contains(&name(2)));
        let mut other = at(&of, 14);
        other.drains = true;
        let event = format!("{}/events/{}", of.register(), name(4));
        other.before_each = Some(Box::new(move || {
            if !fs::exists(&event).unwrap() {
                std::panic::resume_unwind(Box::new("killed"));
            }
        }));
        let layout = of.layout();
        let run = AssertUnwindSafe(|| drain(&mut &mut other, &layout, Purpose::Answer).is_ok());
        killed.set(std::panic::catch_unwind(run).is_err());
        assert_eq!(of.queued(), [name(2), name(5)]);
        assert!(!of.tried().contains(&name(2)));
    });
    fixture.drain_with(&mut machine);
    assert!(was_killed.get() && machine.pauses >= 3);
    drop(machine);
    fixture.drain_with(&mut at(&fixture, 20));
    assert_eq!(
        (fixture.queued(), fixture.log()),
        (Vec::new(), String::new())
    );
    assert!(fixture.has_link(&commit, 10, 'a'));
}
