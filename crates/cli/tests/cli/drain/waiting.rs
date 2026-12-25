//! Commits that are not answered at once: because a transcript is behind, because Git is at work, or because something
//! failed.

use std::fs;

use register_core::event::Phase;
use register_core::ids::CommitId;
use register_kernel::names::LEDGER_REF;

use super::commits::{BEGIN, Link, commit_in, link, links_in, made};
use super::{CLAUDE, CLAUDE_ID, CODEX, CODEX_ID, claude, codex, name, said, spoke};
use crate::disturbed::Disturbed;
use crate::{Fixture, git, plant, run_on};

pub const DAY: u64 = 86_400;

/// The machine at a time.
pub fn at(fixture: &Fixture, seconds: u64) -> Disturbed {
    let mut machine = Disturbed::new(&fixture.code);
    machine.now = (BEGIN + seconds) * 1_000_000_000;
    machine
}

/// The transcript of Codex until its commit, which it does not have yet.
fn until_the_commit(text: &str) -> &str {
    let call = text.find("\"id\":\"exec-1\"").unwrap();
    &text[..text[..call].rfind('\n').unwrap() + 1]
}

/// A repository in which a session of Codex made a commit at second 11, and its transcript, which stops before that.
pub fn behind() -> (Fixture, CommitId, String, String) {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(11, &["x"]);
    let text = fixture.told(CODEX, &commit);
    // It worked in the worktree before.
    let transcript = fixture.place("c/s.jsonl", until_the_commit(&text));
    fixture.queue(
        1,
        spoke(
            &fixture.code,
            BEGIN + 8,
            Phase::Start,
            &codex(CODEX_ID),
            &transcript,
        ),
    );
    fixture.queue(2, made(&fixture.code, 11, &commit, &[]));
    (fixture, commit, transcript, text)
}

impl Fixture {
    pub fn tried(&self) -> String {
        let path = format!("{}/state/tried", self.register());
        fs::read_to_string(path).unwrap_or_default()
    }
}

// REQ-LINK-005, REQ-CAPTURE-009: a commit whose session has not said yet that it made it is decided again when there is news,
// and costs nothing before.
#[test]
fn a_commit_waits_for_the_transcript_that_is_behind() {
    let (fixture, commit, transcript, text) = behind();
    let session = codex(CODEX_ID);
    fixture.queue(
        3,
        spoke(
            &fixture.code,
            BEGIN + 12,
            Phase::Stop,
            &session,
            &transcript,
        ),
    );
    fixture.drain_with(&mut at(&fixture, 20));
    assert_eq!(fixture.queued(), [name(2)]);
    let decided = format!("\"decided\":[\"{}\"]", name(2));
    assert!(fixture.tried().contains(&decided), "{}", fixture.tried());
    // Nobody is linked, and to look at it is no news.
    let mut machine = at(&fixture, 25);
    machine.drains = true;
    let shown = run_on(&["show", commit.as_str(), "--json"], &mut machine);
    assert_eq!(links_in(&shown.json()), []);
    assert_eq!((fixture.queued(), machine.locked), (vec![name(2)], 0));

    // Nothing is new.
    let before = fixture.everything();
    let mut machine = at(&fixture, 30);
    fixture.drain_with(&mut machine);
    assert_eq!(
        (machine.git.len(), machine.locked),
        (0, 0),
        "{:?}",
        machine.git
    );
    assert_eq!(machine.reads_of(&transcript), 0);
    assert_eq!(fixture.everything(), before);

    // What is new is of nobody who works here.
    let elsewhere = fixture.place("p/s.jsonl", CLAUDE);
    fixture.queue(
        4,
        spoke(
            "/work",
            BEGIN + 30,
            Phase::Stop,
            &claude(CLAUDE_ID),
            &elsewhere,
        ),
    );
    let mut machine = at(&fixture, 31);
    fixture.drain_with(&mut machine);
    let is_of_commits =
        |command: &&String| command.starts_with("Code:") && !command.contains("git config");
    assert_eq!(machine.git.iter().find(is_of_commits), None);
    assert_eq!(machine.reads_of(&transcript), 0);
    assert_eq!(fixture.queued(), [name(2)]);

    fixture.place("c/s.jsonl", &text);
    fixture.queue(
        5,
        spoke(
            &fixture.code,
            BEGIN + 100,
            Phase::Stop,
            &session,
            &transcript,
        ),
    );
    fixture.drain_with(&mut at(&fixture, 101));
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    let expected = link(session, "agent", &["tool-commit"]);
    assert_eq!(fixture.links(&commit), [expected]);
    assert!(
        fixture.tried().contains("\"decided\":[]"),
        "{}",
        fixture.tried()
    );
}

