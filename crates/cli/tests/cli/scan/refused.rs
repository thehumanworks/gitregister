//! What `scan` does not take, and what it says of that.

use std::os::unix::fs::symlink;

use register_core::json::Json;

use super::traces::waits;
use super::{number, rollout};
use crate::disturbed::Disturbed;
use crate::drain::commits::link;
use crate::drain::{CODEX, CODEX_ID, codex};
use crate::import::{packed, without_zstd};
use crate::{Fixture, Ran, run_on};

/// A repository in which a session of Codex can be found.
fn with_a_session() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let commit = fixture.commit(11, &["x"]);
    fixture.place_codex(fixture.told(CODEX, &commit));
    fixture
}

fn scan_on(machine: &mut Disturbed, arguments: &[&str]) -> Ran {
    machine.now = super::SCANNED * 1_000_000_000;
    machine.drains = true;
    run_on(&[&["scan"], arguments].concat(), machine)
}

/// The refused files of a document that are of any number.
fn refused(document: &Json) -> Vec<(String, u64)> {
    let Some(Json::Object(members)) = document.get("files").and_then(|of| of.get("refused")) else {
        panic!("{document:?}");
    };
    let members = members.iter();
    let members = members.map(|(name, count)| (name.to_string(), count.as_u64().unwrap()));
    members.filter(|(_, count)| *count > 0).collect()
}

