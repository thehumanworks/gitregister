//! Transcripts that are not captured: now, or at all.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use register_core::event::{Body, Pairs, Rewrite};
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::record::{Rewrite as How, Scope};
use register_kernel::names::session_ref;

use super::{
    CLAUDE, CLAUDE_ID, CODEX, CODEX_ID, NOW, absolute, another_prompt, claude, codex, name,
};
use crate::binary::{path, shell};
use crate::disturbed::Disturbed;
use crate::run_on;
use crate::scope::{claude_session, with};
use crate::{Fixture, Footprint, git, plant};

// REQ-CAPTURE-008: a transcript that is not there is looked for three times.
#[test]
fn an_event_without_a_transcript_is_tried_three_times() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.of_agent("p/late.jsonl");
    let tried = || {
        let path = format!("{}/state/tried", fixture.register());
        fs::read_to_string(path).unwrap_or_default()
    };
    let count = |count: u64| format!("\"{}\":{count}", name(1));
    let line = |tries| {
        let id = session.id();
        format!(
            "drain-capture missing events=1 tries={tries} session={}",
            id.as_str()
        )
    };

    // It comes in time.
    fixture.stop(1, &session, &transcript);
    for number in 1..=2 {
        fixture.drain();
        assert!(tried().contains(&count(number)), "{}", tried());
        assert_eq!(fixture.queued(), [name(1)]);
    }
    fixture.place("p/late.jsonl", CLAUDE);
    fixture.drain();
    assert_eq!(fixture.stored(&session), [CLAUDE]);
    assert!(!tried().contains(&name(1)), "{}", tried());
    assert_eq!(fixture.queued(), [""; 0]);

    // It does not.
    fs::remove_file(&transcript).unwrap();
    fixture.stop(1, &session, &transcript);
    for _ in 0..3 {
        fixture.drain();
    }
    assert_eq!(fixture.queued(), [""; 0]);
    assert_eq!(fixture.names("events/failed"), [name(1)]);
    assert!(!tried().contains(&name(1)), "{}", tried());
    assert_eq!(fixture.logged(), [1, 2, 1, 2, 3].map(line));
}

// REQ-CAPTURE-008: what no other try can change ends the event, and the log has a word for it.
#[test]
fn a_transcript_that_is_refused_is_not_tried_again() {
    let small = |fixture: &Fixture| fixture.configure("register.maxTranscriptBytes", "1000");
    for (text, prepare, expected) in [
        (CLAUDE.to_string(), Some(small), "too-large"),
        (
            CLAUDE.replace("0c1d2e3f4a5b", "000000000000"),
            None,
            "other-session",
        ),
        ("no transcript\n".to_string(), None, "other-session"),
        (CODEX.to_string(), None, "other-session"),
        (String::new(), None, "other-session"),
    ] {
        let fixture = Fixture::with_store("sha1");
        if let Some(prepare) = prepare {
            prepare(&fixture);
        }
        let session = claude(CLAUDE_ID);
        let transcript = fixture.place("p/s.jsonl", text);
        fixture.stop(1, &session, &transcript);
        fixture.drain();
        let line = format!("drain-capture {expected} session={}", session.id().as_str());
        assert_eq!(fixture.logged(), [line]);
        assert_eq!(fixture.refs(), "");
        assert_eq!(
            (fixture.queued().len(), fixture.names("events/failed").len()),
            (0, 0)
        );
    }
}

// REQ-PRIV-004, REQ-CAPTURE-009: a paused drain only remembers what the sessions said, and the events wait.
#[test]
fn while_capture_is_paused_events_wait() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    let paused = format!("{}/state/paused", fixture.register());
    crate::write(&paused, b"");
    fixture.stop(1, &session, &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert_eq!(machine.reads_of(&transcript), 0);
    assert_eq!((fixture.refs(), fixture.log()), Default::default());
    assert_eq!(fixture.queued(), [name(1)]);

    fs::remove_file(&paused).unwrap();
    fixture.drain();
    assert_eq!(fixture.stored(&session), [CLAUDE]);
    assert_eq!(fixture.queued(), [""; 0]);
}

/// Makes the tree of a session in the store one of a later format.
fn make_newer(fixture: &Fixture, session: &SessionKey) {
    let name = session_ref(session.id().as_str()).unwrap();
    let stream = format!(
        "commit {name}\ncommitter x <x@localhost> 1 +0000\ndata 0\nfrom {name}^0\nM 100644 inline format\ndata 22\ngitregister-session 2\n\n"
    );
    crate::write(&fixture.dir.at("stream"), stream.as_bytes());
    let script = format!("git fast-import --quiet < '{}'", fixture.dir.at("stream"));
    let output = shell(&script, &fixture.store(), &path());
    assert!(output.status.success(), "{output:?}");
}

// REQ-CAPTURE-008: a session that a newer version of the program wrote is not captured by this one. That is no failure of
// Git: another try cannot help, so its event is done at once, and the others are not held up.
#[test]
fn a_session_of_a_newer_version_is_left_alone() {
    let fixture = Fixture::with_store("sha1");
    let (session, other) = (claude(CLAUDE_ID), codex(CODEX_ID));
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    fixture.drain();
    make_newer(&fixture, &session);
    let name = session_ref(session.id().as_str()).unwrap();
    let before = git(fixture.store(), &["rev-parse", &name]);

    fixture.place("p/s.jsonl", [CLAUDE, &another_prompt("More.")].concat());
    fixture.stop(2, &session, &transcript);
    fixture.stop(3, &other, &fixture.place("c/s.jsonl", CODEX));
    fixture.drain();
    assert_eq!(fixture.queued(), [""; 0]);
    assert_eq!(fixture.names("events/failed"), [""; 0]);
    let line = format!("drain-capture newer session={}", session.id().as_str());
    assert_eq!(fixture.logged(), [line]);
    assert_eq!(git(fixture.store(), &["rev-parse", &name]), before);
    assert_eq!(fixture.stored(&other), [CODEX]);
}