// REQ-LINK-007, REQ-CAPTURE-009: a session that never ended is waited for a day and no longer.
#[test]
fn a_commit_is_decided_a_last_time_after_a_day() {
    let (fixture, commit, transcript, _) = behind();
    fixture.queue(
        3,
        spoke(
            &fixture.code,
            BEGIN + 12,
            Phase::Stop,
            &codex(CODEX_ID),
            &transcript,
        ),
    );
    for (seconds, expected) in [
        (20, vec![name(2)]),
        (DAY, vec![name(2)]),
        (DAY + 12, Vec::new()),
    ] {
        fixture.drain_with(&mut at(&fixture, seconds));
        assert_eq!(fixture.queued(), expected, "{seconds}");
    }
    assert_eq!(fixture.links(&commit), []);
    assert_eq!(fixture.log(), "");
}

// REQ-LINEAGE-001, REQ-CAPTURE-009: the commits that a sequence makes wait for its end, in the worktree that it runs in and
// in no other.
#[test]
fn commits_wait_for_the_end_of_a_sequence() {
    for kind in ["rebase-merge", "rebase-apply", "sequencer"] {
        let fixture = Fixture::with_store("sha1");
        let other = fixture.dir.at("other");
        git(&fixture.code, &["worktree", "add", "-q", &other, "side"]);
        let commit = fixture.commit(60, &["beds/north.txt"]);
        let there = commit_in(&other, 60, &["beds/north.txt"]);
        let here = format!("{}/.git/{kind}", fixture.code);
        let in_other = format!("{}/.git/worktrees/other/{kind}", fixture.code);
        let session = claude(CLAUDE_ID);
        let transcript = fixture.place("p/s.jsonl", fixture.told(CLAUDE, &commit));
        let expected = |is_answered: bool| -> Vec<Link> {
            let one = link(session.clone(), "assisted", &["files:1"]);
            is_answered.then_some(one).into_iter().collect()
        };

        fixture.stop(1, &session, &transcript);
        fixture.queue_commit(2, 60, &commit);
        fixture.queue(3, made(&other, 60, &there, &[]));
        fs::create_dir(&here).unwrap();
        fixture.drain();
        assert_eq!(fixture.queued(), [name(2)], "{kind}");
        // While it lasts, each of its commits starts a drain. None of them starts Git.
        for _ in 0..4 {
            let mut machine = Disturbed::new(&fixture.code);
            fixture.drain_with(&mut machine);
            assert_eq!((machine.git.len(), machine.locked), (0, 0), "{kind}");
            assert_eq!(fixture.queued(), [name(2)], "{kind}");
        }
        fs::remove_dir(&here).unwrap();
        fs::create_dir(&in_other).unwrap();
        fixture.queue(3, made(&other, 60, &there, &[]));
        fixture.drain();
        assert_eq!(fixture.queued(), [name(3)], "{kind}");
        assert_eq!(fixture.links(&commit), expected(true));
        fs::remove_dir(&in_other).unwrap();
        fixture.drain();
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        // Nobody edited a file there.
        assert_eq!(fixture.links(&there), expected(false));
    }
}

// REQ-LINEAGE-001: a commit that nothing reaches any more, one that Git does not have, and what is no commit. None is a
// failure, and none keeps the one beside it from being answered. The first is kept for a minute, in which a pair can come.
#[test]
fn a_commit_that_is_gone_is_dropped() {
    let fixture = Fixture::with_store("sha1");
    let lost = fixture.commit(59, &["beds/north.txt"]);
    git(&fixture.code, &["update-ref", "refs/heads/main", "HEAD~1"]);
    let commit = fixture.commit(60, &["beds/north.txt"]);
    let blob = git(&fixture.code, &["rev-parse", "HEAD:beds/north.txt"]);
    let transcript = fixture.place("p/s.jsonl", fixture.told(CLAUDE, &commit));
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    let unknown = ["a".repeat(40), "b".repeat(64), blob.trim_end().to_string()];
    let unknown = unknown.map(|id| CommitId::new(&id).unwrap());
    for (number, id) in (2..).zip([&lost].into_iter().chain(&unknown).chain([&commit])) {
        fixture.queue_commit(number, 60, id);
    }
    fixture.drain_with(&mut at(&fixture, 70));
    assert_eq!(fixture.queued(), [name(2)]);
    let note = format!("\"unreached\":{{\"{}\":{}}}", name(2), BEGIN + 70);
    assert!(fixture.tried().contains(&note), "{}", fixture.tried());
    assert_eq!(fixture.links(&commit).len(), 1);
    fixture.drain_with(&mut at(&fixture, 130));
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert!(!fixture.tried().contains("unreached"));
    assert_eq!(fixture.names("events/failed"), [""; 0]);
    assert_eq!(fixture.links(&lost), []);
}