// REQ-CAPTURE-008, REQ-PRIV-004 and REQ-STORE-005: each reason has its number and its words, and nothing is stored. The status says
// it only with register.strict, and only of a transcript that somebody would want to have.
#[test]
fn what_is_refused_is_counted_by_its_reason() {
    type Does = fn(&Fixture);
    let rows: [(&str, Does, &str, bool); 5] = [
        (
            "tooLarge",
            |fixture| fixture.configure("register.maxTranscriptBytes", "2000"),
            "1 over a limit such as register.maxTranscriptBytes",
            false,
        ),
        (
            "excluded",
            |fixture| fixture.configure("register.exclude", "beds.txt"),
            "1 excluded by register.exclude",
            false,
        ),
        (
            "unreadable",
            |fixture| {
                fixture.place_codex("{\"this\":\"is no transcript\"}\n{}\n");
            },
            "1 that could not be read",
            true,
        ),
        (
            "unreadable",
            |fixture| {
                let out = fixture.dir.at("secret-place.jsonl");
                crate::write(&out, CODEX.as_bytes());
                let path = fixture.of_agent(&rollout(CODEX_ID));
                std::fs::remove_file(&path).unwrap();
                symlink(&out, &path).unwrap();
            },
            "1 that could not be read",
            true,
        ),
        (
            "newer",
            |fixture| {
                let id = codex(CODEX_ID).id().as_str().to_string();
                let path = format!("{}/state/sessions/{id}", fixture.register());
                crate::write(&path, br#"{"t":"session-state","v":999}"#);
            },
            "1 of a newer version of gitregister",
            true,
        ),
    ];
    for (reason, does, words, is_strict) in rows {
        let fixture = with_a_session();
        does(&fixture);
        let text = fixture.scan(&["--dry-run"]).out;
        assert!(text.contains(&format!("Not taken: {words}.")), "{text}");
        let document = fixture.scanned(&[]);
        assert_eq!(refused(&document), [(reason.to_string(), 1)]);
        assert_eq!(number(&document, "sessions.captured"), 0, "{reason}");
        assert_eq!(fixture.refs(), "", "{reason}");
        let shown = [&text, &fixture.scan(&["--json"]).out].map(|text| text.contains("secret"));
        assert_eq!(shown, [false; 2]);

        fixture.configure("register.strict", "true");
        let ran = scan_on(&mut fixture.scanner(), &[]);
        assert_eq!(ran.status, if is_strict { 2 } else { 0 }, "{reason}");
        assert_eq!(
            ran.err.contains("register.strict"),
            is_strict,
            "{}",
            ran.err
        );
        assert!(ran.out.contains(words), "{}", ran.out);
    }
}

// REQ-CAPTURE-007, REQ-CAPTURE-008 (DECISIONS D36): without `zstd` a compressed thread is counted with its reason.
#[test]
fn a_compressed_file_needs_its_program() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let commit = fixture.commit(11, &["x"]);
    let packed = packed(&fixture, &fixture.told(CODEX, &commit));
    fixture.place_at(&format!("{}.zst", rollout(CODEX_ID)), 700, packed);
    let ran = scan_on(&mut without_zstd(&fixture, None), &["--json"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(refused(&ran.json()), [("compressed".to_string(), 1)]);
    let ran = scan_on(&mut without_zstd(&fixture, None), &[]);
    let words = "Not taken: 1 compressed, and there is no zstd to unpack them.";
    assert!(ran.out.contains(words), "{}", ran.out);
    assert_eq!(fixture.refs(), "");

    fixture.configure("register.strict", "true");
    let ran = scan_on(&mut without_zstd(&fixture, None), &[]);
    assert_eq!(ran.status, 2);
    let ran = fixture.scan(&["--json"]);
    assert_eq!(number(&ran.json(), "sessions.captured"), 1);
    assert_eq!(fixture.links(&commit).len(), 1);
}

// REQ-PRIV-004 (point 11): nothing is captured while it is paused, and the answer says so. A commit is linked to a session that the
// store has, because that records nothing of a session.
#[test]
fn while_paused_only_commits_are_done() {
    let fixture = with_a_session();
    fixture.scan(&[]);
    let later = fixture.commit(100, &["beds.txt"]);
    fixture.run(&["pause"]);
    let grown = std::fs::read_to_string(fixture.of_agent(&rollout(CODEX_ID))).unwrap() + "\n";
    fixture.place_codex(&grown);
    let session = codex(CODEX_ID);
    let before = fixture.current(&session);
    let text = fixture.scan(&["--dry-run"]).out;
    let words = "Capture is paused, so nothing was captured. Run 'gitregister resume', then 'gitregister scan' again.";
    assert!(text.contains(words), "{text}");
    let document = fixture.scanned(&[]);
    assert_eq!(super::captured::sessions(&document), [0; 6]);
    let paused = document.get("sessions").and_then(|of| of.get("isPaused"));
    assert_eq!(paused, Some(&Json::Bool(true)));
    assert_eq!(fixture.current(&session), before);
    let edited = link(session, "assisted", &["files:1", "scan"]);
    assert_eq!(fixture.links(&later), [edited]);
}

// REQ-PRIV-001: a session that was purged stays away, and no commit is linked to it.
#[test]
fn a_purged_session_is_left_alone() {
    let fixture = with_a_session();
    let session = codex(CODEX_ID);
    fixture.purge(&session);
    let before = fixture.refs();
    let text = fixture.scan(&["--dry-run"]).out;
    assert!(text.contains("1 purged and left alone"), "{text}");
    let document = fixture.scanned(&[]);
    assert_eq!(super::captured::sessions(&document), [0, 0, 0, 0, 0, 1]);
    assert_eq!(number(&document, "links"), 0);
    assert_eq!((fixture.refs(), fixture.states()), (before, vec![]));
}

// Point 3 of the packet: when the commits that wait cannot be told, nothing is stored that they would never hear of. The next scan
// does all of it.
#[test]
fn a_scan_that_cannot_tell_the_commits_stores_nothing() {
    let (fixture, commit, text) = waits();
    fixture.place_codex(&text);
    let state = || (fixture.refs(), fixture.states(), fixture.tried());
    let before = state();
    let mut machine = crate::drain::waiting::at(&fixture, 40);
    machine.drains = true;
    machine.unwritten = Some("state/tried");
    let ran = run_on(&["scan"], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    let words = "the commits that wait for these sessions could not be told of them, and the scan ended there";
    assert!(ran.err.contains(words), "{}", ran.err);
    assert_eq!(state(), before);
    fixture.scan(&[]);
    assert_eq!(fixture.links(&commit).len(), 1);
}

// REQ-CAPTURE-005, REQ-PRIV-001: the file that says what the hooks told of a session cannot be read. It can say that the session is one
// of elsewhere, so nothing of it is stored, and no commit is linked while nobody knows which sessions are open.
#[test]
fn a_session_whose_state_cannot_be_read_is_not_stored() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = with_a_session();
    let id = codex(CODEX_ID).id().as_str().to_string();
    let path = format!("{}/state/sessions/{id}", fixture.register());
    crate::write(&path, b"{}");
    let set_mode = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&path, mode).unwrap();
    };
    set_mode(0);
    let ran = scan_on(&mut fixture.scanner(), &[]);
    set_mode(0o600);
    assert_eq!(ran.status, 2);
    let words = "which sessions are open cannot be told, so no commit was linked: ";
    assert!(ran.err.contains(words), "{}", ran.err);
    let said = "Not taken: 1 that could not be read.";
    assert!(ran.out.contains(said), "{}", ran.out);
    assert_eq!(fixture.refs(), "");
}