// REQ-PRIV-004: a session that touched an excluded file is not captured, and nothing says so but its absence.
#[test]
fn an_excluded_session_is_not_captured() {
    let fixture = Fixture::with_store("sha1");
    fixture.configure("register.exclude", "secrets/*");
    let session = claude(CLAUDE_ID);
    let text = claude_session(&fixture.code, &["secrets/key"]);
    let transcript = fixture.place("p/s.jsonl", text);
    fixture.stop(1, &session, &transcript);
    fixture.drain();
    assert_eq!((fixture.refs(), fixture.log()), Default::default());
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-CAPTURE-001, REQ-PRIV-004, DECISIONS D37: the scope is the one that `import` gives.
#[test]
fn the_scope_is_decided_as_import_decides_it() {
    let fixture = Fixture::with_store("sha1");
    let (home, scratch) = (fixture.dir.at("home"), fixture.dir.at("scratch"));
    fs::create_dir_all(&scratch).unwrap();
    let plan = format!("{home}/.claude/plans/p.md");
    let note = format!("{scratch}/x");
    let elsewhere = fixture.dir.at("elsewhere/x");
    for (number, (files, expected)) in [
        (vec!["a", &plan, &note], Scope::Repo),
        (vec!["a", &elsewhere], Scope::Mixed),
    ]
    .into_iter()
    .enumerate()
    {
        let id = CLAUDE_ID.replace("0c1d2e3f4a5b", &format!("{number:012}"));
        let text = claude_session(&fixture.code, &files);
        let transcript = fixture.place("p/s.jsonl", text.replace(CLAUDE_ID, &id));
        fixture.stop(1, &claude(&id), &transcript);
        let machine = with(&fixture.code, &[("HOME", &home), ("TMPDIR", &scratch)]);
        assert_eq!(run_on(&["drain"], machine).status, 0);
        assert_eq!(fixture.stated(&claude(&id)).0, expected, "{files:?}");
    }
}

// REQ-CAPTURE-005: after `purge` nothing brings a session back.
#[test]
fn a_purged_session_is_not_captured_again() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.purge(&session);
    let refs = fixture.refs();
    fixture.stop(1, &session, &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert_eq!(machine.reads_of(&transcript), 0);
    assert_eq!((fixture.refs(), fixture.log()), (refs, String::new()));
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-CAPTURE-009: the events of rewrites stay as they are until a drain can copy links, beside sessions and alone.
#[test]
fn events_of_rewrites_are_left_alone() {
    let fixture = Fixture::with_store("sha1");
    let at = Time::new(NOW).unwrap();
    let id = |digit: &str| CommitId::new(&digit.repeat(40)).unwrap();
    let worktree = absolute(&fixture.code);
    fixture.queue(
        2,
        Body::Rewrite(Rewrite {
            at,
            worktree,
            how: How::Amend,
            pairs: Pairs::new(vec![(id("a"), id("b"))]).unwrap(),
        }),
    );
    let code = Footprint::of(&fixture.code);
    let before = fixture.everything();
    fixture.drain();
    assert_eq!(fixture.everything(), before);

    let session = codex(super::CODEX_ID);
    let transcript = fixture.place("c/s.jsonl", CODEX);
    // More often than an event is tried before it is set aside.
    for number in 3..8 {
        fixture.stop(number, &session, &transcript);
        fixture.drain();
    }
    assert_eq!(fixture.stored(&session), [CODEX]);
    assert_eq!(fixture.log(), "");
    assert_eq!(fixture.names("state"), ["captured", "facts", "sessions"]);
    let events = |files: BTreeMap<PathBuf, Vec<u8>>| {
        let is_event = |path: &PathBuf| path.to_string_lossy().contains("/events/");
        let files = files.into_iter().filter(|(path, _)| is_event(path));
        files.collect::<Vec<_>>()
    };
    assert_eq!(events(fixture.everything()), events(before));
    assert_eq!(Footprint::of(&fixture.code), code);
}

// REQ-NFR-007, FORMATS section 4: also when the transcript did not change since its capture, so that nobody reads it, the
// tree of a newer version is seen, and the answer is the one that a changed transcript gets.
#[test]
fn an_unchanged_session_of_a_newer_version_is_left_alone() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    fixture.drain();
    let (store, name) = (fixture.store(), session_ref(session.id().as_str()).unwrap());
    let paths = git(&store, &["ls-tree", "-r", "--name-only", &name]);
    let files = paths.lines().map(|path| {
        let content = match path {
            "format" => "gitregister-session 2\n".to_string(),
            _ => git(&store, &["cat-file", "blob", &format!("{name}:{path}")]),
        };
        plant::file(path, content.as_bytes())
    });
    let planted = plant::commit(&store, &files.collect::<Vec<_>>());
    plant::point(&store, &name, planted.as_str());
    let before = (fixture.refs(), fixture.states());
    fixture.stop(2, &session, &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
    assert_eq!(machine.reads_of(&transcript), 0);
    let line = format!("drain-capture newer session={}", session.id().as_str());
    assert_eq!(fixture.logged(), [line]);
    assert_eq!((fixture.refs(), fixture.states()), before);
    assert_eq!(fixture.queued(), [""; 0]);
}
