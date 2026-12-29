//! Commits whose marker names a session (DECISIONS D42): where it is looked for, and that the commit waits for it.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use register_core::event::Phase;
use register_core::ids::SessionKey;

use super::commits::{BEGIN, link, made};
use super::parts::{names, next};
use super::waiting::{DAY, at};
use super::{CLAUDE, CLAUDE_ID, CODEX, CODEX_ID, claude, codex, name, spoke};
use crate::Fixture;
use crate::scope::claude_session;

// REQ-LINK-008, DECISIONS D42: the session was started in another directory, or on an earlier day, and says nothing to this
// repository. Its transcript is found all the same.
#[test]
fn a_named_session_is_found_in_any_folder_of_its_agent() {
    let rollout = format!("c/2025/03/07/rollout-2025-03-07T08-00-00-{CODEX_ID}.jsonl");
    let archived = format!("home/.codex/archived_sessions/rollout-x-{CODEX_ID}.jsonl");
    for (place, session, text) in [
        (format!("p/{CLAUDE_ID}.jsonl"), claude(CLAUDE_ID), CLAUDE),
        (rollout, codex(CODEX_ID), CODEX),
        (archived, codex(CODEX_ID), CODEX),
    ] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(60, &["x"]);
        let text = fixture.told(text, &commit);
        fixture.place(&place, &text);
        // One of another project or day that cannot be read is no reason to give up.
        for before in [
            format!("home/.claude/projects/a/{CLAUDE_ID}.jsonl"),
            format!("c/2026/01/01/rollout-2026-01-01T08-00-00-{CODEX_ID}.jsonl"),
        ] {
            let before = fixture.place(&before, "");
            fs::set_permissions(before, fs::Permissions::from_mode(0o000)).unwrap();
        }
        let markers = [(session.provider(), Some(session.native()))];
        fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
        fixture.drain_with(&mut at(&fixture, 100));
        assert_eq!(
            (fixture.queued(), fixture.log()),
            Default::default(),
            "{place}"
        );
        assert_eq!(fixture.stored(&session), [text], "{place}");
        let evidence = format!("env:{}", session.provider());
        let links = fixture.links(&commit);
        let [(linked, kind, tags)] = &links[..] else {
            panic!("{links:?}")
        };
        assert_eq!((linked, kind.as_str()), (&session, "agent"));
        assert!(tags.contains(&evidence), "{tags:?}");
    }
}

// REQ-LINK-008, REQ-QUERY-009, DECISIONS D42: nobody has said anything of the session yet.
#[test]
fn a_commit_waits_for_a_named_session_that_is_nowhere() {
    let session = claude(CLAUDE_ID);
    let place = format!("p/{CLAUDE_ID}.jsonl");
    // It comes, or its transcript is imported, or the day ends without it.
    for comes in ["event", "import", "never"] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(60, &["x"]);
        let markers = [("claude-code", Some(CLAUDE_ID))];
        fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
        fixture.drain_with(&mut at(&fixture, 61));
        assert_eq!(
            (fixture.queued(), fixture.log()),
            (vec![name(1)], String::new())
        );
        assert_eq!(fixture.links_at(&commit, 62), []);
        let status = crate::run_on(&["status"], &mut at(&fixture, 62)).out;
        assert!(
            status.contains("1 commit waiting for a transcript"),
            "{status}"
        );
        // It is not looked for again and again.
        let mut machine = at(&fixture, 63);
        fixture.drain_with(&mut machine);
        assert_eq!((machine.git.len(), machine.locked), (0, 0));

        let text = fixture.told(CLAUDE, &commit);
        let expected = match comes {
            "event" => {
                let transcript = fixture.place(&place, &text);
                let stopped = spoke("/work", BEGIN + 80, Phase::End, &session, &transcript);
                fixture.queue(2, stopped);
                fixture.drain_with(&mut at(&fixture, 81));
                Some(link(session.clone(), "agent", &["env:claude-code"]))
            }
            "import" => {
                let transcript = fixture.place("elsewhere/s.jsonl", &text);
                let ran = fixture.run(&["import", &transcript]);
                assert_eq!(ran.status, 0, "{}", ran.err);
                fixture.drain_with(&mut at(&fixture, 81));
                Some(link(session.clone(), "agent", &["env:claude-code"]))
            }
            _ => {
                fixture.drain_with(&mut at(&fixture, 60 + DAY - 1));
                assert_eq!(fixture.queued(), [name(1)]);
                fixture.drain_with(&mut at(&fixture, 60 + DAY + 1));
                None
            }
        };
        assert_eq!(
            (fixture.queued(), fixture.log()),
            Default::default(),
            "{comes}"
        );
        assert_eq!(fixture.links(&commit), Vec::from_iter(expected), "{comes}");
    }
}

