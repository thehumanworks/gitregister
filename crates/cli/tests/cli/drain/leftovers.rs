//! What killed writers left, and packing (REQ-STORE-007, DECISIONS D30 and D31).

use std::fs;

use register_cli::drain::{Purpose, drain};

use super::{CLAUDE, CLAUDE_ID, another_prompt, claude};
use crate::Fixture;
use crate::disturbed::{Disturbed, Fault};
use crate::plant::{object, point};
use crate::processes::{Counted, gits};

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

// REQ-STORE-007, D112: even a drain must sync the marker before dropping the last ref of another session.
// model: Draft.EvidenceSurvives, Draft.TypeOK
#[test]
fn a_drain_syncs_the_marker_before_discarding_a_session_draft() {
    for git in gits() {
        let fixture = Fixture::with_store("sha1");
        let store = fixture.store();
        let abandoned = crate::make::session(7);
        let id = abandoned.id().as_str();
        let manifest = crate::make::manifest(&abandoned, 1, b"old");
        let files = crate::plant::session_files(&manifest, b"old");
        let draft = format!("refs/register/tmp/1766430000000000000-2-3/{id}");
        let commit = crate::plant::commit(&store, &files);
        point(&store, &draft, commit.as_str());
        let before = fixture.refs();
        let session = claude(CLAUDE_ID);
        fixture.stop(1, &session, &fixture.place("p/s.jsonl", CLAUDE));
        let counted = Counted::new(&fixture, &git);

        let mut refused = Disturbed::on(counted.host());
        refused.unwritten = Some("/state/drafts/");
        fixture.drain_with(&mut refused);
        assert_eq!(fixture.refs(), before);
        assert!(fixture.names("state/drafts").is_empty());
        assert_eq!(fixture.queued(), [super::name(1)]);

        let mut cut = Disturbed::on(counted.host());
        cut.ends_after_writing = Some("/state/drafts/");
        fixture.drain_with(&mut cut);
        assert!(matches!(cut.fault, Some((at, Fault::EndsAfter)) if cut.changes.contains(&at)));
        drop(cut);
        assert_eq!(fixture.refs(), before);
        let marker = format!("{}/state/drafts/{id}", fixture.register());
        assert!(fs::read(&marker).unwrap().is_empty());
        assert_eq!(fixture.queued(), [super::name(1)]);

        fixture.drain_with(&mut Disturbed::on(counted.host()));
        assert!(!fixture.refs().contains("/tmp/"));
        assert_eq!(fixture.names("state/drafts"), [id]);
        assert!(fs::read(marker).unwrap().is_empty());
        assert_eq!(fixture.stored(&session), [CLAUDE]);
        assert!(fixture.queued().is_empty());
    }
}

/// 6,401 small objects weigh just more than the limit (D102).
fn plant_many(machine: &mut Disturbed) {
    machine.counts = vec![register_host::Output {
        status: 0,
        stdout: b"count: 6401\nsize: 25604\npacks: 0\nsize-pack: 0\n".to_vec(),
        stderr: Vec::new(),
    }];
}

// REQ-STORE-007, REQ-CAPTURE-008: packing takes its time, so a drain leaves it to the next one when a command waits.
#[test]
fn a_store_is_not_packed_while_a_command_waits() {
    let session = claude(CLAUDE_ID);
    let fixture = Fixture::with_store("sha256");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    let sign = format!("{}/lock.wait", fixture.register());
    let mut command = crate::real(&fixture.code);
    let mut machine = Disturbed::new(&fixture.code);
    plant_many(&mut machine);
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
    let mut machine = Disturbed::new(&fixture.code);
    plant_many(&mut machine);
    fixture.drain_with(&mut machine);
    assert!(packs(&fixture) > 0);
}

// REQ-STORE-007, DECISIONS D102: the detached drain packs a store that has many loose objects, after it has written. A
// drain that a command waits for does not.
#[test]
fn a_store_with_many_loose_objects_is_packed() {
    let session = claude(CLAUDE_ID);
    for (many, is_packed) in [(false, false), (true, true)] {
        let fixture = Fixture::with_store("sha256");
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.stop(1, &session, &transcript);
        let layout = fixture.layout();
        let mut machine = Disturbed::new(&fixture.code);
        if many {
            plant_many(&mut machine);
        }
        machine.drains = true;
        let done = drain(&mut &mut machine, &layout, Purpose::Answer);
        assert!(done.is_ok());
        assert!(!machine.git.iter().any(|command| command.contains(" gc ")));
        assert_eq!(packs(&fixture), 0);

        // It writes nothing, so it does not look at the number of objects either.
        fixture.stop(2, &session, &transcript);
        fixture.drain_with(&mut machine);
        assert_eq!(packs(&fixture), 0);

        fixture.place("p/s.jsonl", [CLAUDE, &another_prompt("x")].concat());
        fixture.stop(3, &session, &transcript);
        fixture.drain_with(&mut machine);
        assert_eq!(packs(&fixture) > 0, is_packed);
        assert_eq!(fixture.log(), "");
        assert_eq!(fixture.stored(&session).len(), 1);
    }
}

// REQ-CAPTURE-008, DECISIONS D102: a store that cannot be packed is as good as before.
#[test]
fn a_failure_to_pack_is_logged_and_changes_nothing_else() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    plant_many(&mut machine);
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
