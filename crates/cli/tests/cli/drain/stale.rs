//! What this clone remembers of a transcript that did not change counts only while the store has what it gave.

use std::fs;

use register_core::ids::SessionKey;
use register_kernel::names::session_ref;

use super::{CLAUDE, CLAUDE_ID, all_states, another_prompt, claude};
use crate::binary::{path, shell};
use crate::disturbed::Disturbed;
use crate::{Fixture, git};

/// Changes the tree of the session in the store as a line of `git fast-import` says.
fn change(fixture: &Fixture, name: &str, line: &str) {
    let stream = format!(
        "commit {name}\ncommitter x <x@localhost> 1 +0000\ndata 0\nfrom {name}^0\n{line}\n\n"
    );
    crate::write(&fixture.dir.at("stream"), stream.as_bytes());
    let script = format!("git fast-import --quiet < '{}'", fixture.dir.at("stream"));
    let output = shell(&script, &fixture.store(), &path());
    assert!(output.status.success(), "{output:?}");
}

/// Drains one more event of the session, and gives how often its transcript was read.
fn reads(fixture: &Fixture, session: &SessionKey, transcript: &str) -> usize {
    fixture.stop(9, session, transcript);
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    machine.reads_of(transcript)
}

// REQ-CAPTURE-005, REQ-STORE-007: the whole ref of the session is gone, or its tree has lost the snapshot or one of its two
// files. The next event brings it back, although the transcript is the same.
#[test]
fn a_snapshot_that_the_store_has_lost_is_captured_again() {
    let session = claude(CLAUDE_ID);
    let name = session_ref(session.id().as_str()).unwrap();
    for lost in ["", "snapshots", "manifest", "transcript"] {
        let fixture = Fixture::with_store("sha1");
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        assert_eq!(reads(&fixture, &session, &transcript), 1);
        assert_eq!(reads(&fixture, &session, &transcript), 0);
        let snapshot = fixture.current(&session).remove(0);
        let removed = match lost {
            "" => {
                git(fixture.store(), &["update-ref", "-d", &name]);
                None
            }
            "snapshots" => Some("snapshots".to_string()),
            file => Some(format!("snapshots/{}/{file}", snapshot.as_str())),
        };
        if let Some(removed) = removed {
            change(&fixture, &name, &format!("D {removed}"));
        }
        assert_eq!(reads(&fixture, &session, &transcript), 1, "{lost}");
        assert_eq!(fixture.stored(&session), [CLAUDE], "{lost}");
        assert_eq!(fixture.current(&session), [snapshot], "{lost}");
        assert_eq!(reads(&fixture, &session, &transcript), 0, "{lost}");
    }
}

// REQ-CAPTURE-005: what gave a snapshot that another one replaced since then is looked at, also when the file and what this
// clone remembers of it are both as they were (a restored backup), and its files are still in the tree.
#[test]
fn a_snapshot_that_is_not_current_is_not_taken_for_the_answer() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    assert_eq!(reads(&fixture, &session, &transcript), 1);
    let paths = all_states(&session).map(|name| format!("{}/state/{name}", fixture.register()));
    let name = session_ref(session.id().as_str()).unwrap();
    let place = format!("snapshots/{}", fixture.current(&session)[0].as_str());
    let tree = git(fixture.store(), &["rev-parse", &format!("{name}:{place}")]);
    let old = paths.clone().map(|path| fs::read(path).unwrap());
    let grown = [CLAUDE, &another_prompt("More.")].concat();
    fixture.place("p/s.jsonl", &grown);
    assert_eq!(reads(&fixture, &session, &transcript), 1);

    assert_eq!(fixture.stored(&session), [grown.as_str()]);
    change(
        &fixture,
        &name,
        &format!("M 040000 {} {place}", tree.trim_end()),
    );
    fixture.place("p/s.jsonl", CLAUDE);
    for (path, content) in paths.iter().zip(&old) {
        fs::write(path, content).unwrap();
    }
    assert_eq!(reads(&fixture, &session, &transcript), 1);
    assert!(fixture.stored(&session).contains(&grown));
}
