//! The hook that the agents call.

use std::fs;
use std::process::Command;

use super::{PROGRAM, SESSION, Wired, assert_silent, call, input, timeless};
use crate::TempDir;

const THREAD: &str = "019b4e6a-1f2d-7c3e-8a4b-5d6e7f809a1b";

/// The `session` event without its time.
fn session(provider: &str, phase: &str, cwd: &str) -> String {
    let (native, transcript) = match provider {
        "codex" => (
            THREAD,
            format!(
                "/invented/codex/sessions/2026/12/23/rollout-2026-12-23T10-00-00-{THREAD}.jsonl"
            ),
        ),
        _ => (
            SESSION,
            format!("/invented/claude/projects/-invented-code/{SESSION}.jsonl"),
        ),
    };
    format!(
        "{{\"cwd\":\"{cwd}\",\"native\":\"{native}\",\"phase\":\"{phase}\",\"provider\":\"{provider}\",\"t\":\"session\",\"transcript\":\"{transcript}\",\"v\":1}}"
    )
}

// REQ-CAPTURE-001, REQ-CAPTURE-002, REQ-CAPTURE-009: each event of each agent, from anywhere in the repository and
// wherever the hook itself runs. The transcripts that the inputs name are not there, so nothing opened one.
#[test]
fn each_event_of_an_agent_is_recorded() {
    let wired = Wired::new("sha1");
    let sub = format!("{}/sub", wired.code());
    let outside = TempDir::new();
    let outside = outside.path().to_str().unwrap();
    for provider in ["claude-code", "codex"] {
        for (name, phase) in [
            ("session-start", "start"),
            ("stop", "stop"),
            ("subagent-stop", "stop"),
            ("session-end", "end"),
        ] {
            for (hook, cwd) in [(outside, wired.code()), (wired.code(), &sub)] {
                let input = input(&format!("{provider}-{name}.json"), cwd);
                call(hook, &["agent", provider], &[], &input);
                let events = wired.take();
                assert_eq!(timeless(&events), [session(provider, phase, cwd)], "{name}");
            }
        }
    }
    assert_eq!(wired.log(), [""; 0]);
    wired.assert_nowhere("PLANTED");
    wired.assert_nowhere(SESSION);
}

// REQ-CAPTURE-008, REQ-NFR-006: what is noted is that something was wrong, and nothing of it.
#[test]
fn a_damaged_input_writes_no_event() {
    let wired = Wired::new("sha1");
    let is_noted = |name: &str, input: &[u8], is_noted: bool| {
        call(wired.code(), &["agent", "claude-code"], &[], input);
        assert_eq!(wired.events(), [], "{name}");
        let expected: &[&str] = if is_noted { &["hook-agent input"] } else { &[] };
        assert_eq!(wired.log(), expected, "{name}");
        wired.assert_nowhere("PLANTED");
        let _ = fs::remove_file(wired.at("log"));
    };
    let fixtures = [
        ("transcript-missing", false),
        ("transcript-null", false),
        ("event-missing", false),
        ("event-null", false),
        ("event-other", false),
        ("transcript-relative", true),
        ("transcript-number", true),
        ("session-missing", true),
        ("session-invalid", true),
        ("session-empty", true),
        ("cwd-missing", true),
        ("cwd-relative", true),
        ("cwd-null", true),
        ("no-object", true),
        ("no-json", true),
        ("two-objects", true),
        ("empty", true),
    ];
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hooks/damaged");
    assert_eq!(fs::read_dir(dir).unwrap().count(), fixtures.len());
    for (name, noted) in fixtures {
        let input = input(&format!("damaged/{name}.json"), wired.code());
        is_noted(name, &input, noted);
    }
    let whole = String::from_utf8(input("claude-code-stop.json", wired.code())).unwrap();
    let not_utf8 = [whole.as_bytes(), b"\xff"].concat();
    is_noted("not UTF-8", &not_utf8, true);
    let nul = whole.replace("/invented/", "/invented\\u0000PLANTED/");
    is_noted("a zero byte in a path", nul.as_bytes(), true);
    let deep = format!("{{\"PLANTED\":{}", "[".repeat(200_000));
    is_noted("deep", deep.as_bytes(), true);
}

// REQ-CAPTURE-008, REQ-NFR-008: one mebibyte and not a byte more. The agent can write all of it.
#[test]
fn an_input_over_its_limit_is_not_used() {
    let wired = Wired::new("sha1");
    let whole = String::from_utf8(input("claude-code-stop.json", wired.code())).unwrap();
    let whole = whole.trim_end();
    for (bytes, is_used) in [(1 << 20, true), ((1 << 20) + 1, false), (9 << 20, false)] {
        let input = format!("{whole}{}", " ".repeat(bytes - whole.len()));
        // The status and the streams are compared, and also that all of it could be written.
        let mut command = Command::new("/bin/sh");
        command.envs([crate::support::ceiling()]);
        let script = "trap '' PIPE; { cat || echo broken >&2; } | \"$1\" hook agent claude-code";
        command.args(["-c", script, "sh", PROGRAM]);
        command.current_dir(wired.code());
        assert_silent(command, input.as_bytes());
        assert_eq!(wired.take().len(), usize::from(is_used), "{bytes}");
        let expected: &[&str] = if is_used { &[] } else { &["hook-agent input"] };
        assert_eq!(wired.log(), expected, "{bytes}");
        let _ = fs::remove_file(wired.at("log"));
    }
}

