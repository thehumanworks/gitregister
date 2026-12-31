//! The commands that answer from the store drain before they read (REQ-CAPTURE-009, ARCHITECTURE section 5.1).

use std::ffi::OsString;
use std::io::{self, ErrorKind, Write};

use register_cli::{Start, run};
use register_core::event::{Body, Pairs, Rewrite};
use register_core::ids::{CommitId, Time};
use register_core::json::Json;
use register_core::record::Rewrite as How;
use register_host::{Host, Locked};
use register_kernel::names::LEDGER_REF;

use super::commits::{BEGIN, link, links_in, made};
use super::scenarios::of_codex;
use super::{CLAUDE_ID, CODEX, CODEX_ID, absolute, claude, codex, name, spoke};
use crate::disturbed::Disturbed;
use crate::{Fixture, Ran, plant, real, run_on};

/// The documents that say whether the queue was read.
const DOCUMENTS: [&[&str]; 4] = [
    &["show", "HEAD", "--json"],
    &["log", "--json"],
    &["sessions", "--json"],
    &["sessions", "HEAD~1..HEAD", "--json"],
];

const NOT_READ: &str = "gitregister: the events that wait could not be handled now, so what they tell of is not in this answer. Run 'gitregister status' to see what waits.\n";

/// A repository in whose queue a session made the last commit, and the commit.
fn queued() -> (Fixture, CommitId) {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(11, &["x"]);
    let transcript = fixture.place("c/s.jsonl", fixture.told(CODEX, &commit));
    fixture.queue_commit(1, 11, &commit);
    fixture.stop(2, &codex(CODEX_ID), &transcript);
    (fixture, commit)
}

fn is_not_read(ran: &Ran) -> bool {
    match ran.json().get("queueNotRead") {
        Some(Json::Bool(is_not_read)) => *is_not_read,
        other => panic!("{other:?}"),
    }
}

/// Runs a command on a machine on which a drain may write.
fn read_with(arguments: &[&str], machine: &mut Disturbed) -> Ran {
    machine.drains = true;
    run_on(arguments, machine)
}

// REQ-INST-005, REQ-CAPTURE-009: the help of a command says that it takes no lock only when that is so. Those that drain
// first say that they can wait.
#[test]
fn the_help_says_whether_a_command_takes_the_lock() {
    for (arguments, drains) in [
        (&["show", "HEAD"][..], true),
        (&["log"], true),
        (&["sessions"], true),
        (&["transcript", CODEX_ID], true),
        (&["status"], false),
    ] {
        let (fixture, _) = queued();
        let mut machine = Disturbed::new(&fixture.code);
        read_with(arguments, &mut machine);
        let help = fixture.run(&["help", arguments[0]]).out;
        // The help is broken into lines.
        let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
        let says = |words: &str| help.contains(words);
        assert_eq!(machine.locked > 0, drains, "{arguments:?}");
        assert_eq!(says("records what the hooks have queued"), drains, "{help}");
        assert_eq!(says("takes no lock"), !drains, "{help}");
    }
}

// REQ-CAPTURE-001, REQ-CAPTURE-009, REQ-LINK-005: right after the commit, whichever command is the first.
#[test]
fn a_reader_shows_what_was_queued_a_moment_ago() {
    let id = &codex(CODEX_ID).id().as_str()[..8].to_string();
    let first: [&[&str]; 4] = [
        &["show", "HEAD"],
        &["sessions"],
        &["sessions", "HEAD~1..HEAD"],
        &["transcript", id],
    ];
    for arguments in first {
        let (fixture, commit) = queued();
        let ran = fixture.run(arguments);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{arguments:?}");
        let said = match arguments[0] {
            "show" => "tool-commit",
            // The command that made the commit.
            "transcript" => "Add the plan",
            _ => CODEX_ID,
        };
        assert!(ran.out.contains(said), "{arguments:?} {}", ran.out);
        let expected = link(codex(CODEX_ID), "agent", &["tool-commit"]);
        assert_eq!(fixture.links(&commit), [expected]);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        for document in DOCUMENTS {
            assert!(!is_not_read(&fixture.run(document)));
        }
    }
}

