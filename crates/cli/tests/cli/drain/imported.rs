//! What an `import` stores is news for the commits that wait (ARCHITECTURE section 5.1).

use register_core::event::Phase;

use super::commits::{BEGIN, link};
use super::waiting::{at, behind};
use super::{CODEX_ID, codex, name, spoke};
use crate::disturbed::Fault;
use crate::{Fixture, copy, run_on};

// REQ-CAPTURE-006, REQ-LINK-005, REQ-LINK-008: a commit waits for a session whose transcript is behind. Somebody imports the transcript
// when it is whole. No event tells of that, and `captured/` says from then on that the session is known.
// model: Scan.CapturedMeansTold
#[test]
fn what_an_import_captures_is_told_to_the_commits_that_wait() {
    let (fixture, commit, transcript, text) = behind();
    let session = codex(CODEX_ID);
    let stopped = spoke(
        &fixture.code,
        BEGIN + 12,
        Phase::Stop,
        &session,
        &transcript,
    );
    fixture.queue(3, stopped);
    fixture.drain_with(&mut at(&fixture, 20));
    assert_eq!(fixture.queued(), [name(2)]);
    let decided = format!("\"decided\":[\"{}\"]", name(2));
    assert!(fixture.tried().contains(&decided), "{}", fixture.tried());

    fixture.place("c/s.jsonl", &text);
    let ran = run_on(&["import", &transcript], &mut at(&fixture, 30));
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert!(ran.out.contains("aptured"), "{}", ran.out);
    fixture.drain_with(&mut at(&fixture, 40));
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    let expected = link(session, "agent", &["tool-commit"]);
    assert_eq!(fixture.links(&commit), [expected]);
}

// REQ-STORE-007, REQ-LINK-005: an import ends at one of its writes. When the store has the transcript, the next drain links the commit,
// though no event tells of the session: the commits are told first.
// model: Scan.NoNewsIsHidden
#[test]
fn an_import_that_ends_anywhere_hides_no_news() {
    let (fixture, commit, transcript, text) = behind();
    let session = codex(CODEX_ID);
    let seconds = BEGIN + 12;
    let stopped = spoke(&fixture.code, seconds, Phase::Stop, &session, &transcript);
    fixture.queue(3, stopped);
    fixture.drain_with(&mut at(&fixture, 20));
    fixture.place("c/s.jsonl", &text);
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let mut whole = at(&fixture, 30);
    run_on(&["import", &transcript], &mut whole);
    let mut stored = 0;
    for at_write in whole.changes.clone() {
        copy(&start, &register);
        let mut cut = at(&fixture, 30);
        cut.fault = Some((at_write, Fault::EndsAfter));
        run_on(&["import", &transcript], &mut cut);
        // The system takes the lock back from a program that ended.
        drop(cut);
        if fixture.stored(&session) == [text.as_str()] {
            stored += 1;
            fixture.drain_with(&mut at(&fixture, 40));
            assert_eq!(fixture.queued(), [""; 0], "at {at_write}");
            let expected = link(session.clone(), "agent", &["tool-commit"]);
            assert_eq!(fixture.links(&commit), [expected], "at {at_write}");
        }
    }
    assert!(stored > 0, "{:?}", whole.changes);
}

// REQ-STORE-007 (DECISIONS D89): without locks an import writes the store and none of the files of `state/`, so what waits is left to its
// day, and no `captured/` hides that there was news.
#[test]
fn without_locks_an_import_writes_no_state() {
    let (fixture, _, transcript, text) = behind();
    let stopped = spoke(
        &fixture.code,
        BEGIN + 12,
        Phase::Stop,
        &codex(CODEX_ID),
        &transcript,
    );
    fixture.queue(3, stopped);
    fixture.drain_with(&mut at(&fixture, 20));
    let before = (fixture.states(), fixture.tried(), captured(&fixture));
    fixture.place("c/s.jsonl", &text);
    let mut machine = at(&fixture, 30);
    machine.without_locks = true;
    let ran = run_on(&["import", &transcript], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(fixture.stored(&codex(CODEX_ID)), [text]);
    let after = (fixture.states(), fixture.tried(), captured(&fixture));
    assert_eq!(after, before);
}

fn captured(fixture: &Fixture) -> String {
    let id = codex(CODEX_ID).id().as_str().to_string();
    let path = format!("{}/state/captured/{id}", fixture.register());
    std::fs::read_to_string(path).unwrap()
}