// REQ-CAPTURE-001, REQ-CAPTURE-008: the agents' hooks are the user's, so they fire everywhere.
#[test]
fn a_session_elsewhere_is_nobodys_business() {
    let wired = Wired::new("sha1");
    let other = crate::Fixture::new("sha1");
    let nowhere = TempDir::new();
    let nowhere = nowhere.path().to_str().unwrap();
    let before = crate::everything(&other.code);
    for cwd in [nowhere, "/no/such/directory", &other.code] {
        let input = input("claude-code-stop.json", cwd);
        // The hook itself runs where there is a register.
        call(wired.code(), &["agent", "claude-code"], &[], &input);
    }
    // An agent that this version does not know, and none.
    let stop = input("claude-code-stop.json", wired.code());
    for provider in ["PLANTED", "Claude-Code", "", "claude"] {
        call(wired.code(), &["agent", provider], &[], &stop);
    }
    assert_eq!(wired.events(), []);
    assert_eq!(wired.log(), [""; 0]);
    call(wired.code(), &["agent"], &[], &stop);
    assert_eq!(wired.events(), []);
    assert_eq!(wired.log(), ["hook-agent input"]);
    assert_eq!(crate::everything(&other.code), before);
    assert_eq!(fs::read_dir(nowhere).unwrap().count(), 0);
}

// REQ-CAPTURE-004, REQ-CAPTURE-009: Pi identifies the session even when the hook runs outside the project.
#[test]
fn pi_events_only_name_a_persistent_session() {
    let wired = Wired::new("sha1");
    let hook = TempDir::new();
    let cwd = wired.code();
    let path = "/home/me/.pi/agent/sessions/--code--/2026-01-02T01-02-03-000Z_id.jsonl";
    for (event, phase) in [
        ("SessionStart", "start"),
        ("Stop", "stop"),
        ("SessionEnd", "end"),
    ] {
        let input = format!(
            r#"{{"hook_event_name":"{event}","session_id":"id","transcript_path":"{path}","cwd":"{cwd}"}}"#
        );
        let report = |data: &str| {
            call(
                hook.path().to_str().unwrap(),
                &["agent", "pi"],
                &[],
                data.as_bytes(),
            );
            timeless(&wired.take())
        };
        let expected = format!(
            r#"{{"cwd":"{cwd}","native":"id","phase":"{phase}","provider":"pi","t":"session","transcript":"{path}","v":1}}"#
        );
        assert_eq!(report(&input), [expected]);
        assert!(report(&input.replace(&format!(r#""{path}""#), "null")).is_empty());
    }
    assert!(wired.log().is_empty());
}

// REQ-CAPTURE-009. SubagentStop remains a Stop for the main session. It can also end a known child.
#[test]
fn a_known_child_ends_without_losing_the_parent_event() {
    use register_core::event::{Body, Phase};
    use register_core::ids::SessionKey;

    let wired = Wired::new("sha1");
    let cwd = wired.code();
    for (provider, native) in [
        ("claude-code", format!("{SESSION}.a1b2c3")),
        ("codex", "019b4e6a-0000-7000-8000-000000000000".to_string()),
    ] {
        let child = SessionKey::new(&format!("{provider}:{native}")).unwrap();
        let path = wired.at(&format!("state/sessions/{}", child.id().as_str()));
        fs::create_dir_all(wired.at("state/sessions")).unwrap();
        fs::write(&path, b"the hook reads no contents").unwrap();
        let bytes = input(&format!("{provider}-subagent-stop.json"), cwd);
        call(cwd, &["agent", provider], &[], &bytes);
        let events = wired.take();
        assert_eq!(events.len(), 2);
        assert_eq!(timeless(&events)[0], session(provider, "stop", cwd));
        let Body::Session(last) = events[1].body() else {
            panic!("wrong event")
        };
        assert_eq!(last.phase, Phase::ChildEnd);
        assert_eq!(last.session, child);
        let text = String::from_utf8(bytes).unwrap();
        let wrong = text.replace("agent_transcript_path", "irrelevant");
        call(cwd, &["agent", provider], &[], wrong.as_bytes());
        assert_eq!(timeless(&wired.take()), [session(provider, "stop", cwd)]);
    }
}
