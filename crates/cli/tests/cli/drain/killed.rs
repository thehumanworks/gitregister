//! A drain that ends at any point, and the next one (REQ-STORE-007).

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use register_core::event::Phase;
use register_core::ids::{CommitId, SessionKey};
use register_kernel::names::LEDGER_REF;

use super::commits::{BEGIN, link, made};
use super::rewrites::waiting;
use super::waiting::at;
use super::{
    CLAUDE, CLAUDE_ID, CLAUDE_SUB, CODEX, CODEX_ID, another_prompt, before_the_calls, claude,
    codex, name, spoke,
};
use crate::copy;
use crate::disturbed::{Disturbed, Fault};
use crate::{Fixture, everything, git};

/// The names and the contents of state files.
type States = Vec<(String, Vec<u8>)>;

/// What a drain leaves: the refs, the state files and the queue. Of the ledger it is the tree and not the commit, because
/// what two drains recorded one after the other has a commit more.
fn left(fixture: &Fixture) -> (String, States, Vec<String>) {
    let store = fixture.store();
    let format = format!(
        "--format=%(refname) %(if:equals={LEDGER_REF})%(refname)%(then)%(tree)%(else)%(objectname)%(end)"
    );
    let refs = git(&store, &["for-each-ref", &format]);
    let read = |name: String| {
        let path = format!("{}/state/{name}", fixture.register());
        let bytes = fs::read(path).unwrap();
        (name, bytes)
    };
    let states = fixture.states().into_iter().map(read).collect();
    (refs, states, fixture.queued())
}

/// The same without the files that only save work. A failure to write one of these is no reason to handle an event again.
fn without_savings(
    (refs, mut states, queued): (String, States, Vec<String>),
) -> (String, States, Vec<String>) {
    states.retain(|(name, _)| name.starts_with("sessions/"));
    (refs, states, queued)
}

/// How the first drain goes wrong.
#[derive(Clone, Copy, PartialEq)]
enum Trouble {
    /// One call fails, whichever, and the drain goes on.
    Failure,
    /// The process ends within or after a call.
    End,
}

/// Disturbs a drain at every call, and lets the next one follow: it has to leave exactly what one that nobody disturbed
/// leaves.
fn disturb_everywhere(fixture: &Fixture, trouble: Trouble) {
    disturb_on(fixture, trouble, || Disturbed::new(&fixture.code));
}

/// The same on machines of the test.
fn disturb_on(fixture: &Fixture, trouble: Trouble, new_machine: impl Fn() -> Disturbed) {
    let register = fixture.register();
    let start = fixture.dir.at("start");
    copy(&register, &start);
    let mut machine = new_machine();
    fixture.drain_with(&mut machine);
    let calls = machine.calls;
    assert!((30..200).contains(&calls), "{calls}");
    let expected = left(fixture);
    assert_eq!(expected.2, [""; 0]);

    // What ends after a call that only read has the disk of what ended after the last one that wrote.
    let after = machine.changes.iter().map(|at| (*at, Fault::EndsAfter));
    let within = machine.with_input.iter().map(|at| (*at, Fault::EndsWithin));
    let ends = [(1, Fault::EndsAfter)]
        .into_iter()
        .chain(after)
        .chain(within);
    let faults: Vec<(usize, Fault)> = match trouble {
        Trouble::Failure => (1..=calls).map(|at| (at, Fault::Fails)).collect(),
        Trouble::End => ends.collect(),
    };
    let (mut repeated, mut done) = (0, 0);
    // The next drain does the same with the same register, so each is looked at once.
    let mut seen: Vec<BTreeMap<PathBuf, Vec<u8>>> = Vec::new();
    for (at, fault) in faults {
        copy(&start, &register);
        let mut machine = new_machine();
        machine.fault = Some((at, fault));
        fixture.drain_with(&mut machine);
        drop(machine);
        match fixture.queued().is_empty() {
            true => done += 1,
            false => repeated += 1,
        }
        assert_eq!(fixture.names("events/failed"), [""; 0], "{fault:?} at {at}");
        let mut disk = everything(&register);
        disk.retain(|path, _| !path.ends_with("log"));
        if seen.contains(&disk) {
            continue;
        }
        seen.push(disk);
        fixture.drain_with(&mut new_machine());
        let (found, expected) = match fault {
            Fault::Fails => (
                without_savings(left(fixture)),
                without_savings(expected.clone()),
            ),
            _ => (left(fixture), expected.clone()),
        };
        assert!(
            found == expected,
            "{fault:?} at {at}: {} {}",
            found.0,
            expected.0
        );
        let tried = fs::read_to_string(format!("{register}/state/tried"));
        assert!(!tried.unwrap_or_default().contains(&name(1)[..20]));
    }
    // Both before and after the last event went.
    assert!(repeated > 3 && done > 0, "{repeated} {done}");
}

/// Puts a session of Claude Code with a new sub-agent, a new session of Codex and a commit of the sub-agent into the queue.
fn queue_all(fixture: &Fixture, text: &str) -> CommitId {
    let commit = fixture.commit(602, &["plan.txt"]);
    let transcript = fixture.place("p/s.jsonl", text);
    let sub = fixture.told(CLAUDE_SUB, &commit);
    fixture.place("p/s/subagents/agent-a1b2c3d4e5f60718.jsonl", sub);
    let other = fixture.place("c/s.jsonl", fixture.told(CODEX, &commit));
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    fixture.said_here(2, Phase::End, &codex(CODEX_ID), &other);
    fixture.queue_commit(3, 602, &commit);
    commit
}

