//! The runs with which the model showed what a scan has to do (`verification/models/drain/Scan.tla`), step by step. Each is a commit
//! that a drain left waiting, and that nobody would link any more without the scan's care.

use std::rc::Rc;

use register_core::event::Phase;
use register_core::ids::{CommitId, SessionKey};

use super::claude_commits;
use crate::disturbed::Fault;
use crate::drain::commits::{BEGIN, Link, link};
use crate::drain::waiting::{at, until_the_commit};
use crate::drain::{
    CLAUDE, CLAUDE_ID, CLAUDE_SUB, CODEX, CODEX_ID, before_the_calls, claude, codex, name, spoke,
};
use crate::{Fixture, copy, run_on};

/// The commit that waits is in `decided`, so a drain does not look at it without news.
fn assert_waits(fixture: &Fixture, number: u64) {
    assert_eq!(fixture.queued(), [name(number)]);
    let decided = format!("\"decided\":[\"{}\"]", name(number));
    assert!(fixture.tried().contains(&decided), "{}", fixture.tried());
}

/// A repository in which a session of Codex with hooks is open, and made a commit at second 11 that waits for the rest of its
/// transcript. With it come the commit and the whole transcript.
pub fn waits() -> (Fixture, CommitId, String) {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let commit = fixture.commit(11, &["x"]);
    let text = fixture.told(CODEX, &commit);
    let transcript = fixture.place_codex(until_the_commit(&text));
    let session = codex(CODEX_ID);
    let say = |at, phase| spoke(&fixture.code, BEGIN + at, phase, &session, &transcript);
    fixture.queue(1, say(8, Phase::Start));
    fixture.queue_commit(2, 11, &commit);
    fixture.queue(3, say(12, Phase::Stop));
    fixture.drain_with(&mut at(&fixture, 20));
    assert_waits(&fixture, 2);
    assert_eq!(fixture.links_at(&commit, 25), []);
    (fixture, commit, text)
}

/// The same with an agent that is open and idle, for which the commit of another one waits. That one has no hooks, and its transcript is
/// there.
fn beside() -> (Fixture, CommitId) {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let commit = fixture.commit(11, &["x"]);
    let idle = claude(CLAUDE_ID);
    let text = fixture.told(CLAUDE, &commit);
    let transcript = fixture.place_claude(before_the_calls(&text));
    let say = |at, phase| spoke(&fixture.code, BEGIN + at, phase, &idle, &transcript);
    fixture.queue(1, say(1, Phase::Start));
    fixture.queue_commit(2, 11, &commit);
    fixture.queue(3, say(12, Phase::Stop));
    fixture.drain_with(&mut at(&fixture, 20));
    assert_waits(&fixture, 2);
    fixture.place_codex(fixture.told(CODEX, &commit));
    (fixture, commit)
}

/// Ends a scan at each of its writes, and gives each of the registers that are left.
fn at_every_write(fixture: &Fixture, mut looks: impl FnMut(&Fixture, usize)) {
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let mut whole = at(fixture, 100);
    whole.drains = true;
    run_on(&["scan"], &mut whole);
    for at_write in whole.changes.clone() {
        copy(&start, &register);
        let mut cut = at(fixture, 100);
        cut.drains = true;
        cut.fault = Some((at_write, Fault::EndsAfter));
        run_on(&["scan"], &mut cut);
        // The system takes the lock back from a program that ended.
        drop(cut);
        looks(fixture, at_write);
    }
}