// REQ-CAPTURE-009, REQ-NFR-004: with nothing to do the drain is no more than a look at a directory. Events that are kept on
// purpose are nothing to do.
#[test]
fn a_reader_with_nothing_to_drain_asks_git_nothing_for_it() {
    let (fixture, commit) = queued();
    let commands = |arguments: &[&str]| {
        let mut machine = Disturbed::new(&fixture.code);
        let ran = read_with(arguments, &mut machine);
        assert_eq!((ran.status, ran.err.as_str(), machine.locked), (0, "", 0));
        machine.git
    };
    fixture.drain();
    // The commands of the query alone: with the queue away there is no drain at all.
    let expected = DOCUMENTS.map(commands);
    let asked = |word: &str| {
        expected[0]
            .iter()
            .filter(|command| command.contains(word))
            .count()
    };
    // Every drain asks the first two, and for the ledger once more than the query.
    let words = [
        "git config",
        "refs/register/sessions",
        "refs/register/ledge",
    ];
    assert_eq!(words.map(asked), [0, 0, 1], "{:?}", expected[0]);

    let at = Time::new(BEGIN).unwrap();
    let pairs = Pairs::new(vec![(
        commit.clone(),
        CommitId::new(&"b".repeat(40)).unwrap(),
    )]);
    let rewrite = Rewrite {
        at,
        worktree: absolute(&fixture.code),
        how: How::Amend,
        pairs: pairs.unwrap(),
    };
    // In the middle of a rebase.
    let rebase = format!("{}/.git/rebase-merge", fixture.code);
    std::fs::create_dir(&rebase).unwrap();
    fixture.queue(3, Body::Rewrite(rewrite));
    assert_eq!(DOCUMENTS.map(commands), expected);
    std::fs::remove_dir(&rebase).unwrap();

    // The worktree is free, and the old commit of a rewrite waits for a transcript.
    let (waiting, _, transcript, _) = super::rewrites::waiting();
    let in_time = |fixture: &Fixture, arguments: &[&str], seconds| {
        let mut machine = super::waiting::at(fixture, seconds);
        let ran = read_with(arguments, &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        (machine.git, machine.locked)
    };
    let register = waiting.register();
    let events = [2, 4].map(|number| format!("{register}/events/{}", name(number)));
    let texts = events.clone().map(|event| std::fs::read(event).unwrap());
    let looks = || {
        let seconds = [32, 80, 200].iter();
        let looks = seconds.flat_map(|at| DOCUMENTS.map(|one| in_time(&waiting, one, *at)));
        looks.collect::<Vec<_>>()
    };
    let found = looks();
    assert!(found.iter().all(|(_, locked)| *locked == 0));
    // They ask Git what they ask when the queue is empty.
    events
        .iter()
        .for_each(|event| std::fs::remove_file(event).unwrap());
    assert_eq!(looks(), found);
    for (event, text) in events.iter().zip(texts) {
        crate::write(event, &text);
    }
    waiting.stop(5, &codex(CODEX_ID), &transcript);
    assert_eq!(in_time(&waiting, DOCUMENTS[0], 201).1, 1);
    std::fs::create_dir(&rebase).unwrap();

    crate::write(&format!("{}/state/paused", fixture.register()), b"");
    let transcript = fixture.of_agent("c/s.jsonl");
    fixture.stop(4, &codex(CODEX_ID), &transcript);
    assert_eq!(DOCUMENTS.map(commands), expected);
    assert_eq!(fixture.queued(), [name(3), name(4)]);
}

// REQ-CAPTURE-009, REQ-QUERY-006 (DECISIONS D102): the state file of a session cannot be written, so the event of the session
// stays, or the commit whose marker alone names the session. The answer has what was stored, and says that events wait, until the
// file can be written.
// model: Drain.AnAnswerSaysWhatItLacks (UnwrittenPaused, NamedByAnother)
#[test]
fn a_reader_says_when_a_state_could_not_be_written() {
    for (document, is_named) in DOCUMENTS.iter().flat_map(|of| [(of, false), (of, true)]) {
        let (fixture, commit, stays) = if is_named {
            let fixture = Fixture::with_store("sha1");
            let commit = fixture.commit(11, &["x"]);
            let text = fixture.told(CODEX, &commit);
            fixture.place(&of_codex(CODEX_ID), text);
            let marker = [("codex", Some(CODEX_ID))];
            fixture.queue(1, made(&fixture.code, 11, &commit, &marker));
            (fixture, commit, name(1))
        } else {
            let (fixture, commit) = queued();
            (fixture, commit, name(2))
        };
        for _ in 0..2 {
            let mut machine = Disturbed::new(&fixture.code);
            machine.unwritten = Some("/state/sessions/");
            let ran = read_with(document, &mut machine);
            assert_eq!((ran.status, ran.err.as_str()), (0, NOT_READ));
            assert!(is_not_read(&ran));
            assert!(ran.out.contains(CODEX_ID), "{}", ran.out);
            assert_eq!(fixture.queued(), [stays.as_str()]);
        }
        let ran = fixture.run(document);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert!(!is_not_read(&ran));
        assert_eq!(fixture.queued(), [""; 0]);
        assert_eq!(fixture.links(&commit).len(), 1);
    }
}

// REQ-CAPTURE-009, REQ-QUERY-006: a drain that cannot come to its end. The answer is what the store has, it says so once on
// standard error and in the document, and the exit status is that of the answer.
// model: Drain.AnAnswerSaysWhatItLacks
#[test]
fn a_reader_says_when_the_queue_could_not_be_read() {
    let busy: fn(&Fixture, &mut Disturbed) = |_, machine| machine.busy = usize::MAX;
    let setting: fn(&Fixture, &mut Disturbed) =
        |fixture, _| fixture.configure("register.maxTranscriptBytes", "many");
    let git: fn(&Fixture, &mut Disturbed) = |_, machine| machine.refuses = Some("Code: git config");
    for (what, trouble, logged) in [
        ("busy", busy, None),
        ("setting", setting, Some("drain-capture config")),
        ("git", git, Some("drain-capture killed signal=9")),
    ] {
        // The store has a session, and the events of another one and of the commit wait.
        let (fixture, _) = queued();
        fixture.drain();
        let text = fixture.told(super::CLAUDE, &fixture.commit(12, &["y"]));
        let transcript = fixture.place("p/s.jsonl", text);
        fixture.queue(
            3,
            spoke(
                &fixture.code,
                BEGIN,
                register_core::event::Phase::End,
                &claude(CLAUDE_ID),
                &transcript,
            ),
        );
        let waiting = fixture.queued();
        let run = |arguments: &[&str]| {
            let mut machine = Disturbed::new(&fixture.code);
            trouble(&fixture, &mut machine);
            read_with(arguments, &mut machine)
        };
        for document in DOCUMENTS {
            let ran = run(document);
            assert_eq!((ran.status, ran.err.as_str()), (0, NOT_READ), "{what}");
            assert!(is_not_read(&ran), "{what}");
            assert!(!ran.out.contains(CLAUDE_ID), "{what} {}", ran.out);
        }
        // It has a line and no key.
        let there = format!("codex:{CODEX_ID}");
        let ran = run(&["transcript", &there, "--json"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, NOT_READ), "{what}");
        assert!(!ran.out.contains("queueNotRead"));
        // What is asked for can be what waits.
        let ran = run(&["transcript", &format!("claude-code:{CLAUDE_ID}")]);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{what}");
        assert_eq!(ran.err.lines().count(), 2);
        assert!(ran.err.starts_with(NOT_READ), "{what} {}", ran.err);

        assert_eq!(fixture.queued(), waiting);
        let mut lines = fixture.logged();
        lines.dedup();
        assert_eq!(lines, logged.into_iter().collect::<Vec<_>>(), "{what}");
    }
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

// REQ-INST-005, REQ-CAPTURE-009, ARCHITECTURE section 7.5: a closed pipe ends the writing quietly, also when there was
// something to say about the queue.
#[test]
fn a_reader_that_has_gone_is_told_nothing_of_the_queue() {
    let (fixture, _) = queued();
    let texts: [&[&str]; 3] = [&["show", "HEAD"], &["log"], &["sessions"]];
    for arguments in DOCUMENTS.iter().chain(&texts) {
        let mut machine = Disturbed::new(&fixture.code);
        (machine.drains, machine.busy) = (true, usize::MAX);
        let words: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        let start = Start {
            called: "gitregister".as_ref(),
            arguments: &words,
            is_terminal: false,
        };
        let mut err = Vec::new();
        let status = run(&start, |_| Ok(&mut machine), &mut Gone, &mut err);
        let err = String::from_utf8(err).unwrap();
        assert_eq!((status, err.as_str()), (0, ""), "{arguments:?}");
    }
}

// REQ-CAPTURE-009: another process has the lock, and gives it back in time.
#[test]
fn a_reader_waits_for_a_drain_that_is_at_work() {
    let (fixture, commit) = queued();
    let lock = format!("{}/lock", fixture.register());
    let mut holder = real(&fixture.code);
    assert_eq!(holder.try_lock(&lock), Ok(Locked::Held));
    let code = fixture.code.clone();
    let reader = std::thread::spawn(move || run_on(&["show", "HEAD", "--json"], real(&code)));
    std::thread::sleep(std::time::Duration::from_millis(200));
    holder.unlock(&lock).unwrap();
    let ran = reader.join().unwrap();
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(links_in(&ran.json()).len(), 1);
    assert_eq!(fixture.links(&commit).len(), 1);
}

// REQ-QUERY-006, FORMATS section 3.0: the ledger is of a newer format. The command says itself that it cannot read it.
#[test]
fn a_reader_of_a_newer_ledger_leaves_the_queue() {
    let (fixture, _) = queued();
    let newer = plant::file("format", b"gitregister-ledger 2\n");
    let planted = plant::commit(&fixture.store(), &[newer]);
    plant::point(&fixture.store(), LEDGER_REF, planted.as_str());
    let before = fixture.queued();
    let ran = fixture.run(&["show", "HEAD"]);
    assert_eq!(ran.status, 2, "{}", ran.err);
    assert!(ran.err.starts_with(NOT_READ), "{}", ran.err);
    assert_eq!(ran.err.lines().count(), 2, "{}", ran.err);
    assert_eq!(fixture.queued(), before);
    assert_eq!(fixture.logged(), ["drain-queue newer"]);
}

// REQ-INST-005: a place without a repository, or without a register, has no queue, and one message says so.
#[test]
fn a_reader_without_a_queue_says_nothing_of_it() {
    let nowhere = crate::TempDir::new();
    let ran = run_on(&["show", "HEAD"], real(nowhere.path()));
    assert_eq!((ran.status, ran.err.lines().count()), (2, 1), "{}", ran.err);
    let fixture = Fixture::new("sha1");
    let before = fixture.everything();
    for document in DOCUMENTS {
        let ran = fixture.run(document);
        assert_eq!((ran.status, ran.err.lines().count()), (2, 1), "{}", ran.err);
        assert!(!ran.err.contains("events") && !ran.out.contains("queueNotRead"));
    }
    assert_eq!(fixture.everything(), before);
}

// REQ-QUERY-006, REQ-CAPTURE-008: the drain comes to its end, but Git failed in the write of an event, which is tried again.
// model: Drain.AnAnswerSaysWhatItLacks
#[test]
fn a_reader_says_when_an_event_failed() {
    for document in DOCUMENTS {
        let (fixture, commit) = queued();
        let mut machine = Disturbed::new(&fixture.code);
        machine.refuses = Some("fast-import");
        let ran = read_with(document, &mut machine);
        assert_eq!(
            (ran.status, ran.err.as_str()),
            (0, NOT_READ),
            "{document:?}"
        );
        assert!(is_not_read(&ran));
        assert_eq!(fixture.queued(), [name(1), name(2)]);
        let ran = fixture.run(document);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{document:?}");
        assert!(!is_not_read(&ran));
        assert_eq!(fixture.links(&commit).len(), 1);
    }
}
