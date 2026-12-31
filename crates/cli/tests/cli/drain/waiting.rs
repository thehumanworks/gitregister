//! Commits that are not answered at once: because a transcript is behind, because Git is at work, or because something
//! failed.

use std::fs;

use register_core::event::Phase;
use register_core::ids::{CommitId, SessionKey};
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
pub fn until_the_commit(text: &str) -> &str {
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
        (
            machine.git.len(),
            machine.locked,
            machine.looked_for_waiting
        ),
        (0, 0, 0),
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

/// The start of a text, until the end of so many lines or, with `is_cut`, until the middle of the next one.
fn start(text: &str, lines: usize, is_cut: bool) -> &str {
    let whole: usize = text.split_inclusive('\n').take(lines).map(str::len).sum();
    let next = text[whole..].find('\n').unwrap();
    &text[..whole + if is_cut { next / 2 } else { 0 }]
}

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.1): a file with nothing in it, with a part of its first line, or with the
// lines that Claude Code writes before the first message does not say yet of which session it is. It stops before the commit.
#[test]
fn a_commit_waits_for_a_transcript_that_is_only_begun() {
    let cases = [
        (codex(CODEX_ID), CODEX, 11, 0, false),
        (codex(CODEX_ID), CODEX, 11, 0, true),
        (claude(CLAUDE_ID), CLAUDE, 60, 0, false),
        (claude(CLAUDE_ID), CLAUDE, 60, 0, true),
        (claude(CLAUDE_ID), CLAUDE, 60, 2, false),
        (claude(CLAUDE_ID), CLAUDE, 60, 2, true),
    ];
    for (session, text, second, lines, is_cut) in cases {
        let what = format!("{} {lines} {is_cut}", session.as_str());
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(second, &["beds/north.txt"]);
        let text = fixture.told(text, &commit);
        let place = if second == 11 {
            "c/s.jsonl"
        } else {
            "p/s.jsonl"
        };
        let transcript = fixture.place(place, start(&text, lines, is_cut));
        let says = |number, at, phase| {
            let event = spoke(&fixture.code, BEGIN + at, phase, &session, &transcript);
            fixture.queue(number, event);
        };
        says(1, 8, Phase::Start);
        fixture.queue_commit(2, second, &commit);
        fixture.drain_with(&mut at(&fixture, 70));
        assert_eq!(fixture.queued(), [name(2)], "{what}");

        // Nothing is new, so nobody asks.
        let mut machine = at(&fixture, 80);
        fixture.drain_with(&mut machine);
        assert_eq!((machine.git.len(), machine.reads_of(&transcript)), (0, 0));

        fixture.place(place, &text);
        says(3, 100, Phase::End);
        fixture.drain_with(&mut at(&fixture, 101));
        assert_eq!(fixture.queued(), [""; 0], "{what}");
        assert_eq!(fixture.links(&commit).len(), 1, "{what}");
    }
}

/// The queue after a drain that comes when an open session has this file and a commit was made, and the lines of the log.
fn left_with(session: &SessionKey, bytes: &[u8]) -> (Vec<String>, Vec<String>) {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(60, &["beds/north.txt"]);
    let is_codex = session.native() == CODEX_ID;
    let transcript = fixture.place(if is_codex { "c/s.jsonl" } else { "p/s.jsonl" }, bytes);
    let event = spoke(&fixture.code, BEGIN + 8, Phase::Start, session, &transcript);
    fixture.queue(1, event);
    fixture.queue_commit(2, 60, &commit);
    fixture.drain_with(&mut at(&fixture, 70));
    let left = (fixture.queued(), fixture.logged());
    // For this command the day of the commit is over.
    assert_eq!(fixture.links(&commit), []);
    left
}

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.1): more that can be the beginning of the transcript, wherever it is cut.
#[test]
fn whatever_can_be_the_beginning_of_a_transcript_is_waited_for() {
    let (of_claude, of_codex) = (claude(CLAUDE_ID), codex(CODEX_ID));
    let of_sub = claude(&format!("{CLAUDE_ID}.a1b2c3"));
    // As long as a first line of Codex with its instructions, and longer than a line that is read.
    let long = format!("{{\"payload\":{{\"text\":\"{}", "x".repeat(9 << 20));
    let line = CLAUDE.split_inclusive('\n').next().unwrap();
    let another = CLAUDE.replace("0c1d2e3f4a5b", "000000000000");
    for (what, session, bytes) in [
        ("a brace", &of_codex, b"{".to_vec()),
        ("in a letter", &of_codex, b"{\"a\":\"\xe2\x82".to_vec()),
        ("in an escape", &of_codex, b"{\"a\":\"\\u00".to_vec()),
        ("a long line", &of_codex, long.into_bytes()),
        // Nobody can tell.
        ("a line of Claude Code", &of_codex, line.trim_end().into()),
        ("999 lines", &of_claude, line.repeat(999).into_bytes()),
        // They have the ID of the session that started it.
        ("a sub-agent", &of_sub, start(CLAUDE, 2, false).into()),
        // The part that names the session is not whole.
        ("a cut line", &of_claude, start(&another, 0, true).into()),
    ] {
        let (queued, logged) = left_with(session, &bytes);
        assert_eq!(queued, [name(2)], "{what}");
        let line = format!("drain-capture begun session={}", session.id().as_str());
        assert_eq!(logged, [line], "{what}");
    }
}

