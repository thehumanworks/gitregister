//! A drain that cannot work ends without a word, and none says anything private (REQ-CAPTURE-008, REQ-NFR-006).

use std::fs;
use std::os::unix::fs::symlink;
use std::process::Command;

use register_core::event::Phase;

use super::{CLAUDE, CLAUDE_ID, all_states, another_prompt, claude, name, said};
use crate::binary::{path, shell};
use crate::disturbed::Disturbed;
use crate::scope::with;
use crate::{Fixture, TempDir, everything, git, run_on};

// REQ-CAPTURE-008
#[test]
fn without_a_store_or_a_queue_nothing_happens() {
    let nowhere = TempDir::new();
    let output = shell(
        "\"$1\" drain; echo $?",
        nowhere.path().to_str().unwrap(),
        &path(),
    );
    assert_eq!(
        (output.stdout.as_slice(), output.stderr.len()),
        (&b"0\n"[..], 0)
    );
    let output = shell(
        "\"$1\" -C none drain; echo $?",
        nowhere.path().to_str().unwrap(),
        &path(),
    );
    assert_eq!(
        (output.stdout.as_slice(), output.stderr.len()),
        (&b"0\n"[..], 0)
    );

    let without_store = Fixture::new("sha1");
    let without_queue = Fixture::with_store("sha1");
    let linked = Fixture::with_store("sha1");
    let away = linked.dir.at("away");
    fs::rename(linked.register(), &away).unwrap();
    symlink(&away, linked.register()).unwrap();
    for fixture in [without_store, without_queue, linked] {
        let before = everything(fixture.dir.path().to_str().unwrap());
        fixture.drain();
        assert_eq!(everything(fixture.dir.path().to_str().unwrap()), before);
    }
}

// REQ-CAPTURE-008: a queue that cannot be read is a line in the log.
#[test]
fn a_queue_that_cannot_be_listed_is_logged() {
    let fixture = Fixture::with_store("sha1");
    let events = format!("{}/events", fixture.register());
    fs::write(&events, "no directory").unwrap();
    fixture.drain();
    let logged = fixture.logged();
    assert!(
        logged.len() == 1 && logged[0].starts_with("drain-queue io os="),
        "{logged:?}"
    );
}

// REQ-CAPTURE-008: a configuration that is of no use stops captures, and the events wait until it is right.
#[test]
fn a_configuration_of_no_use_is_logged() {
    let fixture = Fixture::with_store("sha1");
    fixture.configure("register.maxTranscriptBytes", "many");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    fixture.drain();
    assert_eq!(fixture.logged(), ["drain-capture config"]);
    assert_eq!(fixture.queued(), [name(1)]);
    git(
        &fixture.code,
        &["config", "register.maxTranscriptBytes", "9999999"],
    );
    fixture.drain();
    assert_eq!(fixture.stored(&session), [CLAUDE]);
}

// REQ-CAPTURE-008: files that are not what they should be.
#[test]
fn damaged_files_are_made_again_and_newer_ones_are_left() {
    let session = claude(CLAUDE_ID);
    let [captured, facts, state] = all_states(&session);
    let newer = |kind: &str| {
        let v = if kind == "tried" { 3 } else { 2 };
        format!("{{\"t\":\"{kind}\",\"v\":{v}}}")
    };
    for (file, content, is_captured, stays) in [
        (state.as_str(), "x".to_string(), true, false),
        (&captured, "x".to_string(), true, false),
        (&facts, "x".to_string(), true, false),
        ("tried", "x".to_string(), true, false),
        ("tried", newer("tried"), true, true),
        (&facts, newer("facts"), true, true),
        (&captured, newer("captured"), true, true),
        // What a newer version knows of a session is not lost, so its events wait for that version.
        (&state, newer("session-state"), false, true),
    ] {
        let fixture = Fixture::with_store("sha1");
        let path = format!("{}/state/{file}", fixture.register());
        crate::write(&path, content.as_bytes());
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.stop(1, &session, &transcript);
        // Its transcript is missing, so `tried` is looked at.
        fixture.stop(2, &claude("gone"), &fixture.of_agent("p/gone"));
        fixture.drain();
        assert_eq!(
            fixture.stored(&session).len(),
            usize::from(is_captured),
            "{file}"
        );
        let now = fs::read_to_string(&path).unwrap();
        assert_eq!(now == content, stays, "{file}: {now}");
        let left = if is_captured {
            vec![name(2)]
        } else {
            vec![name(1), name(2)]
        };
        assert_eq!(fixture.queued(), left, "{file}");
    }
}

