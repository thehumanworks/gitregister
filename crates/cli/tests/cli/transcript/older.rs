//! A session of this clone's own of which a newer state was captured elsewhere (FORMATS section 3.3): the current state is not here,
//! and the older one is and counts as `older`.

use std::cell::RefCell;
use std::ffi::OsString;
use std::rc::Rc;

use register_cli::{Start, run};
use register_core::ids::SnapshotId;
use register_core::json::Json;

use super::world::*;
use crate::disturbed::Disturbed;
use crate::git;
use crate::processes::gits;
use crate::recorded::{key, tombstone};
use crate::serve::{get, read_aloud};
use crate::sync::{Two, list, number, refs, session_name};

/// Both clones captured the start of the session. The first one went on with it and shared that, and the second one has fetched
/// the ledger. It gives the older snapshot.
fn older(git_program: std::path::PathBuf) -> (Two, SnapshotId) {
    let two = shared(git_program);
    let name = session_name(SESSION);
    let both = format!("{name}:{name}");
    git(two.b.store(), &["fetch", "-q", &two.a.store(), &both]);
    let old = two.b.snapshots(SESSION)[0].clone();
    assert!(prints(&two, &two.b, &READ).contains(MARKER));
    two.a
        .did(SESSION, &format!("{MARKER} is what I ask for"), 4, "HEAD");
    two.sync(&two.a, &[], 0);
    assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
    assert_ne!(two.b.snapshots(SESSION)[0], old);
    (two, old)
}

fn own(two: &Two) -> Vec<(String, String)> {
    refs(&two.b.store(), &session_name(SESSION))
}

/// The session in the document of a command.
fn session(two: &Two, arguments: &[&str]) -> Json {
    let json = two.b.run(&[arguments, &["--json"]].concat()).json();
    let commits = json.get("commits").and_then(Json::as_array);
    let one = commits.map_or(json.clone(), |commits| commits[0].clone());
    list(&one, "sessions")[0].clone()
}

// REQ-NFR-009, FORMATS section 3.3: each command that says whether the transcript is here says `older`, and shows nothing of the older
// state as if it were the current one.
#[test]
fn an_older_state_is_called_older() {
    for git_program in gits() {
        let (two, old) = older(git_program);
        let shown = two.b.ok(&["show", "HEAD"]);
        let says = "transcript  older: this clone has an older state of it and not the current one";
        assert!(shown.contains(says), "{shown}");
        assert!(!shown.contains(MARKER), "{shown}");
        let listed = two.b.ok(&["sessions"]);
        assert!(
            listed.contains("  older") && !listed.contains(MARKER),
            "{listed}"
        );
        let new = two.b.snapshots(SESSION)[0].clone();
        for arguments in [&["show", "HEAD"][..], &["sessions"]] {
            let one = session(&two, arguments);
            assert_eq!(word(&one, &["transcript", "state"]), Some("older"));
            assert_eq!(word(&one, &["transcript", "snapshot"]), Some(new.as_str()));
            assert_eq!(
                word(&one, &["transcript", "olderSnapshot"]),
                Some(old.as_str())
            );
            assert!(one.get("title").is_none() && one.get("firstPrompt").is_none());
        }
        let status = two.b.ok(&["status"]);
        let row = "1 session, 1 without its current transcript here (1 has an older state)";
        assert!(status.contains(row), "{status}");
        let json = two.b.run(&["status", "--json"]).json();
        let recorded = json.get("recorded").unwrap();
        assert_eq!(number(recorded, "sessionsWithoutTranscript"), 1);
        assert_eq!(number(recorded, "sessionsWithOlderTranscript"), 1);
    }
}

// REQ-NFR-009, REQ-QUERY-005: `transcript` prints the older state after a line that says so, in every form.
#[test]
fn an_older_state_is_printed_with_a_line_that_says_so() {
    for git_program in gits() {
        let (two, old) = older(git_program);
        for form in ["text", "markdown", "html", "json"] {
            let arguments = [&READ[..], &["--format", form]].concat();
            let (ran, commands) = asked(&two, &two.b, &arguments);
            assert_eq!(ran.status, 0, "{}", ran.err);
            assert!(!went_out(&two, &commands));
            assert!(ran.out.contains(MARKER) && !ran.out.contains("More."));
            assert_eq!(ran.err.lines().count(), 1, "{}", ran.err);
            for part in [
                "an older state",
                "the current one is not here",
                "'gitregister transcript codex:1 --fetch'",
            ] {
                assert!(ran.err.contains(part), "{part}: {}", ran.err);
            }
            if form == "json" {
                let json = ran.json();
                assert_eq!(json.get("current"), Some(&Json::Bool(false)));
                assert_eq!(word(&json, &["snapshot"]), Some(old.as_str()));
                // The view of the session is as it is otherwise.
                assert_eq!(number(&json, "contractVersion"), 1);
            }
        }
    }
}