// REQ-LINK-008, REQ-CAPTURE-008 (ARCHITECTURE section 5.1): a file that can never become the transcript of the session holds up no
// commit.
#[test]
fn a_commit_does_not_wait_for_a_file_that_is_no_beginning() {
    let (of_claude, of_codex) = (claude(CLAUDE_ID), codex(CODEX_ID));
    let another = CLAUDE.replace("0c1d2e3f4a5b", "000000000000");
    let longer = CLAUDE.replace("0c1d2e3f4a5b", "0c1d2e3f4a");
    let line = CLAUDE.split_inclusive('\n').next().unwrap();
    let nul_after = [line.as_bytes(), &[0; 64]].concat();
    for (what, session, bytes) in [
        ("another session", &of_claude, another.clone().into_bytes()),
        (
            "its first lines",
            &of_claude,
            start(&another, 2, false).into(),
        ),
        (
            "its first line",
            &of_claude,
            start(&another, 1, false).trim_end().into(),
        ),
        (
            "a part of the ID",
            &of_claude,
            start(&longer, 2, false).into(),
        ),
        ("Codex", &of_claude, CODEX.into()),
        (
            "the first line of Codex",
            &of_claude,
            start(CODEX, 1, false).into(),
        ),
        ("text", &of_claude, b"hello\nworld\n".to_vec()),
        ("text in a line", &of_claude, b"hello".to_vec()),
        (
            "text after a line",
            &of_claude,
            format!("{line}hello\n").into_bytes(),
        ),
        ("binary", &of_claude, vec![0xff, 0, b'\n', 2, 3, b'\n']),
        ("NUL bytes", &of_claude, vec![0; 4096]),
        ("NUL bytes after a line", &of_claude, nul_after),
        ("1000 lines", &of_claude, line.repeat(1000).into_bytes()),
        ("1100 lines", &of_claude, line.repeat(1100).into_bytes()),
        ("compressed", &of_claude, b"\x28\xb5\x2f\xfd".to_vec()),
        ("Claude Code", &of_codex, CLAUDE.into()),
        ("text", &of_codex, b"hello".to_vec()),
        ("text in braces", &of_codex, b"{hello".to_vec()),
        ("binary", &of_codex, vec![0xff, 0, 1, 2, 3]),
        ("binary in braces", &of_codex, b"{\"\xff\xfe".to_vec()),
        ("NUL bytes", &of_codex, vec![0; 4096]),
        (
            "NUL bytes after a part",
            &of_codex,
            b"{\"type\":\"\0\0\0".to_vec(),
        ),
        ("compressed", &of_codex, b"\x28\xb5\x2f\xfd".to_vec()),
    ] {
        let (queued, logged) = left_with(session, &bytes);
        assert_eq!(queued, [""; 0], "{what} for {}", session.as_str());
        let id = session.id().as_str();
        let line = format!("drain-capture other-session session={id}");
        assert_eq!(logged, [line], "{what}");
    }
}

