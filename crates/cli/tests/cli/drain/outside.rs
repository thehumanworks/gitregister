//! Transcripts are taken only from the folders where the agents keep them (REQ-NFR-008, ARCHITECTURE section 7.2).

use std::fs;
use std::os::unix::fs::symlink;

use register_core::ids::SessionKey;

use super::{
    CLAUDE, CLAUDE_ID, CLAUDE_SUB, CODEX, CODEX_ID, CODEX_SUB, CODEX_SUB_ID, claude, codex, name,
};
use crate::disturbed::Disturbed;
use crate::scope::with;
use crate::{Fixture, run_on};

fn line(session: &SessionKey) -> String {
    format!("drain-capture outside session={}", session.id().as_str())
}

/// The path of an event of a session whose file is at `real`, outside the folders.
type Place = fn(&Fixture, &str) -> String;

// REQ-CAPTURE-008, REQ-NFR-008: the event is set aside at once, and of the file not a byte was read.
#[test]
fn a_transcript_outside_the_folders_is_not_read() {
    let itself: Place = |_, real| real.to_string();
    let link: Place = |fixture, real| {
        let link = fixture.of_agent("p/link.jsonl");
        symlink(real, &link).unwrap();
        link
    };
    let directory: Place = |fixture, real| {
        let real = real.rsplit_once('/').unwrap().0;
        let link = fixture.of_agent("p/link");
        symlink(real, &link).unwrap();
        format!("{link}/s.jsonl")
    };
    let up: Place = |fixture, _| fixture.of_agent("p/../../../../elsewhere/s.jsonl");
    let named_like: Place = |fixture, real| {
        let path = fixture.dir.at("home/.claude/projects-old/s.jsonl");
        crate::write(&path, &fs::read(real).unwrap());
        path
    };
    let own = || (claude(CLAUDE_ID), CLAUDE);
    let of_codex: Place = |fixture, _| fixture.place("p/s.jsonl", CODEX);
    let nobody: Place = |fixture, _| fixture.place("p/s.jsonl", CLAUDE);
    for (what, (session, text), place) in [
        ("itself", own(), itself),
        ("a link", own(), link),
        ("a link to a directory", own(), directory),
        ("up", own(), up),
        ("a name that begins alike", own(), named_like),
        (
            "the folder of another agent",
            (codex(CODEX_ID), CODEX),
            of_codex,
        ),
        (
            "an agent without a folder",
            (SessionKey::new("other:1").unwrap(), CLAUDE),
            nobody,
        ),
    ] {
        let fixture = Fixture::with_store("sha1");
        fixture.place("p/other.jsonl", "");
        let real = fixture.place("elsewhere/s.jsonl", text);
        let transcript = place(&fixture, &real);
        assert!(fs::exists(&transcript).unwrap(), "{what}");
        fixture.stop(1, &session, &transcript);
        let mut machine = Disturbed::new(&fixture.code);
        fixture.drain_with(&mut machine);
        let is_transcript = |path: &&String| path.ends_with(".jsonl");
        assert_eq!(machine.opened.iter().find(is_transcript), None, "{what}");
        assert_eq!(fixture.refs(), "", "{what}");
        assert_eq!(fixture.queued(), [""; 0], "{what}");
        assert_eq!(fixture.names("events/failed"), [name(1)], "{what}");
        assert_eq!(fixture.logged(), [line(&session)], "{what}");
    }
}

// REQ-CAPTURE-001: links within the folders are followed, and with a directory of its own the usual one counts too.
#[test]
fn a_transcript_in_any_folder_of_its_agent_is_captured() {
    let fixture = Fixture::with_store("sha1");
    let real = fixture.place("p/real/s.jsonl", CLAUDE);
    let link = fixture.of_agent("p/link.jsonl");
    symlink(&real, &link).unwrap();
    let moved = fixture.place("moved/projects/x/s.jsonl", CLAUDE);
    let archived = fixture.place("home/.codex/archived_sessions/s.jsonl", CODEX);
    for (session, transcript, text) in [
        (claude(CLAUDE_ID), link, CLAUDE),
        (claude(CLAUDE_ID), moved, CLAUDE),
        (codex(CODEX_ID), archived, CODEX),
    ] {
        fixture.stop(1, &session, &transcript);
        let config = fixture.dir.at("moved");
        let home = fixture.dir.at("home");
        let machine = with(
            &fixture.code,
            &[("HOME", &home), ("CLAUDE_CONFIG_DIR", &config)],
        );
        assert_eq!(run_on(&["drain"], machine).status, 0);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        assert_eq!(fixture.stored(&session), [text]);
    }
}