/// The first lines of a transcript, before anything was committed.
fn beginning(text: &str) -> &str {
    let (end, _) = text.match_indices('\n').nth(4).unwrap();
    &text[..=end]
}

// REQ-LINK-008, REQ-CAPTURE-001 (ARCHITECTURE section 5.2, "Decided again"): after `init --no-agents` nobody says that the
// session grew. Each drain asks how its file is and reads it when it is another one, and a commit that it reaches past is
// settled by that drain.
#[test]
fn a_session_without_events_is_followed_by_its_file() {
    let rollout = format!("c/2026/11/03/rollout-2026-11-03T08-00-00-{CODEX_ID}.jsonl");
    for (place, session, text, evidence) in [
        (
            format!("p/{CLAUDE_ID}.jsonl"),
            claude(CLAUDE_ID),
            CLAUDE,
            "env:claude-code",
        ),
        (rollout, codex(CODEX_ID), CODEX, "tool-commit"),
    ] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(11, &["x"]);
        let text = fixture.told(text, &commit);
        // It has begun, and the commit is not in it yet.
        let transcript = fixture.place(&place, beginning(&text));
        let markers = [(session.provider(), Some(session.native()))];
        fixture.queue(1, made(&fixture.code, 11, &commit, &markers));
        fixture.drain_with(&mut at(&fixture, 12));
        assert_eq!(
            (fixture.queued(), fixture.log()),
            (vec![name(1)], String::new())
        );
        assert_eq!(fixture.links_at(&commit, 13).len(), 1);

        // The wait costs a look at the file and nothing else, also for a command that reads the store.
        let before = fixture.everything();
        for seconds in [20, 30] {
            let mut machine = at(&fixture, seconds);
            fixture.drain_with(&mut machine);
            assert_eq!((machine.git.len(), machine.locked), (0, 0));
            assert_eq!(machine.reads_of(&transcript), 0);
            assert!(fixture.everything() == before && fixture.queued() == [name(1)]);
        }

        fixture.place(&place, &text);
        let mut machine = at(&fixture, 1_000);
        fixture.drain_with(&mut machine);
        assert_eq!(machine.reads_of(&transcript), 1);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        assert_eq!(fixture.stored(&session), [text]);
        let links = fixture.links(&commit);
        let tags: Vec<&String> = links.iter().flat_map(|(_, _, tags)| tags).collect();
        assert!(links.iter().all(|(linked, _, _)| *linked == session));
        assert!(tags.iter().any(|tag| *tag == evidence), "{links:?}");
    }
}

// REQ-LINK-008, FORMATS section 5.4: a thread of Codex can go on in another file, and the first one stays as it was.
#[test]
fn a_thread_without_events_is_followed_into_its_next_file() {
    let fixture = Fixture::with_store("sha1");
    let session = codex(CODEX_ID);
    let commit = fixture.commit(11, &["x"]);
    let text = fixture.told(CODEX, &commit);
    let [first, second] = names(CODEX_ID);
    let begun = fixture.place(&format!("c/2026/11/03/{first}"), beginning(&text));
    let markers = [("codex", Some(CODEX_ID))];
    fixture.queue(1, made(&fixture.code, 11, &commit, &markers));
    fixture.drain_with(&mut at(&fixture, 12));
    // It has what the agent did from then on.
    let next = [next(&text), text.replacen(beginning(&text), "", 1)].concat();
    let gone_on = fixture.place(&format!("c/2026/11/04/{second}"), &next);
    assert_eq!(fixture.queued(), [name(1)]);
    let mut machine = at(&fixture, 1_000);
    fixture.drain_with(&mut machine);
    assert_eq!(
        [&begun, &gone_on].map(|file| machine.reads_of(file)),
        [1, 1]
    );
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert_eq!(
        fixture.stored(&session),
        [[beginning(&text), &next].concat()]
    );
}