// REQ-NFR-006, REQ-LINK-008: the log says once for an event of the session that its file is only begun. Rounds that look at it
// again for commits that wait say nothing, and `status` has the word.
#[test]
fn a_begun_transcript_is_said_once_for_an_event() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", "");
    let says = |number, at, phase| {
        let event = spoke(&fixture.code, BEGIN + at, phase, &session, &transcript);
        fixture.queue(number, event);
    };
    says(1, 8, Phase::Stop);
    fixture.drain_with(&mut at(&fixture, 9));
    let line = format!("drain-capture begun session={}", session.id().as_str());
    assert_eq!(fixture.logged(), std::slice::from_ref(&line));
    for n in 0..3 {
        let commit = fixture.commit(60 + n, &[&format!("f{n}")]);
        fixture.queue_commit(10 + n, 60 + n, &commit);
        let mut machine = at(&fixture, 70 + n);
        fixture.drain_with(&mut machine);
        assert_eq!(machine.reads_of(&transcript), 1);
        assert_eq!(fixture.logged().len(), 1, "{n}");
    }
    assert_eq!(fixture.queued().len(), 3);
    let status = run_on(&["status"], &mut at(&fixture, 80)).out;
    let row = status.lines().find(|row| row.contains("last failure"));
    assert!(row.unwrap().ends_with("drain-capture: begun"), "{status}");

    says(20, 90, Phase::Stop);
    fixture.drain_with(&mut at(&fixture, 91));
    assert_eq!(fixture.logged(), [line.clone(), line]);
    assert_eq!(fixture.queued().len(), 3);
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

// REQ-CAPTURE-009, REQ-PRIV-004. A decision can see that its files grew. It cannot authorize
// capture after a pause or in the absence of the state it had when those files were considered.
// model: Watching.NoPrivateEvidence, Watching.UnknownStays
#[test]
fn a_watch_cannot_open_a_session_or_override_a_pause() {
    let (fixture, commit, transcript, text) = behind();
    let session = codex(CODEX_ID);
    fixture.drain_with(&mut at(&fixture, 12));
    let tried = fixture.tried();
    assert!(tried.contains(session.id().as_str()), "{tried}");
    let paused = format!("{}/state/paused", fixture.register());
    let state = format!(
        "{}/state/sessions/{}",
        fixture.register(),
        session.id().as_str()
    );
    let before = fs::read(&state).unwrap();
    let quiet = |seconds| {
        let mut machine = at(&fixture, seconds);
        fixture.drain_with(&mut machine);
        assert!(!machine.opened.contains(&transcript));
        assert_eq!(
            (
                machine.reads_of(&transcript),
                machine.locked,
                machine.git.len()
            ),
            (0, 0, 0)
        );
        assert_eq!(fixture.queued(), [name(2)]);
        assert_eq!(fixture.tried(), tried);
    };
    crate::write(&paused, b"");
    fixture.place("c/s.jsonl", &text);
    quiet(15);
    fs::remove_file(&paused).unwrap();
    fs::remove_file(&state).unwrap();
    quiet(16);
    let other = String::from_utf8(before.clone())
        .unwrap()
        .replace("s.jsonl", "other.jsonl");
    fixture.place("c/other.jsonl", &text);
    fs::write(&state, other).unwrap();
    quiet(17);
    fs::write(&state, before).unwrap();
    fixture.drain_with(&mut at(&fixture, 18));
    assert!(fixture.queued().is_empty());
    assert!(
        fixture
            .links(&commit)
            .iter()
            .any(|(linked, _, _)| *linked == session)
    );
}

// REQ-PRIV-004, REQ-LINK-008. A waiting commit from before watches still has its marker.
// Even the start of the file, normally read for the parent, must wait.
// model: Watching.NoPrivateEvidence, Watching.NoLostMarker
#[test]
fn a_paused_marker_without_a_watch_waits_for_resume() {
    let fixture = Fixture::with_store("sha1");
    let session = codex(CODEX_ID);
    let commit = fixture.commit(11, &["x"]);
    let text = fixture.told(CODEX, &commit);
    let place = super::scenarios::of_codex(CODEX_ID);
    let transcript = fixture.place(&place, until_the_commit(&text));
    fixture.queue(
        1,
        made(&fixture.code, 11, &commit, &[("codex", Some(CODEX_ID))]),
    );
    fixture.drain_with(&mut at(&fixture, 12));
    assert_eq!(fixture.queued(), [name(1)]);
    let tried = format!(
        r#"{{"decided":["{}"],"events":{{}},"t":"tried","v":1}}"#,
        name(1)
    );
    fs::write(format!("{}/state/tried", fixture.register()), &tried).unwrap();
    assert_eq!(fixture.run(&["pause"]).status, 0);
    fixture.place(&place, &text);
    let mut paused = at(&fixture, 13);
    fixture.drain_with(&mut paused);
    assert!(!paused.opened.contains(&transcript));
    assert_eq!((paused.locked, paused.git.len()), (0, 0));
    assert_eq!(fixture.tried(), tried);
    assert_eq!(fixture.queued(), [name(1)]);
    resume(&fixture, 60);
    assert!(fixture.queued().is_empty());
    assert_eq!(fixture.stored(&session), [text]);
}