/// A scan at a second, which has nothing to complain of.
fn scan_at(fixture: &Fixture, seconds: u64) -> String {
    let mut machine = at(fixture, seconds);
    machine.drains = true;
    let ran = run_on(&["scan"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    ran.out
}

/// The link that a drain or a scan gives for the output of a call.
fn made(session: SessionKey, evidence: &[&str]) -> Link {
    link(session, "agent", evidence)
}

// model: Scan.CapturedMeansTold
// REQ-LINK-005, REQ-CAPTURE-006, trace "waits": the agent never says again that it did something, and a scan puts the rest of its
// transcript into the store. The drain that follows in the scan links the commit, with the event that waited.
#[test]
fn a_commit_that_waits_is_linked_when_a_scan_has_the_transcript() {
    let (fixture, commit, text) = waits();
    fixture.place_codex(&text);
    let said = scan_at(&fixture, 40);
    assert!(said.contains("0 captured, 1 grown"), "{said}");
    assert!(!said.contains("for a session that is still open"), "{said}");
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    let expected = made(codex(CODEX_ID), &["tool-commit"]);
    assert_eq!(fixture.links_at(&commit, 50), [expected]);
}

// model: Scan.CapturedMeansTold
// REQ-CAPTURE-010, trace "family": a sub-agent makes the commit while its transcript is behind, and somebody scans when it is whole.
// `captured/` then says that the sub-agent is known, and its parent's next event brings no news of it.
#[test]
fn a_commit_of_a_sub_agent_is_linked_after_a_scan_in_between() {
    let fixture = Fixture::with_store("sha1");
    fixture.begun_at(0);
    let commit = fixture.commit(602, &["x"]);
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place_claude(fixture.told(CLAUDE, &commit));
    let sub = fixture.told(CLAUDE_SUB, &commit);
    let of_sub = format!(
        "p/../{}/{CLAUDE_ID}/subagents/agent-a1b2c3d4e5f60718.jsonl",
        fixture.project(&fixture.code)
    );
    fixture.place_at(&of_sub, 602, before_the_calls(&sub));
    let say = |at, phase| spoke(&fixture.code, BEGIN + at, phase, &session, &transcript);
    fixture.queue(1, say(1, Phase::Start));
    fixture.queue_commit(2, 602, &commit);
    fixture.queue(3, say(603, Phase::Stop));
    fixture.drain_with(&mut at(&fixture, 604));
    assert_waits(&fixture, 2);

    fixture.place_at(&of_sub, 605, &sub);
    scan_at(&fixture, 610);
    fixture.queue(4, say(620, Phase::End));
    fixture.drain_with(&mut at(&fixture, 621));
    let child = claude(&format!("{CLAUDE_ID}.a1b2c3d4e5f60718"));
    let expected = made(child, &["tool-commit"]);
    assert_eq!(fixture.links_at(&commit, 630), [expected]);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
}

// model: Scan.WhatIsThereIsFound
// REQ-CAPTURE-007, REQ-LINK-005, trace "beside": an agent with hooks is open and idle in the worktree, so the commit of another one
// without hooks waits for it. A scan finds the second and links the commit at once, though its event still waits.
#[test]
fn a_commit_that_waits_for_another_session_is_found_by_the_first_scan() {
    let (fixture, commit) = beside();
    scan_at(&fixture, 100);
    let expected = made(codex(CODEX_ID), &["scan", "tool-commit"]);
    assert_eq!(fixture.links_at(&commit, 101), [expected]);
    assert_eq!(fixture.queued(), [name(2)]);
}

// Point 18 of the packet: the same, found by a scan after the drain has given up and dropped the event.
#[test]
fn a_commit_whose_event_went_is_found_by_a_later_scan() {
    const DAY: u64 = 86_400;
    let (fixture, commit, _) = waits();
    fixture.drain_with(&mut at(&fixture, 10 * DAY));
    assert_eq!(fixture.queued(), [""; 0]);
    assert_eq!(fixture.links_at(&commit, 10 * DAY), []);
    fixture.place_at(
        &format!("p/../{}/{CLAUDE_ID}.jsonl", fixture.project(&fixture.code)),
        700,
        fixture.told(&claude_commits(), &commit),
    );
    scan_at(&fixture, 10 * DAY + 1);
    let expected = made(claude(CLAUDE_ID), &["scan", "tool-commit"]);
    assert_eq!(fixture.links_at(&commit, 10 * DAY + 2), [expected]);
}

// Point 4 of the packet: the event of a commit arrives when the last drain of the scan is over. No drain has looked at it yet, so the
// commit is left to the next one, which records it without a word of a scan.
#[test]
fn a_commit_whose_event_is_new_is_left_to_the_drain() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    fixture.begun_at(0);
    let commit = fixture.commit(11, &["x"]);
    fixture.place_codex(fixture.told(CODEX, &commit));
    let mut machine = at(&fixture, 100);
    machine.drains = true;
    let (of, made, mut pauses) = (Rc::clone(&fixture), commit.clone(), 0);
    machine.instead_of_pause = Some(Box::new(move || {
        pauses += 1;
        // Before the captures, before the drain, and before the commits.
        if pauses == 3 {
            of.queue_commit(1, 11, &made);
        }
    }));
    let ran = run_on(&["scan"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert!(ran.out.contains("1 commit waits for"), "{}", ran.out);
    assert!(
        ran.out.contains("0 looked at, 0 links added"),
        "{}",
        ran.out
    );
    assert_eq!(fixture.queued(), [name(1)]);
    let session = codex(CODEX_ID);
    fixture.stop(2, &session, &fixture.of_agent(&super::rollout(CODEX_ID)));
    fixture.drain_with(&mut at(&fixture, 110));
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    let expected = link(session, "agent", &["tool-commit"]);
    assert_eq!(fixture.links_at(&commit, 120), [expected]);
}

// REQ-STORE-007, REQ-LINK-005, trace "beside", with a scan that ends at one of its writes: the drain that follows decides the commit again
// without the session, of which no hook has told yet. `captured/` never names what the store lacks, and as long as it does not name the
// session, the first hook that tells of it is news. Afterwards that is none (`unheard` in the header of the model), and the next scan links
// the commit.
// model: Scan.NoNewsIsHidden, Scan.WhatIsThereIsFound
#[test]
fn a_scan_that_ends_leaves_a_session_to_the_next_hook_or_scan() {
    let (fixture, commit) = beside();
    let session = codex(CODEX_ID);
    let transcript = fixture.of_agent(&super::rollout(CODEX_ID));
    let (mut by_a_hook, mut by_a_scan) = (0, 0);
    at_every_write(&fixture, |fixture, at_write| {
        let captured = format!("captured/{}", session.id().as_str());
        let is_captured = fixture.states().contains(&captured);
        let is_stored = !fixture.stored(&session).is_empty();
        assert!(is_stored || !is_captured, "at {at_write}");
        fixture.drain_with(&mut at(fixture, 110));
        let stops = spoke(
            &fixture.code,
            BEGIN + 112,
            Phase::Stop,
            &session,
            &transcript,
        );
        fixture.queue(9, stops);
        fixture.drain_with(&mut at(fixture, 120));
        let is_linked = |seconds| {
            let links = fixture.links_at(&commit, seconds);
            links.iter().any(|link| link.1 == "agent")
        };
        if is_captured {
            scan_at(fixture, 130);
            by_a_scan += 1;
        } else {
            by_a_hook += 1;
        }
        assert!(is_linked(140), "at {at_write}: {}", fixture.tried());
    });
    assert!(by_a_hook > 2 && by_a_scan > 2, "{by_a_hook} {by_a_scan}");
}

// REQ-LINK-005, REQ-NFR-004 (point 4 of the packet): with more events than a look at the queue holds, or than a round of a drain takes,
// nobody knows whether one of the others is of the commit. So it is the drain's, and the scan says that it waits.
#[test]
fn a_commit_is_left_alone_when_the_queue_holds_too_much() {
    let looked = |others: u64, event: &[u8], is_queued: bool| {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        let commit = fixture.commit(11, &["x"]);
        fixture.place_codex(fixture.told(CODEX, &commit));
        let events = format!("{}/events", fixture.register());
        for number in 1..=others {
            crate::write(&format!("{events}/{}", name(number)), event);
        }
        if is_queued {
            fixture.queue_commit(others + 1, 11, &commit);
        }
        let said = fixture.scan(&["--dry-run"]).out;
        let waits = said.contains("1 commit waits for a session");
        (said.contains("Commits: 1 looked at, 1 link"), waits)
    };
    let session = spoke("/x", BEGIN, Phase::Stop, &claude(CLAUDE_ID), "/x/s.jsonl");
    let session = register_core::event::Event::new(session).unwrap();
    let session = session.encode();
    assert_eq!(looked(1, b"", false), (true, false));
    assert_eq!(looked(10_002, b"", false), (false, true));
    assert_eq!(looked(1, session, true), (false, true));
    assert_eq!(looked(10_000, session, true), (false, true));
}
