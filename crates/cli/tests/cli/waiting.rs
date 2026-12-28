//! What a person is told while a command waits for another one (REQ-INST-005, ARCHITECTURE section 7.5). What the program
//! writes, and when, is in `install/serial.rs`.

use std::sync::{Arc, Mutex};

use crate::disturbed::Disturbed;
use crate::drain::{CLAUDE, CLAUDE_ID, claude};
use crate::{Fixture, REFUSED, Ran, WAITS, run_on};

/// The pauses of 50 ms in a second.
const SECOND: usize = 20;

/// The pauses in the ten seconds of one wait.
const ALL: usize = 199;

/// What a command says that finds the lock busy so many times, and after which pauses that was said already.
fn waiting(machine: &mut Disturbed, busy: usize, arguments: &[&str]) -> (Ran, Vec<usize>) {
    let said_after = Arc::new(Mutex::new(Vec::new()));
    let (said, seen) = (machine.said.clone(), said_after.clone());
    let mut pauses = 0;
    // A pause begins when all is said that the last answer of the lock led to.
    machine.instead_of_pause = Some(Box::new(move || {
        if !said.text().is_empty() {
            seen.lock().unwrap().push(pauses);
        }
        pauses += 1;
    }));
    (machine.busy, machine.pauses) = (busy, 0);
    let ran = run_on(arguments, &mut *machine);
    machine.instead_of_pause = None;
    let said_after = said_after.lock().unwrap().clone();
    (ran, said_after)
}

// REQ-INST-005: it is said after a second and once, however long the wait is, and not when the lock comes within that second.
// What the command prints and its status are those of one that did not wait, and the refusal is today's.
#[test]
fn a_person_is_told_after_a_second() {
    let link = ["link", "HEAD", "codex:one", "--json"];
    let at_once = Fixture::with_store("sha1");
    let usual = run_on(&link, &mut Disturbed::new(&at_once.code));
    assert_eq!((usual.status, usual.err.as_str()), (0, ""));
    for (busy, said) in [(0, ""), (SECOND, ""), (SECOND + 1, WAITS), (ALL, WAITS)] {
        let fixture = Fixture::with_store("sha1");
        let mut machine = Disturbed::new(&fixture.code);
        let (ran, said_after) = waiting(&mut machine, busy, &link);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{busy}");
        assert_eq!(ran.out, usual.out, "{busy}");
        assert_eq!((machine.said.text().as_str(), machine.pauses), (said, busy));
        assert_eq!(said_after, (SECOND..busy).collect::<Vec<_>>());
    }
    let fixture = Fixture::with_store("sha1");
    let mut machine = Disturbed::new(&fixture.code);
    let (ran, _) = waiting(&mut machine, usize::MAX, &link);
    assert_eq!(ran.status, 2);
    assert_eq!(ran.err, REFUSED);
    assert_eq!((machine.said.text().as_str(), machine.pauses), (WAITS, ALL));
}

// REQ-INST-005: the second counts from the first wait of the command, whatever number of locks it wants, and one word is
// enough for all of them. A machine is that of one command.
#[test]
fn several_waits_of_a_command_count_together() {
    let fixture = Fixture::with_store("sha1");
    let link = ["link", "HEAD", "codex:one"];
    let half = SECOND / 2;
    for (second, said) in [(half, ""), (half + 1, WAITS)] {
        let mut machine = Disturbed::new(&fixture.code);
        assert_eq!(waiting(&mut machine, half, &link).0.status, 0);
        assert_eq!(machine.said.text(), "");
        assert_eq!(waiting(&mut machine, second, &link).0.status, 0);
        assert_eq!(machine.said.text(), said);
        assert_eq!(waiting(&mut machine, ALL, &link).0.status, 0);
        assert_eq!(machine.said.text(), WAITS);
    }
}

// REQ-INST-005, REQ-NFR-004: a command that nobody typed waits as long and tells nobody, although it asks for the lock as one
// that somebody typed. The drain of a hook is a different wait, and is silent on any machine.
#[test]
fn nobody_is_told_of_a_command_in_the_background() {
    let fixture = Fixture::with_store("sha1");
    let mut machine = Disturbed::new(&fixture.code);
    machine.waits = None;
    let link = ["link", "HEAD", "codex:one"];
    let (ran, _) = waiting(&mut machine, usize::MAX, &link);
    assert_eq!((ran.status, ran.err.as_str()), (2, REFUSED));
    assert_eq!((machine.said.text().as_str(), machine.pauses), ("", ALL));

    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    let (ran, _) = waiting(&mut machine, usize::MAX, &["drain"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(machine.said.text(), "");
    assert!(machine.pauses >= ALL, "it waited {} times", machine.pauses);
}