// REQ-SYNC-007, FORMATS section 3.3: with the option the newer state comes and is printed like any other. What this clone captured
// itself is not touched.
#[test]
fn the_newer_state_is_fetched_beside_the_older_one() {
    for git_program in gits() {
        let (two, _) = older(git_program);
        let (before, expected) = (own(&two), two.a.ok(&READ));
        assert!(expected.contains("More."));
        assert_eq!(prints(&two, &two.b, &FETCH), expected);
        assert_eq!(prints(&two, &two.b, &READ), expected);
        assert_eq!(own(&two), before);
        let both = [kept_as("origin", SESSION), session_name(SESSION)];
        assert_eq!(refs_of(&two.b, SESSION), both);
        let json = two.b.run(&[&READ[..], &["--json"]].concat()).json();
        assert!(json.get("current").is_none() && json.get("snapshot").is_none());
        assert_eq!(
            word(&session(&two, &["sessions"]), &["transcript", "state"]),
            Some("here")
        );
        let shown = two.b.ok(&["show", "HEAD"]);
        assert!(
            shown.contains(MARKER) && !shown.contains("older"),
            "{shown}"
        );
        let status = two.b.ok(&["status"]);
        assert!(
            status.contains("1 session, 0 without a transcript here"),
            "{status}"
        );
    }
}

// REQ-NFR-009, FORMATS section 3.3: the remote has nothing current either. That takes nothing of the older state away, and the command
// did not do what it was asked.
#[test]
fn a_remote_with_nothing_current_leaves_the_older_state() {
    for git_program in gits() {
        let (two, _) = older(git_program);
        let before = own(&two);
        let name = session_name(SESSION);
        let from = format!("{name}:{name}");
        let id = &before[0].1;
        git(
            &two.remote,
            &["fetch", "-q", &two.b.store(), &format!("+{from}")],
        );
        assert_eq!(two.session_on_remote(SESSION).as_ref(), Some(id));
        let printed = two.b.run(&READ).out;
        for _ in 0..2 {
            let said = says(&two, &two.b, &FETCH);
            for part in [
                "origin: has only an older state",
                "'gitregister transcript codex:1' prints the older state",
            ] {
                assert!(said.contains(part), "{part}: {said}");
            }
            assert_eq!(own(&two), before);
            let ran = two.b.run(&READ);
            assert_eq!((ran.status, &ran.out), (0, &printed));
        }
        let ran = two.b.run(&[&FETCH[..], &["--json"]].concat());
        assert_eq!(ran.status, 2);
        assert_eq!(word(&ran.json(), &["transcript", "state"]), Some("older"));
        assert!(two.b.run(&["verify", "--full"]).status == 0);
        assert!(printed.contains(MARKER));
    }
}

// REQ-SYNC-007, FORMATS section 3.3: only what this clone captured counts as older. An older state that was fetched from somebody else
// is not shown in the place of the current one.
#[test]
fn an_older_state_of_somebody_else_is_not_here() {
    let two = plain();
    prints(&two, &two.b, &FETCH);
    two.a
        .did(SESSION, &format!("{MARKER} is what I ask for"), 4, "HEAD");
    two.sync(&two.a, &[], 0);
    assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
    let one = session(&two, &["sessions"]);
    assert_eq!(word(&one, &["transcript", "state"]), Some("not here"));
    assert!(says(&two, &two.b, &READ).contains("is not here"));
    assert_eq!(prints(&two, &two.b, &FETCH), two.a.ok(&READ));
}

// REQ-PRIV-003, REQ-QUERY-005: a scrubbed state is no older state, and who asks for one snapshot gets no other.
#[test]
fn what_was_scrubbed_or_asked_for_is_not_replaced_by_an_older_state() {
    let (two, old) = older(gits()[0].clone());
    let new = two.b.snapshots(SESSION)[0].clone();
    let one = [&READ[..], &["--snapshot", new.as_str()]].concat();
    assert!(says(&two, &two.b, &one).contains("is not here"));
    // The transcript stays, as after a tombstone that was cut short.
    two.b.add(vec![tombstone(SESSION, Some(&old))]);
    assert!(says(&two, &two.b, &READ).contains("is not here"));
    let one = session(&two, &["sessions"]);
    assert_eq!(word(&one, &["transcript", "state"]), Some("not here"));
}

// REQ-SERVE-001, REQ-NFR-009: the page of the viewer says it too, names the command, and shows no entry of the older state. After the
// fetch it has the log.
#[test]
fn the_page_of_the_viewer_says_older() {
    let (two, _) = older(gits()[0].clone());
    let path = format!("/view/session/{}", key(SESSION).id().as_str());
    let page = get(&two.b, &path).page();
    let text = read_aloud(&page);
    assert!(text.contains("older: this clone has an older state of it"));
    assert!(page.contains("transcript --fetch codex:1") && !page.contains(MARKER));
    prints(&two, &two.b, &FETCH);
    let page = get(&two.b, &path).page();
    assert!(page.contains(MARKER) && page.contains("More.") && !page.contains("--fetch"));
}

/// Takes what a command prints and what it says, in the order in which they are written.
#[derive(Clone, Default)]
struct Both(Rc<RefCell<Vec<u8>>>);

impl std::io::Write for Both {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// REQ-NFR-009, FORMATS section 3.3: the line about the older state comes before the first line of the transcript.
#[test]
fn the_line_about_an_older_state_comes_first() {
    let (two, _) = older(gits()[0].clone());
    let arguments = READ.map(OsString::from);
    let start = Start {
        called: "gitregister".as_ref(),
        arguments: &arguments,
        is_terminal: false,
    };
    let both = Both::default();
    let mut machine = Disturbed::new(&two.b.code);
    let (mut out, mut err) = (both.clone(), both.clone());
    assert_eq!(run(&start, |_| Ok(&mut machine), &mut out, &mut err), 0);
    let text = String::from_utf8(both.0.take()).unwrap();
    assert!(text.starts_with("gitregister: this is an older state of codex:1"));
    assert!(text.contains(MARKER));
}