// REQ-LINK-008, REQ-NFR-004 (ARCHITECTURE section 5.1, step 3, DECISIONS D73): when no `captured` file of this version says
// how a transcript was, it counts as changed, and the commit is settled. A transcript that is gone is no news, nor is one of a
// session whose state says nothing. That commit goes when the day ends.
#[test]
fn a_transcript_that_nothing_compares_is_news() {
    let session = claude(CLAUDE_ID);
    for (what, is_news) in [
        ("no capture", true),
        ("damaged", true),
        ("newer", true),
        ("gone", false),
        ("damaged state", false),
    ] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(60, &["x"]);
        let text = fixture.told(CLAUDE, &commit);
        let place = format!("p/{CLAUDE_ID}.jsonl");
        let transcript = fixture.place(&place, beginning(&text));
        let markers = [("claude-code", Some(CLAUDE_ID))];
        fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
        fixture.drain_with(&mut at(&fixture, 61));
        assert_eq!(fixture.queued(), [name(1)]);
        fixture.place(&place, &text);
        let state = |directory: &str| {
            let id = session.id().as_str();
            format!("{}/state/{directory}/{id}", fixture.register())
        };
        let captured = state("captured");
        match what {
            "no capture" => fs::remove_file(&captured).unwrap(),
            "damaged" => fs::write(&captured, "{").unwrap(),
            "newer" => fs::write(&captured, "{\"t\":\"captured\",\"v\":2}").unwrap(),
            "gone" => fs::remove_file(&transcript).unwrap(),
            _ => fs::write(state("sessions"), "{").unwrap(),
        }
        let mut machine = at(&fixture, 70);
        fixture.drain_with(&mut machine);
        assert_eq!(
            machine.reads_of(&transcript),
            usize::from(is_news),
            "{what}"
        );
        assert_eq!(machine.locked, usize::from(is_news), "{what}");
        assert_eq!(machine.git.is_empty(), !is_news, "{what}");
        assert_eq!(fixture.queued().is_empty(), is_news, "{what}");
        fixture.drain_with(&mut at(&fixture, 60 + DAY + 1));
        assert_eq!(fixture.queued(), [""; 0], "{what}");
    }
}

// REQ-LINK-008, REQ-NFR-004: a session that speaks for itself is not asked, and nothing is known of one whose state cannot
// be read. While the commit waits, such a session costs no round.
#[test]
fn only_a_silent_session_is_asked_for_news() {
    let session = claude(CLAUDE_ID);
    for has_spoken in [true, false] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(60, &["x"]);
        let text = fixture.told(CLAUDE, &commit);
        let place = format!("p/{CLAUDE_ID}.jsonl");
        let transcript = fixture.place(&place, beginning(&text));
        let markers = [("claude-code", Some(CLAUDE_ID))];
        fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
        if has_spoken {
            let stopped = spoke(
                &fixture.code,
                BEGIN + 61,
                Phase::Stop,
                &session,
                &transcript,
            );
            fixture.queue(2, stopped);
        }
        fixture.drain_with(&mut at(&fixture, 62));
        assert_eq!(fixture.queued(), [name(1)]);
        if !has_spoken {
            let id = session.id().as_str();
            let state = format!("{}/state/sessions/{id}", fixture.register());
            fs::remove_file(&state).unwrap();
            fs::create_dir(&state).unwrap();
        }
        fixture.place(&place, &text);
        let mut machine = at(&fixture, 70);
        fixture.drain_with(&mut machine);
        assert_eq!((machine.git.len(), machine.locked), (0, 0), "{has_spoken}");
        assert_eq!(machine.reads_of(&transcript), 0, "{has_spoken}");
        assert_eq!(fixture.queued(), [name(1)], "{has_spoken}");
    }
}

// REQ-PRIV-004, REQ-LINK-008: a link is a record that is shared, so it does not name a session that is excluded.
#[test]
fn an_excluded_session_gets_no_link_from_a_marker() {
    let session = claude(CLAUDE_ID);
    for has_event in [true, false] {
        let fixture = Fixture::with_store("sha1");
        fixture.configure("register.exclude", "secrets/*");
        let commit = fixture.commit(60, &["x"]);
        let text = claude_session(&fixture.code, &["secrets/key"]);
        let transcript = fixture.place(&format!("p/{CLAUDE_ID}.jsonl"), text);
        let markers = [("claude-code", Some(CLAUDE_ID))];
        fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
        if has_event {
            fixture.stop(2, &session, &transcript);
        }
        // Whenever it is decided.
        for seconds in [100, DAY + 100] {
            fixture.drain_with(&mut at(&fixture, seconds));
            assert_eq!(fixture.links(&commit), [], "{has_event}");
        }
        assert_eq!(
            (fixture.queued(), fixture.refs(), fixture.log()),
            Default::default()
        );
    }
}

// REQ-NFR-008: a file with the right name that leads out of the folders is not read, and the log has a line for it.
#[test]
fn a_named_session_outside_the_folders_is_not_read() {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(60, &["x"]);
    let real = fixture.place("elsewhere/s.jsonl", fixture.told(CLAUDE, &commit));
    fixture.place("p/x.jsonl", "");
    let session: SessionKey = claude(CLAUDE_ID);
    let found = fixture.of_agent(&format!("p/{CLAUDE_ID}.jsonl"));
    symlink(&real, &found).unwrap();
    let markers = [("claude-code", Some(CLAUDE_ID))];
    fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
    let mut machine = at(&fixture, 100);
    fixture.drain_with(&mut machine);
    assert!(!machine.opened.contains(&found) && !machine.opened.contains(&real));
    assert_eq!(fixture.queued(), [name(1)]);
    let line = format!("drain-capture outside session={}", session.id().as_str());
    assert_eq!(fixture.logged(), [line.as_str()]);
    // While the commit waits it is no news, and the log does not say it again.
    let mut machine = at(&fixture, 110);
    fixture.drain_with(&mut machine);
    assert_eq!((machine.git.len(), machine.locked), (0, 0));
    assert_eq!(fixture.logged(), [line]);
}

