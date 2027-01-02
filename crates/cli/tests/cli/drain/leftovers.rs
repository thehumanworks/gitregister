//! What killed writers left, and packing (REQ-STORE-007, DECISIONS D30 and D31).

use std::fs;

use register_cli::drain::{Purpose, drain};
use register_kernel::sha256::hex_digest;

use super::{CLAUDE, CLAUDE_ID, another_prompt, claude};
use crate::disturbed::{Disturbed, Fault};
use crate::plant::{git_with, object, point};
use crate::processes::{Counted, gits};
use crate::repair::beside_git::{lacking, take_all_out};
use crate::{Fixture, copy};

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
    assert_eq!(machine.looked_for_waiting, 0);
    assert_eq!(fixture.everything(), before);

    fixture.place("p/s.jsonl", [CLAUDE, &another_prompt("x")].concat());
    fixture.stop(2, &session, &transcript);
    fixture.drain();
    assert!(!fs::exists(&unfinished).unwrap());
    assert!(!fixture.refs().contains("/tmp/"), "{}", fixture.refs());
}

/// Git takes the number of files in `objects/17` for the 256th part of all. The names are those of a store with SHA-256.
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

// REQ-STORE-007, REQ-CAPTURE-008: packing takes its time, so a drain leaves it to the next one when a command waits.
#[test]
fn a_store_is_not_packed_while_a_command_waits() {
    let session = claude(CLAUDE_ID);
    let fixture = Fixture::with_store("sha256");
    plant_many(&fixture);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    let sign = format!("{}/lock.wait", fixture.register());
    let mut command = crate::real(&fixture.code);
    let mut machine = Disturbed::new(&fixture.code);
    machine.meanwhile = Some(Box::new(move || crate::take(&mut command, &sign)));
    // This one fails and stays, and that is no reason to wait for another turn.
    let gone = claude("gone");
    fixture.stop(2, &gone, &fixture.of_agent("p/gone"));
    fixture.drain_with(&mut machine);
    assert_eq!((machine.pauses, packs(&fixture)), (0, 0));
    assert_eq!(fixture.queued(), [crate::drain::name(2)]);
    drop(machine);

    fixture.place("p/s.jsonl", [CLAUDE, &another_prompt("x")].concat());
    fixture.stop(3, &session, &transcript);
    fixture.drain();
    assert!(packs(&fixture) > 0);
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
        let done = drain(&mut &mut machine, &layout, Purpose::Answer);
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

// REQ-STORE-007, DECISIONS D72, D76, D102: a drain that wrote gives the store the settings that it lacks, also when Git then finds
// that there is nothing to pack. What its own Git drops it says itself: without locks nothing.
#[test]
fn a_drain_gives_the_store_the_settings_that_it_lacks() {
    for without_locks in [false, true] {
        let fixture = Fixture::with_store("sha1");
        let session = claude(CLAUDE_ID);
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        take_all_out(&fixture.store());
        fixture.stop(1, &session, &transcript);
        let mut machine = Disturbed::new(&fixture.code);
        machine.without_locks = without_locks;
        fixture.drain_with(&mut machine);
        assert_eq!(lacking(&fixture.store()), [""; 0]);
        assert_eq!((packs(&fixture), fixture.log()), (0, String::new()));
        let is_gc = |command: &&String| command.contains(" gc ");
        let gc = machine.git.iter().find(is_gc).unwrap();
        assert!(gc.contains("gc.packRefs=true"), "{gc}");
        let kept = if without_locks {
            "never"
        } else {
            "2.weeks.ago"
        };
        assert!(gc.contains(&format!("gc.pruneExpire={kept}")), "{gc}");
        drop(machine);

        // One that writes nothing leaves them alone too.
        take_all_out(&fixture.store());
        fixture.stop(2, &session, &transcript);
        fixture.drain();
        assert_eq!(lacking(&fixture.store()).len(), 6);
    }
}

// REQ-STORE-007, REQ-CAPTURE-008: the settings are missing, and the drain that writes them ends, or a call of it fails, anywhere. The
// `config` is the old one or the new one, never a part of one, and the next drain with something to write goes on from there.
#[test]
fn a_drain_that_ends_anywhere_leaves_a_whole_config() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    let config = format!("{}/config", fixture.store());
    take_all_out(&fixture.store());
    fixture.stop(1, &session, &transcript);
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let old = fs::read(&config).unwrap();
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    let (calls, changes) = (machine.calls, machine.changes.clone());
    drop(machine);
    let new = fs::read(&config).unwrap();
    assert_ne!(old, new);

    let ends = changes.into_iter().map(|at| (at, Fault::EndsAfter));
    let faults = ends.chain((1..=calls).map(|at| (at, Fault::Fails)));
    let mut found = [0, 0];
    for (at, fault) in faults {
        copy(&start, &register);
        let mut machine = Disturbed::new(&fixture.code);
        machine.fault = Some((at, fault));
        fixture.drain_with(&mut machine);
        drop(machine);
        let now = fs::read(&config).unwrap();
        assert!(now == old || now == new, "{fault:?} at {at}");
        found[usize::from(now == new)] += 1;

        fixture.place("p/s.jsonl", [CLAUDE, &another_prompt("x")].concat());
        fixture.stop(2, &session, &transcript);
        fixture.drain();
        assert_eq!(lacking(&fixture.store()), [""; 0], "{fault:?} at {at}");
        assert_eq!(fixture.queued(), [""; 0], "{fault:?} at {at}");
        fixture.place("p/s.jsonl", CLAUDE);
    }
    assert!(found[0] > 3 && found[1] > 3, "{found:?}");
}

