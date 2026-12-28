//! What was worked out from the transcript of a purged session, and the events that wait for it.

use super::*;
use crate::drain::{CLAUDE, CLAUDE_ID, another_prompt, claude};

/// Puts a session of Claude Code in a clone, as its hooks do, and leaves another event of it waiting. Gives its key.
fn recorded_by_hooks(one: &Fixture) -> register_core::ids::SessionKey {
    let session = claude(CLAUDE_ID);
    // It worked here and nowhere else, or a sync would hold it back.
    let text = format!("{CLAUDE}{}", another_prompt(MARKER)).replace("/work/garden", &one.code);
    let transcript = one.place("p/s.jsonl", text);
    one.stop(1, &session, &transcript);
    one.drain_with(&mut Disturbed::new(&one.code));
    let id = session.id().as_str().to_string();
    for state in ["captured", "facts", "sessions"] {
        assert_eq!(one.names(&format!("state/{state}")), [&*id], "{state}");
    }
    one.stop(2, &session, &transcript);
    session
}

/// Puts an event of the session among those that were set aside, where no drain takes it.
fn sets_aside(one: &Fixture, session: &register_core::ids::SessionKey) {
    one.stop(3, session, &one.of_agent("p/s.jsonl"));
    let events = format!("{}/events", one.register());
    fs::create_dir_all(format!("{events}/failed")).unwrap();
    let name = crate::drain::name(3);
    fs::rename(
        format!("{events}/{name}"),
        format!("{events}/failed/{name}"),
    )
    .unwrap();
}

fn has_state(one: &Fixture) -> bool {
    let of = |state: &str| one.names(&format!("state/{state}"));
    let states = ["captured", "facts", "sessions"].map(of).concat();
    !states.is_empty() || !one.queued().is_empty() || !one.names("events/failed").is_empty()
}

// REQ-PRIV-002: the state files that were made from the transcript go, and the events that wait, where the session is purged
// and where the tombstone comes with a `fetch`.
#[test]
fn the_state_goes_with_the_session() {
    for git_program in gits() {
        let two = Two::sharing("all", git_program);
        let session = recorded_by_hooks(&two.a);
        two.a.ok(&["link", "HEAD", session.as_str()]);
        two.sync(&two.a, &[], 0);
        sets_aside(&two.a, &session);
        recorded_by_hooks(&two.b);
        let source = text(
            &purge_on(&mut two.machine(&two.a), session.as_str(), 0),
            "sourceFile",
        );
        assert!(fs::exists(source).unwrap());
        assert!(!has_state(&two.a) && !two.a.holds(MARKER));
        assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
        assert!(!has_state(&two.b) && !two.b.holds(MARKER));
    }
}

// REQ-PRIV-002: a program that was killed while it wrote the state of the session left a file that no listing shows. It goes
// too, where the session is purged and where the tombstone comes with a `fetch`; until it is gone the removal is open.
#[test]
fn an_unfinished_state_file_goes_with_the_session() {
    for part in ["captured", "facts", "sessions"] {
        let two = Two::sharing("all", gits()[0].clone());
        let session = recorded_by_hooks(&two.a);
        two.a.ok(&["link", "HEAD", session.as_str()]);
        two.sync(&two.a, &[], 0);
        recorded_by_hooks(&two.b);
        let unfinished = |one: &Fixture| {
            let path = format!("{}/state/{part}/.gitregister.tmp", one.register());
            fs::write(&path, MARKER).unwrap();
            path
        };
        let path = unfinished(&two.a);
        let mut machine = two.machine(&two.a);
        machine.keeps = Some("/.gitregister.tmp");
        let done = purge_on(&mut machine, session.as_str(), 2);
        assert!(text(&done, "error").contains(&path), "{done:?}");
        let note = two.a.note(session.as_str());
        assert!(fs::exists(&note).unwrap());
        purge_on(&mut two.machine(&two.a), session.as_str(), 0);
        assert!(!fs::exists(note).unwrap());
        assert!(!fs::exists(path).unwrap() && !two.a.holds(MARKER));

        let path = unfinished(&two.b);
        assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
        assert!(!fs::exists(path).unwrap() && !two.b.holds(MARKER));
    }
}

// REQ-PRIV-002: a state file that cannot be removed is said, by whoever removes it.
#[test]
fn a_state_file_that_stays_is_said() {
    for part in [
        "state/captured/",
        "state/facts/",
        "state/sessions/",
        "/events/",
    ] {
        let two = Two::sharing("all", gits()[0].clone());
        let session = recorded_by_hooks(&two.a);
        two.a.ok(&["link", "HEAD", session.as_str()]);
        two.sync(&two.a, &[], 0);
        sets_aside(&two.a, &session);
        recorded_by_hooks(&two.b);
        let mut machine = two.machine(&two.a);
        machine.keeps = Some(part);
        let done = purge_on(&mut machine, session.as_str(), 2);
        assert!(text(&done, "error").contains(part), "{part}");
        purge_on(&mut two.machine(&two.a), session.as_str(), 0);
        assert!(!has_state(&two.a));
        let mut machine = two.machine(&two.b);
        machine.keeps = Some(part);
        assert_eq!(run_on(&["fetch"], &mut machine).status, 2, "{part}");
        assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
        assert!(!has_state(&two.b), "{part}");
    }
}