// REQ-CAPTURE-008: Git fails while a step asks it. The event stays for another try, twice, and then it is set aside.
#[test]
fn a_commit_is_tried_three_times() {
    for (step, refused, operation) in [
        ("the ledger", "refs/register/ledge[r]", "drain-link git"),
        ("the sessions", "refs/register/sessions", "drain-link git"),
        (
            "the links that there are",
            "Store: git cat-file --batch",
            "drain-link git",
        ),
        ("whether it is here", "Code: git cat-file", "drain-link git"),
        (
            "whether it is reached",
            "rev-list --stdin --not",
            "drain-link git",
        ),
        ("what it changed", "diff-tree", "drain-link git"),
        ("the history", "rev-list --first-parent", "drain-link git"),
    ] {
        let fixture = Fixture::with_store("sha1");
        let first = fixture.commit(50, &["beds/north.txt"]);
        let session = claude(CLAUDE_ID);
        let transcript = fixture.place("p/s.jsonl", fixture.told(CLAUDE, &first));
        // The session and a ledger are there already.
        fixture.said_here(1, Phase::End, &session, &transcript);
        fixture.queue_commit(2, 50, &first);
        fixture.drain();
        assert_eq!((fixture.queued(), fixture.log()), Default::default());

        let commit = fixture.commit(60, &["beds/north.txt", "plan.txt"]);
        fixture.queue_commit(3, 60, &commit);
        for tries in 1..=3 {
            let mut machine = Disturbed::new(&fixture.code);
            machine.refuses = Some(refused);
            fixture.drain_with(&mut machine);
            let (waiting, aside) = match tries {
                3 => (Vec::new(), vec![name(3)]),
                _ => (vec![name(3)], Vec::new()),
            };
            assert_eq!(fixture.queued(), waiting, "{step} {tries}");
            assert_eq!(fixture.names("events/failed"), aside, "{step} {tries}");
            let logged = fixture.logged();
            assert_eq!(logged.len(), tries, "{step} {logged:?}");
            let line = &logged[tries - 1];
            assert!(line.starts_with(operation), "{step} {line}");
        }
        assert_eq!(fixture.links(&commit), []);
    }
}

// REQ-CAPTURE-008, FORMATS section 3.0: nothing can be added to a ledger of a newer format. No event is tried, not even one
// that needs no ledger, and each drain says so once.
#[test]
fn a_ledger_of_a_newer_format_stops_the_drain() {
    let only_start: fn(&Fixture, &CommitId, &str) = |fixture, _, transcript| {
        fixture.queue(1, said(Phase::Start, &claude(CLAUDE_ID), transcript));
    };
    let all: fn(&Fixture, &CommitId, &str) = |fixture, commit, transcript| {
        fixture.stop(1, &claude(CLAUDE_ID), transcript);
        fixture.queue_commit(2, 60, commit);
        fixture.queue_bytes(&name(3), b"no event");
    };
    for queue in [only_start, all] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(60, &["beds/north.txt"]);
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        let newer = plant::file("format", b"gitregister-ledger 2\n");
        let planted = plant::commit(&fixture.store(), &[newer]);
        plant::point(&fixture.store(), LEDGER_REF, planted.as_str());
        queue(&fixture, &commit, &transcript);
        let before = (fixture.refs(), fixture.queued(), fixture.states());
        for drains in 1..=3 {
            fixture.drain();
            let after = (fixture.refs(), fixture.queued(), fixture.states());
            assert_eq!(after, before);
            assert_eq!(fixture.names("events/failed"), [""; 0]);
            assert_eq!(fixture.tried(), "");
            assert_eq!(fixture.logged(), vec!["drain-queue newer"; drains]);
        }
    }
}

// REQ-PRIV-004, REQ-LINK-008: while capture is paused no transcript is read for a commit either. The commit needs what the
// pause holds back, so it waits with it, and is decided when the person goes on.
#[test]
fn a_commit_waits_while_capture_is_paused() {
    for is_stored in [true, false] {
        let fixture = Fixture::with_store("sha1");
        let session = claude(CLAUDE_ID);
        let commit = fixture.commit(60, &["beds/north.txt"]);
        let text = fixture.told(CLAUDE, &commit);
        let transcript = fixture.place("p/s.jsonl", &text);
        if is_stored {
            fixture.stop(1, &session, &transcript);
            fixture.drain();
        }
        let state = format!("{}/state/paused", fixture.register());
        crate::write(&state, b"");
        // It has grown since.
        let grown = format!("{text}{{}}\n");
        fixture.place("p/s.jsonl", &grown);
        fixture.stop(2, &session, &transcript);
        fixture.queue_commit(3, 60, &commit);
        // More often than an event that fails is tried.
        for _ in 0..4 {
            let mut machine = Disturbed::new(&fixture.code);
            fixture.drain_with(&mut machine);
            assert_eq!(machine.reads_of(&transcript), 0, "{is_stored}");
        }
        assert_eq!(fixture.log(), "", "{is_stored}");
        assert_eq!(fixture.queued(), [name(2), name(3)], "{is_stored}");
        let stored: &[_] = if is_stored { &[text] } else { &[] };
        assert_eq!(fixture.stored(&session), stored);
        assert_eq!(fixture.links(&commit), []);

        std::fs::remove_file(&state).unwrap();
        fixture.drain_with(&mut Disturbed::new(&fixture.code));
        assert_eq!(fixture.queued(), [""; 0]);
        assert_eq!(fixture.stored(&session), [grown]);
        let expected = link(session, "assisted", &["files:1"]);
        assert_eq!(fixture.links(&commit), [expected]);
    }
}