// REQ-CAPTURE-010: the file of a sub-session that leads out is not read either, and the session that started it is captured.
#[test]
fn a_sub_session_outside_the_folders_is_not_read() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    let real = fixture.place("elsewhere/sub.jsonl", CLAUDE_SUB);
    fixture.place("p/s/subagents/notes.txt", "");
    let link = fixture.of_agent("p/s/subagents/agent-a1b2c3d4e5f60718.jsonl");
    symlink(&real, &link).unwrap();
    let session = claude(CLAUDE_ID);
    fixture.stop(1, &session, &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert!(!machine.opened.contains(&link) && !machine.opened.contains(&real));
    assert_eq!(fixture.stored(&session), [CLAUDE]);
    assert_eq!(fixture.ledger().sessions().len(), 1);
    let sub = claude(&format!("{CLAUDE_ID}.a1b2c3d4e5f60718"));
    assert_eq!(fixture.logged(), [line(&sub)]);
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-CAPTURE-002: a thread of which one file leads out is not captured without that file, and not a byte of it is read.
#[test]
fn a_thread_with_a_file_outside_the_folders_is_not_read() {
    let fixture = Fixture::with_store("sha1");
    let session = codex(CODEX_ID);
    let first = format!("c/2026/11/03/rollout-2026-11-03T08-00-00-{CODEX_ID}.jsonl");
    let first = fixture.place(&first, CODEX);
    let real = fixture.place("elsewhere/next.jsonl", CODEX);
    let next = format!("rollout-2026-11-05T09-00-00-{CODEX_ID}_01a1aa31-5000.jsonl");
    let next = first.replace(first.rsplit_once('/').unwrap().1, &next);
    symlink(&real, &next).unwrap();
    fixture.stop(1, &session, &first);
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert!(!machine.opened.contains(&next) && !machine.opened.contains(&real));
    assert_eq!(fixture.refs(), "");
    assert_eq!(fixture.names("events/failed"), [name(1)]);
    assert_eq!(fixture.logged(), [line(&session)]);
}

// REQ-CAPTURE-010: every rollout of a day is asked which session started it, but not one that leads out.
#[test]
fn a_codex_sub_session_outside_the_folders_is_not_read() {
    let fixture = Fixture::with_store("sha1");
    let session = codex(CODEX_ID);
    let first = format!("c/2026/11/03/rollout-2026-11-03T08-00-00-{CODEX_ID}.jsonl");
    let first = fixture.place(&first, CODEX);
    let real = fixture.place("elsewhere/sub.jsonl", CODEX_SUB);
    let sub = format!("rollout-2026-11-03T09-00-00-{CODEX_SUB_ID}.jsonl");
    let sub = first.replace(first.rsplit_once('/').unwrap().1, &sub);
    symlink(&real, &sub).unwrap();
    fixture.stop(1, &session, &first);
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert!(!machine.opened.contains(&sub) && !machine.opened.contains(&real));
    assert_eq!(fixture.stored(&session), [CODEX]);
    assert_eq!(fixture.ledger().sessions().len(), 1);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
}

// REQ-NFR-008: a place outside is not looked at either, also when the thread that it names has a file in the folders.
#[test]
fn a_missing_file_outside_the_folders_leads_to_no_other() {
    let fixture = Fixture::with_store("sha1");
    let session = codex(CODEX_ID);
    let name_of = format!("rollout-2026-11-03T08-00-00-{CODEX_ID}.jsonl");
    fixture.place(&format!("c/2026/11/03/{name_of}"), CODEX);
    let beside = fixture.place("elsewhere/notes.txt", "");
    let named = beside.replace("notes.txt", &name_of);
    fixture.stop(1, &session, &named);
    fixture.drain();
    assert_eq!(fixture.refs(), "");
    assert_eq!(fixture.logged(), [line(&session)]);
}