/// The sessions that the commit is linked to.
fn linked(fixture: &Fixture, commit: &CommitId) -> Vec<SessionKey> {
    let links = fixture.links(commit).into_iter();
    links.map(|(session, _, _)| session).collect()
}

/// A drain that makes a capture take the place of an earlier one, and captures two sessions for the first time. So it makes
/// every call that any drain of sessions makes.
fn replacing_drain(trouble: Trouble) {
    let fixture = Fixture::with_store("sha256");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    fixture.drain_with(&mut Disturbed::new(&fixture.code));
    let grown = [CLAUDE, &another_prompt("And the hedge.")].concat();
    let commit = queue_all(&fixture, &grown);
    disturb_everywhere(&fixture, trouble);
    assert_eq!(linked(&fixture, &commit).len(), 2);
    assert_eq!(fixture.stored(&session), [grown]);
    assert_eq!(fixture.current(&session).len(), 1);
    assert_eq!(fixture.ledger().sessions().len(), 3);
}

// REQ-STORE-007, REQ-CAPTURE-010: the ledger and every ref are new.
// model: Drain.NoEventIsLost, Drain.NothingIsWrittenTwice
#[test]
fn a_first_drain_that_ends_anywhere_is_completed_by_the_next_one() {
    let fixture = Fixture::with_store("sha1");
    let commit = queue_all(&fixture, CLAUDE);
    disturb_everywhere(&fixture, Trouble::End);
    assert_eq!(linked(&fixture, &commit).len(), 2);
    assert_eq!(fixture.ledger().sessions().len(), 3);
}

// REQ-STORE-007, REQ-CAPTURE-005
// model: Drain.NoEventIsLost, Drain.NothingIsWrittenTwice
#[test]
fn a_drain_that_replaces_and_ends_anywhere_is_completed_by_the_next_one() {
    replacing_drain(Trouble::End);
}

// REQ-STORE-007, REQ-CAPTURE-008, REQ-CAPTURE-010
// model: Drain.NoEventIsLost, Drain.NothingIsWrittenTwice
#[test]
fn a_drain_in_which_a_call_fails_is_completed_by_the_next_one() {
    replacing_drain(Trouble::Failure);
}

// REQ-STORE-007, REQ-LINEAGE-001 (ARCHITECTURE section 5.1): a commit and its rewrite waited, and there is news. Wherever the
// drain ends, `tried` says nothing that keeps the next one from the copy.
// model: Drain.NoEventIsLost, Drain.NothingIsWrittenTwice
#[test]
fn a_drain_that_passes_links_on_and_ends_anywhere_is_completed_by_the_next_one() {
    let (fixture, [old, new], transcript, text) = waiting();
    fixture.place("c/s.jsonl", &text);
    let session = codex(CODEX_ID);
    let at_a_hundred = BEGIN + 100;
    let stopped = spoke(
        &fixture.code,
        at_a_hundred,
        Phase::Stop,
        &session,
        &transcript,
    );
    fixture.queue(6, stopped);
    disturb_on(&fixture, Trouble::End, || at(&fixture, 101));
    for commit in [&old, &new] {
        assert_eq!(linked(&fixture, commit), std::slice::from_ref(&session));
    }
}

// REQ-LINK-001, REQ-STORE-007, REQ-CAPTURE-008 (ARCHITECTURE section 5.1, step 3): two commits wait, and the drain of a third
// one captures their session. Wherever it ends, `captured/` does not say that the session is unchanged before `tried` says
// that they are to be decided.
// model: Drain.NoEventIsLost, Drain.NothingIsWrittenTwice
#[test]
fn a_drain_that_has_news_for_other_commits_and_ends_anywhere_is_completed_by_the_next_one() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", before_the_calls(CLAUDE));
    let start = spoke(
        &fixture.code,
        BEGIN + 8,
        Phase::Start,
        &session,
        &transcript,
    );
    fixture.queue(1, start);
    let edited = [(2, "plan.txt"), (3, "beds/north.txt")].map(|(number, file)| {
        let commit = fixture.commit(600 + number, &[file]);
        fixture.queue_commit(number, 600 + number, &commit);
        commit
    });
    fixture.drain_with(&mut at(&fixture, 610));
    assert_eq!(fixture.queued(), [name(2), name(3)]);
    let third = fixture.commit(620, &["x"]);
    let text = [CLAUDE, &another_prompt("Thank you.")].concat();
    fixture.place("p/s.jsonl", fixture.told(&text, &third));
    let markers = [("claude-code", Some(CLAUDE_ID))];
    fixture.queue(4, made(&fixture.code, 620, &third, &markers));
    disturb_on(&fixture, Trouble::End, || at(&fixture, 7300));
    let assisted = link(session, "assisted", &["files:1"]);
    for commit in &edited {
        assert_eq!(fixture.links(commit), std::slice::from_ref(&assisted));
    }
}