/// Run the drain that resume starts, at the clock of the fixture.
pub fn resume(fixture: &Fixture, seconds: u64) {
    let mut machine = at(fixture, seconds);
    machine.starts = true;
    assert_eq!(run_on(&["resume"], &mut machine).status, 0);
    fixture.drain_with(&mut at(fixture, seconds));
}

// REQ-PRIV-004, REQ-CAPTURE-009. Another session makes a round necessary. The commit has no
// marker and the earlier watch is its only way to hear about the silent session on resume.
// model: Watching.GrowthIsHeard, Watching.NoPrivateEvidence
#[test]
fn a_paused_round_remembers_an_idle_watch() {
    let (fixture, commit, transcript, text) = behind();
    fixture.drain_with(&mut at(&fixture, 12));
    let tried = fixture.tried();
    assert!(tried.contains("\"watch\""));
    let other = fixture.place("p/other.jsonl", CLAUDE);
    fixture.queue(
        3,
        spoke(
            "/elsewhere",
            BEGIN + 13,
            Phase::Start,
            &claude(CLAUDE_ID),
            &other,
        ),
    );
    assert_eq!(fixture.run(&["pause"]).status, 0);
    fixture.place("c/s.jsonl", &text);
    let mut paused = at(&fixture, 14);
    fixture.drain_with(&mut paused);
    assert!(paused.locked > 0);
    assert!(!paused.opened.contains(&transcript));
    assert_eq!(fixture.queued(), [name(2), name(3)]);
    assert_eq!(fixture.tried(), tried);
    resume(&fixture, 60);
    assert!(fixture.queued().is_empty());
    assert_eq!(
        fixture.links(&commit),
        [link(codex(CODEX_ID), "agent", &["tool-commit"])]
    );
}

// REQ-PRIV-004, REQ-LINK-008. A waiting commit's candidate state is temporarily missing.
// The round would normally open every silent session to find out whose child it is.
#[test]
fn a_paused_round_defers_silent_ancestry() {
    let (fixture, commit, _, text) = behind();
    fixture.drain_with(&mut at(&fixture, 12));
    let session = codex(CODEX_ID);
    let state = format!(
        "{}/state/sessions/{}",
        fixture.register(),
        session.id().as_str()
    );
    let before = fs::read(&state).unwrap();
    fs::remove_file(&state).unwrap();
    let other = fixture.place("p/other.jsonl", CLAUDE);
    fixture.queue(
        3,
        spoke(
            "/elsewhere",
            BEGIN + 13,
            Phase::Start,
            &claude(CLAUDE_ID),
            &other,
        ),
    );
    assert_eq!(fixture.run(&["pause"]).status, 0);
    let mut paused = at(&fixture, 14);
    fixture.drain_with(&mut paused);
    assert!(!paused.opened.contains(&other));
    assert_eq!(fixture.queued(), [name(2), name(3)]);
    fs::write(&state, before).unwrap();
    fixture.place("c/s.jsonl", &text);
    resume(&fixture, 60);
    assert!(fixture.queued().is_empty());
    assert_eq!(
        fixture.links(&commit),
        [link(session, "agent", &["tool-commit"])]
    );
}

// REQ-PRIV-004, REQ-CAPTURE-008. The lock protects this replacement of the shared state just as it protects an import.
// model: Watching.NoPrivateEvidence, Watching.RetryCountStays
#[test]
fn a_purge_removes_the_observations_of_its_session() {
    let (fixture, _, _, _) = behind();
    let session = codex(CODEX_ID);
    fixture.drain_with(&mut at(&fixture, 12));
    let tried = fixture.tried();
    assert!(tried.contains(session.id().as_str()));
    // Keep the real observation and put another waiting decision and an unrelated failure beside it.
    let (watched, waiting, failed) = (name(2), name(3), name(4));
    let together = tried.replace(
        &format!(r#""decided":["{watched}"],"events":{{}}"#),
        &format!(r#""decided":["{watched}","{waiting}"],"events":{{"{failed}":2}}"#),
    );
    assert_ne!(together, tried);
    fs::write(format!("{}/state/tried", fixture.register()), together).unwrap();
    let purged = run_on(&["purge", session.as_str()], &mut at(&fixture, 13));
    assert_eq!((purged.status, purged.err.as_str()), (0, ""));
    let after = fixture.tried();
    assert!(!after.contains(session.id().as_str()));
    // The last watch is gone, so this is version 1 again. Only its decision goes with it.
    assert_eq!(
        after,
        format!(r#"{{"decided":["{waiting}"],"events":{{"{failed}":2}},"t":"tried","v":1}}"#)
    );
}