// REQ-PRIV-002: the source is known by the event of a hook alone, when nothing was captured from it yet.
#[test]
fn the_source_that_only_a_hook_named_is_told() {
    let fixture = Fixture::with_store("sha1");
    let session = recorded_by_hooks(&fixture);
    let id = session.id().as_str();
    fs::remove_file(format!("{}/state/captured/{id}", fixture.register())).unwrap();
    // A command that drains first would capture it again.
    for name in fixture.queued() {
        fs::remove_file(format!("{}/events/{name}", fixture.register())).unwrap();
    }
    let ran = fixture.run(&["purge", session.as_str(), "--json"]);
    assert_eq!(
        text(&ran.json(), "sourceFile"),
        fixture.of_agent("p/s.jsonl")
    );
}

// REQ-PRIV-002, REQ-CAPTURE-008: a hook that names a file outside the folder of the agent. The session was purged, so the event
// is dropped before anybody asks where its file lies, and is not set aside.
#[test]
fn an_event_with_a_file_elsewhere_is_dropped_too() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("elsewhere/s.jsonl", CLAUDE);
    fixture.ok(&["purge", session.as_str()]);
    fixture.stop(1, &session, &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert_eq!(
        (fixture.queued(), fixture.names("events/failed")),
        (vec![], vec![])
    );
    assert_eq!(
        (machine.reads_of(&transcript), fixture.log()),
        (0, String::new())
    );
}

// REQ-PRIV-002, REQ-CAPTURE-005: the agent goes on after its session was purged. A hook's event then makes the state of the
// session again, by which the drain knows of it, and nothing else: no ref, no content, and in that file no prompt, answer or
// path of a file that was edited (DECISIONS D87 point 1). The next purge takes it away.
#[test]
fn a_later_event_brings_back_the_state_of_the_session_alone() {
    for git_program in gits() {
        let two = Two::sharing("all", git_program);
        let one = &two.a;
        let session = recorded_by_hooks(one);
        for name in one.queued() {
            fs::remove_file(format!("{}/events/{name}", one.register())).unwrap();
        }
        purge_on(&mut two.machine(one), session.as_str(), 0);
        assert!(!has_state(one));
        let refs = one.refs();
        let before = one.everything();

        let more = another_prompt(&format!("{MARKER} again"));
        let text = format!("{CLAUDE}{}{more}", another_prompt(MARKER));
        let transcript = one.place("p/s.jsonl", text.replace("/work/garden", &one.code));
        one.stop(4, &session, &transcript);
        one.said_here(5, register_core::event::Phase::End, &session, &transcript);
        for _ in 0..2 {
            one.drain_with(&mut two.machine(one));
        }
        let id = session.id().as_str().to_string();
        let path = format!("{}/state/sessions/{id}", one.register());
        let now = one.everything();
        let new: Vec<_> = now
            .keys()
            .filter(|path| !before.contains_key(*path))
            .collect();
        assert_eq!(new.len(), 1, "{new:?}");
        assert!(new[0].ends_with(format!("state/sessions/{id}")), "{new:?}");
        assert_eq!(one.refs(), refs);
        assert!(!one.holds(MARKER) && one.queued().is_empty());
        let content = fs::read_to_string(&path).unwrap();
        for word in [
            MARKER,
            "plan.txt",
            "north.txt",
            "shed.txt",
            "garden",
            "prompt",
            "text",
        ] {
            assert!(!content.contains(word), "{word}");
        }

        purge_on(&mut two.machine(one), session.as_str(), 0);
        assert!(!fs::exists(path).unwrap() && !has_state(one));
    }
}

// REQ-PRIV-002: the same for the command that does again what a killed run did not finish.
#[test]
fn a_state_file_that_stays_when_it_is_done_again_is_said() {
    for command in ["sync", "fetch"] {
        let two = Two::with_session("all", gits()[0].clone());
        let mut machine = two.machine(&two.a);
        machine.refuses = Some(" gc ");
        purge_on(&mut machine, SESSION, 2);
        let id = key(SESSION).id().as_str().to_string();
        let path = format!("{}/state/facts/{id}", two.a.register());
        crate::write(&path, MARKER.as_bytes());
        let mut machine = two.machine(&two.a);
        machine.keeps = Some("state/facts/");
        let ran = run_on(&[command], &mut machine);
        assert_eq!(ran.status, 2, "{command}");
        assert!(ran.err.contains(&path), "{}", ran.err);
    }
}

// REQ-PRIV-002: this clone is done and a remote is not. What only waits for the remote does nothing here any more; a `purge` by a
// person does all of it again.
#[test]
fn a_clone_that_is_done_does_not_begin_again_for_a_remote() {
    let two = Two::with_session("all", gits()[0].clone());
    fs::rename(&two.remote, two.a.dir.at("away.git")).unwrap();
    two.purge(&two.a, 2);
    assert!(!two.a.is_open_here() && !two.a.waits(SESSION).is_empty());
    let id = key(SESSION).id().as_str().to_string();
    let path = format!("{}/state/facts/{id}", two.a.register());
    crate::write(&path, MARKER.as_bytes());
    for command in ["sync", "fetch"] {
        let mut machine = two.machine(&two.a);
        run_on(&[command], &mut machine);
        let packs = machine.git.iter().filter(|git| git.contains(" gc "));
        assert_eq!(packs.count(), 0, "{command}");
    }
    let mut machine = two.machine(&two.a);
    machine.keeps = Some("state/facts/");
    let ran = run_on(&["purge", SESSION], &mut machine);
    assert!(ran.status == 2 && ran.err.contains(&path), "{ran:?}");
    assert!(two.a.is_open_here());
    two.purge(&two.a, 2);
    assert!(!fs::exists(&path).unwrap() && !two.a.is_open_here());
}