/// A pack of one object that no ref needs, without its index. Gives its path without its ending.
fn unindexed(fixture: &Fixture) -> String {
    let store = fixture.store();
    let blob = object(&store, "blob", b"of nobody");
    let start = format!("{store}/objects/pack/pack");
    let hash = git_with(&store, &["pack-objects", "-q", &start], blob.as_bytes());
    let pack = format!("{start}-{}", hash.trim());
    fs::remove_file(format!("{pack}.idx")).unwrap();
    pack
}

// REQ-STORE-007, REQ-CAPTURE-008, DECISIONS D76, D80: a `git gc` was killed between its two names, and nobody types anything. The next
// drain gives the pack its index and packs, with the older Git too, which would delete the pack. While that `gc` can be at work
// the drain records what there is and packs nothing, and the log says so.
// model: Store.ADrainCanPack, Store.APackWithoutItsIndexStays
#[test]
fn a_drain_packs_after_a_killed_gc() {
    for program in gits() {
        for file in [None, Some("gc.pid"), Some("gc.pid.lock")] {
            let fixture = Fixture::with_store("sha256");
            plant_many(&fixture);
            let pack = unindexed(&fixture);
            if let Some(file) = file {
                fs::write(format!("{}/{file}", fixture.store()), "1 another-machine").unwrap();
            }
            let session = claude(CLAUDE_ID);
            fixture.stop(1, &session, &fixture.place("p/s.jsonl", CLAUDE));
            let mut machine = Disturbed::on(Counted::new(&fixture, &program).host());
            machine.now = register_host::Host::now(&crate::real(&fixture.code));
            fixture.drain_with(&mut machine);
            let has_packed = machine.git.iter().any(|command| command.contains(" gc "));
            drop(machine);
            assert_eq!(fixture.stored(&session), [CLAUDE]);
            assert_eq!(has_packed, file.is_none(), "{file:?}");
            let is_whole = |end: &str| fs::exists(format!("{pack}.{end}")).unwrap();
            if file.is_some() {
                assert_eq!(fixture.logged(), ["drain-pack unreadable"], "{file:?}");
                assert!(is_whole("pack") && !is_whole("idx"), "{file:?}");
            } else {
                assert_eq!(fixture.log(), "");
                assert!(is_whole("idx"));
                assert!(packs(&fixture) > 1);
            }
        }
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

// REQ-STORE-007, REQ-CAPTURE-008, REQ-INST-006, DECISIONS D101: Git cannot write the ref of a session while somebody else's ref is in its
// way. The event stays, is counted, and is set aside after three drains. When the person has run the command that `repair` prints, the
// next drain records it.
// model: Drain.QueuedIsNeverLost, Store.TheLedgerCatchesUp
#[test]
fn captures_wait_behind_a_ref_in_the_way() {
    for is_ledger in [false, true] {
        let fixture = Fixture::with_store("sha1");
        let session = claude(CLAUDE_ID);
        let own = register_kernel::names::session_ref(session.id().as_str()).unwrap();
        let name = match is_ledger {
            true => "refs/register/ledger/x".to_string(),
            false => own.rsplit_once('/').unwrap().0.to_string(),
        };
        point(
            &fixture.store(),
            &name,
            &object(&fixture.store(), "blob", b"x"),
        );
        fixture.stop(1, &session, &fixture.place("p/s.jsonl", CLAUDE));
        let waits = |fixture: &Fixture| {
            let status = fixture.run(&["status"]);
            assert_eq!(status.status, 0, "{}", status.err);
            status.out
        };
        for tries in 1..=3 {
            fixture.drain_with(&mut Disturbed::new(&fixture.code));
            let is_aside = tries == 3;
            assert_eq!(fixture.queued().len(), usize::from(!is_aside), "{tries}");
            let aside = fixture.names("events/failed");
            assert_eq!(aside.len(), usize::from(is_aside), "{tries}: {aside:?}");
            let said = waits(&fixture);
            let counted = if is_aside { "1 failed" } else { "1 event" };
            assert!(said.contains(counted), "{tries}: {said}");
        }
        let ran = fixture.run(&["repair"]);
        assert_eq!(ran.status, 2, "{}", ran.out);
        let start = format!("  remains: {name} is in the way");
        let line = ran.out.lines().find(|line| line.starts_with(&start));
        let (_, command) = line.unwrap().split_once("delete it with: ").unwrap();
        let (command, _) = command.split_once("; what ").unwrap();
        let shell = std::process::Command::new("/bin/sh")
            .envs([crate::support::ceiling()])
            .args(["-c", command])
            .status();
        assert!(shell.unwrap().success(), "{command}");
        fixture.wait_for_lock();
        let ran = fixture.run(&["repair"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        fixture.drain_with(&mut Disturbed::new(&fixture.code));
        assert_eq!(fixture.stored(&session), [CLAUDE]);
        assert!(fixture.queued().is_empty());
    }
}
