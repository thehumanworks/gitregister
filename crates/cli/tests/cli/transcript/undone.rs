//! What `transcript --fetch` says when something that is not kept could not be taken out of the store again: with every answer, in
//! `error` too, and only while it is true (ARCHITECTURE sections 5.5 and 7.5).

use std::ffi::OsString;
use std::io::{self, ErrorKind, Write};

use register_cli::{Start, run};
use register_core::json::Json;

use super::world::*;
use crate::disturbed::{Disturbed, Fault};
use crate::plant::{self, session_files};
use crate::sync::Two;
use crate::{git, run_on};

/// A word that only what is refused has.
const FALSE: &str = "quuxfrob";
const LEFT: &str = "may still be in the store";

/// Puts a transcript with other bytes where a remote has the session.
fn falsify(two: &Two, remote: &str) {
    let (manifest, text) = captured(&two.a, SESSION);
    let text = String::from_utf8(text).unwrap();
    let text = text.replacen("is what ", FALSE, 1);
    let ended = manifest.body().ended().seconds();
    let files = session_files(&manifest, text.as_bytes());
    put(remote, SESSION, ended, &files);
}

/// `beta` is asked first and has a false transcript. `origin` has the right one.
fn false_and_right() -> Two {
    let two = plain();
    let beta = second(&two.b, "beta");
    mirror(&two.remote, &beta);
    assert_eq!(two.run(&two.b, &["fetch", "beta"]).status, 0);
    falsify(&two, &beta);
    two
}

/// A machine on which the store cannot be cleaned.
fn without_removal(two: &Two) -> Disturbed {
    let mut machine = two.machine(&two.b);
    machine.refuses = Some(" gc ");
    machine
}

// REQ-NFR-009, REQ-SYNC-006, ARCHITECTURE section 7.5: the transcript is printed, the status is 2, and the document says why.
#[test]
fn what_is_left_is_said_beside_a_transcript() {
    let two = false_and_right();
    let expected = two.a.ok(&READ);
    let ran = run_on(&FETCH, &mut without_removal(&two));
    assert_eq!((ran.status, &ran.out), (2, &expected), "{}", ran.err);
    assert_eq!(ran.err.matches(LEFT).count(), 1, "{}", ran.err);
    assert!(ran.err.contains("beta: refused (wrong transcript)"));

    let forget = || {
        git(
            two.b.store(),
            &["update-ref", "-d", &kept_as("origin", SESSION)],
        );
    };
    forget();
    let json = [&FETCH[..], &["--json"]].concat();
    let ran = run_on(&json, &mut without_removal(&two));
    assert_eq!(ran.status, 2);
    let Json::Object(mut members) = ran.json() else {
        panic!("{}", ran.out)
    };
    let errors: Vec<usize> = (0..members.len())
        .filter(|at| members[*at].0 == "error")
        .collect();
    assert_eq!(errors.len(), 1, "{}", ran.out);
    let (_, error) = members.remove(errors[0]);
    let error = error.as_str().unwrap();
    assert!(error.contains(LEFT), "{error}");
    assert!(ran.err.contains(error), "{}", ran.err);
    // The rest is what it is without a failure.
    assert_eq!(Json::Object(members), two.b.run(&json).json());

    // A reader that has gone does not make it a success (DECISIONS D54).
    forget();
    let words: Vec<OsString> = FETCH.iter().map(OsString::from).collect();
    let start = Start {
        called: "gitregister".as_ref(),
        arguments: &words,
        is_terminal: false,
    };
    let (mut machine, mut err) = (without_removal(&two), Vec::new());
    let status = run(&start, |_| Ok(&mut machine), &mut Gone, &mut err);
    let err = String::from_utf8(err).unwrap();
    assert_eq!(status, 2, "{err}");
    assert!(err.contains(LEFT), "{err}");
}

/// A pipe whose reader has gone.
struct Gone;

