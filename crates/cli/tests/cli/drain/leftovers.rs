//! What killed writers left, and packing (REQ-STORE-007, DECISIONS D30 and D31).

use std::fs;

use register_cli::drain::{Packing, drain};
use register_kernel::sha256::hex_digest;

use super::{CLAUDE, CLAUDE_ID, another_prompt, claude};
use crate::Fixture;
use crate::disturbed::Disturbed;
use crate::plant::{object, point};

const WRITERS: [&str; 3] = ["fast-import", "update-ref", " gc "];

fn writes(machine: &Disturbed) -> usize {
    let is_write = |command: &&String| WRITERS.iter().any(|word| command.contains(word));
    machine.git.iter().filter(is_write).count()
}

fn packs(fixture: &Fixture) -> usize {
    let names = fixture.names("store.git/objects/pack");
    names.iter().filter(|name| name.ends_with(".pack")).count()
}

// REQ-STORE-007: a drain that writes first takes away what a killed one left.
#[test]
fn what_a_killed_writer_left_is_gone_after_a_drain_that_writes() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    fixture.drain();
    let store = fixture.store();
    let head = fixture.refs().split(' ').next().unwrap().to_string();
    point(
        &store,
        "refs/register/tmp/1766430000000000000-2-3/ledger",
        &head,
    );
    let unfinished = format!("{store}/objects/tmp_obj_Ab12");
    fs::write(&unfinished, "half").unwrap();

    // Nothing to do: nothing is taken, started or changed.
    let before = fixture.everything();
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert_eq!((machine.locked, writes(&machine)), (0, 0));
    assert_eq!(fixture.everything(), before);

    fixture.place("p/s.jsonl", [CLAUDE, &another_prompt("x")].concat());
    fixture.stop(2, &session, &transcript);
    fixture.drain();
    assert!(!fs::exists(&unfinished).unwrap());
    assert!(!fixture.refs().contains("/tmp/"), "{}", fixture.refs());
}

/// Git takes the number of files in `objects/17` for the 256th part of all.
fn plant_many(fixture: &Fixture) {
    let texts = (0u64..).map(|number| number.to_string());
    let is_there = |text: &String| {
        let bytes = format!("blob {}\0{text}", text.len());
        hex_digest(bytes.as_bytes()).starts_with("17")
    };
    for text in texts.filter(is_there).take(30) {
        object(&fixture.store(), "blob", text.as_bytes());
    }
}

// REQ-STORE-007, DECISIONS D30: the detached drain packs a store that has many loose objects, after it has written. A
// drain that a command waits for does not.
#[test]
fn a_store_with_many_loose_objects_is_packed() {
    let session = claude(CLAUDE_ID);
    for (many, is_packed) in [(false, false), (true, true)] {
        let fixture = Fixture::with_store("sha256");
        if many {
            plant_many(&fixture);
        }
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.stop(1, &session, &transcript);
        let layout = fixture.layout();
        let mut machine = Disturbed::new(&fixture.code);
        machine.drains = true;
        let done = drain(&mut &mut machine, &layout, Packing::Never);
        assert!(done.is_ok());
        assert!(!machine.git.iter().any(|command| command.contains(" gc ")));
        assert_eq!(packs(&fixture), 0);

        // It writes nothing, so it does not look at the number of objects either.
        fixture.stop(2, &session, &transcript);
        fixture.drain();
        assert_eq!(packs(&fixture), 0);

        fixture.place("p/s.jsonl", [CLAUDE, &another_prompt("x")].concat());
        fixture.stop(3, &session, &transcript);
        fixture.drain();
        assert_eq!(packs(&fixture) > 0, is_packed);
        assert_eq!(fixture.log(), "");
        assert_eq!(fixture.stored(&session).len(), 1);
    }
}

// REQ-CAPTURE-008, DECISIONS D30: a store that cannot be packed is as good as before.
#[test]
fn a_failure_to_pack_is_logged_and_changes_nothing_else() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    machine.refuses = Some(" gc ");
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.stored(&session), [CLAUDE]);
    assert_eq!(fixture.queued(), [""; 0]);
    assert_eq!(fixture.logged(), ["drain-pack killed signal=9"]);
}