// REQ-CAPTURE-009, REQ-LINK-008, REQ-NFR-004. A shorter file can still be the latest news,
// even though it did not replace the capture. A change of filesystem retains the ordinary marker.
// model: Watching.NoRepeat, Watching.NoLostMarker, Watching.OnlyConsidered
#[test]
fn a_decision_remembers_even_an_empty_file() {
    for with_locks in [true, false] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(11, &["x"]);
        let text = fixture.told(CODEX, &commit);
        let session = codex(CODEX_ID);
        let place = format!("c/2026/11/03/rollout-2026-11-03T08-00-00-{CODEX_ID}.jsonl");
        let transcript = fixture.place(&place, beginning(&text));
        let markers = [("codex", Some(CODEX_ID))];
        fixture.queue(1, made(&fixture.code, 11, &commit, &markers));
        fixture.drain_with(&mut at(&fixture, 12));
        assert_eq!(fixture.queued(), [name(1)]);
        let first = fixture.tried();
        assert!(first.contains(session.id().as_str()), "{first}");
        assert!(!first.contains(CODEX_ID) && !first.contains("rollout"));
        fixture.place(&place, "");
        let mut machine = at(&fixture, 13);
        fixture.drain_with(&mut machine);
        assert_eq!(machine.reads_of(&transcript), 1);
        assert_eq!(fixture.queued(), [name(1)]);
        let empty = fixture.tried();
        assert_ne!(empty, first);
        for second in [14, 15, 16, 17] {
            let mut machine = at(&fixture, second);
            fixture.drain_with(&mut machine);
            assert_eq!(
                (
                    machine.git.len(),
                    machine.locked,
                    machine.reads_of(&transcript)
                ),
                (0, 0, 0)
            );
            assert_eq!(fixture.tried(), empty);
        }
        fixture.place(&place, &text);
        let mut machine = at(&fixture, 100);
        machine.without_locks = !with_locks;
        fixture.drain_with(&mut machine);
        assert_eq!(machine.reads_of(&transcript), 1);
        assert!(fixture.queued().is_empty(), "{with_locks}");
        assert!(!fixture.tried().contains("\"watch\""));
        assert_eq!(fixture.stored(&session), [text]);
    }
}

// REQ-LINK-005, REQ-CAPTURE-009. An earlier marker was the only thing to name
// the session. A later commit has a provider and no id, and nobody runs another hook.
// model: Watching.GrowthIsHeard
#[test]
fn a_silent_session_can_wake_a_commit_that_did_not_name_it() {
    let fixture = Fixture::with_store("sha1");
    let first = fixture.commit(0, &["before"]);
    let commit = fixture.commit(11, &["x"]);
    let text = fixture.told(CODEX, &commit);
    let place = format!("c/2026/11/03/rollout-2026-11-03T08-00-00-{CODEX_ID}.jsonl");
    let transcript = fixture.place(&place, beginning(&text));
    fixture.queue(
        1,
        made(&fixture.code, 0, &first, &[("codex", Some(CODEX_ID))]),
    );
    fixture.drain_with(&mut at(&fixture, 12));
    assert!(fixture.queued().is_empty());
    fixture.queue(2, made(&fixture.code, 11, &commit, &[("codex", None)]));
    fixture.drain_with(&mut at(&fixture, 13));
    assert_eq!(fixture.queued(), [name(2)]);
    let session = codex(CODEX_ID);
    assert!(
        fixture.tried().contains(session.id().as_str()),
        "{}",
        fixture.tried()
    );
    let mut machine = at(&fixture, 14);
    fixture.drain_with(&mut machine);
    assert_eq!(
        (
            machine.git.len(),
            machine.locked,
            machine.reads_of(&transcript)
        ),
        (0, 0, 0)
    );
    fixture.place(&place, &text);
    let mut machine = at(&fixture, 100);
    fixture.drain_with(&mut machine);
    assert_eq!(machine.reads_of(&transcript), 1);
    assert!(fixture.queued().is_empty());
    let links = fixture.links(&commit);
    assert!(
        links
            .iter()
            .any(|(linked, _, tags)| *linked == session
                && tags.iter().any(|tag| tag == "tool-commit")),
        "{links:?}"
    );
}