impl Write for Gone {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// REQ-NFR-009, REQ-SYNC-006, ARCHITECTURE section 7.5: without a transcript `error` has both sentences.
#[test]
fn what_is_left_is_in_the_error_without_a_transcript() {
    let two = plain();
    falsify(&two, &two.remote);
    let json = [&FETCH[..], &["--json"]].concat();
    let ran = run_on(&json, &mut without_removal(&two));
    assert_eq!(ran.status, 2);
    let document = ran.json();
    let error = word(&document, &["error"]).unwrap();
    for part in ["origin: refused (wrong transcript)", LEFT] {
        assert_eq!(error.matches(part).count(), 1, "{part}: {error}");
    }
    assert_eq!(ran.out.matches("\"error\"").count(), 1, "{}", ran.out);
    assert_eq!(ran.err.matches(LEFT).count(), 1, "{}", ran.err);
}

// REQ-NFR-009, REQ-SYNC-006: the removal fails at the first remote and could be done at the second. Then nothing is left, and
// nothing is said to be.
#[test]
fn what_was_removed_later_is_not_said_to_be_left() {
    let first = {
        let two = false_and_right();
        let mut machine = two.machine(&two.b);
        run_on(&FETCH, &mut machine);
        let at = machine.git.iter().position(|one| one.contains(" gc "));
        machine.of_git[at.unwrap()]
    };
    let two = false_and_right();
    let mut machine = two.machine(&two.b);
    machine.fault = Some((first, Fault::Fails));
    let ran = run_on(&FETCH, &mut machine);
    let removals = machine.git.iter().filter(|one| one.contains(" gc "));
    assert_eq!(removals.count(), 2, "{:#?}", machine.git);
    assert_eq!((ran.status, ran.out), (0, two.a.ok(&READ)), "{}", ran.err);
    assert!(!ran.err.contains(LEFT), "{}", ran.err);
    assert!(!holds(&two.b, FALSE));
    assert!(holds(&two.b, MARKER));
}

// REQ-NFR-009, REQ-SYNC-006: the ledger of the remote is not accepted, and what came with it could not be taken away.
#[test]
fn what_is_left_of_a_ledger_that_is_refused_is_said() {
    let two = plain();
    let other = plant::commit(&two.remote, &[plant::ledger_format()]);
    plant::point(&two.remote, "refs/register/ledger", other.as_str());
    let ran = run_on(&FETCH, &mut without_removal(&two));
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    for part in ["origin: replaced", LEFT] {
        assert_eq!(ran.err.matches(part).count(), 1, "{part}: {}", ran.err);
    }
}

// REQ-PRIV-002, REQ-NFR-009, ARCHITECTURE section 5.6: the tombstone of another session comes with the ledger, and a ref that is not
// gitregister's keeps what is here of it. The transcript is printed, and the purge that is not finished is said.
#[test]
fn a_purge_that_came_and_is_not_finished_is_said() {
    let two = plain();
    two.a.did("codex:3", "another one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    prints(&two, &two.b, &FETCH);
    let store = two.b.store();
    let kept = git(&store, &["rev-parse", &kept_as("origin", SESSION)]);
    plant::point(&store, "refs/mine/x", kept.trim());
    assert_eq!(two.run(&two.a, &["purge", SESSION]).status, 0);
    let ran = two.run(&two.b, &["transcript", "codex:3", "--fetch", "--json"]);
    assert_eq!(ran.status, 2, "{}", ran.err);
    let document = ran.json();
    assert!(
        document
            .get("transcript")
            .and_then(Json::as_array)
            .is_some()
    );
    let error = word(&document, &["error"]).unwrap();
    for said in [error, &ran.err] {
        assert_eq!(said.matches("codex:1 is purged").count(), 1, "{said}");
        assert!(said.contains("'gitregister purge codex:1' says why"));
    }
}

// REQ-NFR-009, REQ-SYNC-006: the ledger that came has replaced the snapshot that was asked for, so there is another error after
// the one remote was asked. What was left before it is said too.
#[test]
fn an_error_after_a_remote_was_asked_hides_nothing() {
    let two = plain();
    let old = two.b.snapshots(SESSION)[0].as_str()[..12].to_string();
    two.a
        .did(SESSION, &format!("{MARKER} is what I ask for"), 4, "HEAD");
    two.sync(&two.a, &[], 0);
    falsify(&two, &two.remote);
    let ask = [&FETCH[..], &["--snapshot", &old]].concat();
    let ran = run_on(&ask, &mut without_removal(&two));
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    for part in ["no current snapshot whose ID starts with", LEFT] {
        assert_eq!(ran.err.matches(part).count(), 1, "{part}: {}", ran.err);
    }
}

// REQ-SYNC-007, REQ-LINK-009: the digits named one session when the command began. The ledger that it fetches has another with the
// same digits, and the transcript is still that of the first.
#[test]
fn digits_name_the_same_session_after_the_fetch() {
    let ([one, other], start) = crate::naming::two_alike();
    let two = plain();
    two.a.did(one.as_str(), "the one that is meant", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
    two.a.did(other.as_str(), "the other one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    let ask = ["transcript", &start, "--fetch"];
    assert!(prints(&two, &two.b, &ask).contains("the one that is meant"));
    // Now they name two.
    assert!(says(&two, &two.b, &ask).contains("the IDs of 2 sessions"));
}