// REQ-CAPTURE-008: what is no event is set aside with its name.
#[test]
fn a_damaged_event_is_set_aside() {
    let fixture = Fixture::with_store("sha1");
    fixture.queue_bytes(&name(1), b"x");
    fixture.queue_bytes("other", b"x");
    fixture.queue_bytes(&name(2), &vec![b' '; 70_000]);
    let newer = b"{\"t\":\"session\",\"v\":3}";
    fixture.queue_bytes(&name(3), newer);
    fixture.drain();
    assert_eq!(
        fixture.names("events/failed"),
        [name(1), name(2), "other".to_string()]
    );
    assert_eq!(fixture.queued(), [name(3)]);
    assert_eq!(fixture.logged(), ["drain-queue damaged events=3"]);
}

const PLACE: &str = "GITREGISTER_TEST_PANIC";

/// Not a test of its own: the body of a process that panics while it reads a transcript.
#[test]
fn child() {
    let Ok(place) = std::env::var(PLACE) else {
        return;
    };
    register_cli::end_quietly();
    let mut machine = Disturbed::new(place);
    machine.drains = true;
    machine.after_read = Some(Box::new(|path| {
        assert!(!path.ends_with("s.jsonl"), "PLANTED {path}");
    }));
    run_on(&["drain"], &mut machine);
}

// REQ-CAPTURE-008, REQ-NFR-006: a mistake in the program is no trouble for whoever started it. The log says that there was
// one and nothing of it, and the event waits.
#[test]
fn a_panic_is_a_line_in_the_log() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    let ran = Command::new(std::env::current_exe().unwrap())
        .envs([crate::support::ceiling()])
        .args(["--exact", "drain::quiet::child", "--nocapture"])
        .env(PLACE, &fixture.code)
        .output()
        .unwrap();
    assert_eq!(ran.status.code(), Some(0));
    let out = String::from_utf8(ran.stdout).unwrap();
    // The process ended inside the test.
    assert!(!out.contains("PLANTED") && !out.contains("test result"));
    assert_eq!(String::from_utf8(ran.stderr).unwrap(), "");
    assert_eq!(fixture.logged(), ["drain panic"]);
    assert_eq!(fixture.queued(), [name(1)]);
    fixture.drain();
    assert_eq!(fixture.stored(&session), [CLAUDE]);
}

// REQ-NFR-006, REQ-PRIV-004: nothing of a transcript, of its path or of the environment is anywhere but where the format
// puts it.
#[test]
fn nothing_private_is_left_beside_the_store() {
    const PLANTED: [&str; 4] = ["Xprompt7", "Xpath7", "Xvariable7", "Xliteral7"];
    let fixture = Fixture::with_store("sha1");
    fixture.configure("register.redact.env", "PLANTED");
    fixture.configure("register.redact.literal", "Xliteral7");
    let text = [CLAUDE, &another_prompt("Xprompt7 Xvariable7 Xliteral7")].concat();
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/Xpath7/s.jsonl", &text);
    let gone = fixture.of_agent("p/Xpath7/gone.jsonl");
    let other = fixture.place("p/Xpath7/other.jsonl", &text);
    let damaged = fixture.place("p/Xpath7/damaged.jsonl", "Xprompt7\n");

    fixture.stop(1, &claude("gone"), &gone);
    fixture.stop(2, &claude("other"), &other);
    fixture.stop(3, &claude("damaged"), &damaged);
    fixture.stop(4, &session, &transcript);
    fixture.queue(5, said(Phase::End, &session, &transcript));
    fixture.queue_bytes("Xpath7", b"Xprompt7");
    for _ in 0..3 {
        let machine = with(&fixture.code, &[("PLANTED", "Xvariable7")]);
        assert_eq!(run_on(&["drain"], machine).status, 0);
    }
    assert_eq!(fixture.log().lines().count(), 6, "{}", fixture.log());
    assert!(!fixture.log().contains('/'));
    let stored = fixture.stored(&session).concat();
    assert!(stored.contains("Xprompt7"));
    assert!(!stored.contains("Xvariable7") && !stored.contains("Xliteral7"));

    let allowed = ["/events/failed/", "/state/captured/", "/state/sessions/"];
    for (file, content) in everything(&format!("{}/.git", fixture.code)) {
        let file = file.to_string_lossy().into_owned();
        let content = String::from_utf8_lossy(&content);
        if file.ends_with("/.git/config") {
            continue;
        }
        for planted in PLANTED {
            let is_place = planted == "Xpath7" && allowed.iter().any(|one| file.contains(one));
            // What somebody put into the queue is set aside as it is.
            let is_theirs = file.ends_with("/events/failed/Xpath7");
            assert!(
                is_place || is_theirs || !content.contains(planted),
                "{planted} in {file}"
            );
        }
    }
    let mut machine = Disturbed::new(&fixture.code);
    fixture.drain_with(&mut machine);
}
