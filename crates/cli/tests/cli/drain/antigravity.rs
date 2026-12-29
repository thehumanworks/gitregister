//! Conversations of Antigravity in the queue: which file is read, and what the event says that no line of it says.

use std::fs;
use std::os::unix::fs::symlink;
use std::rc::Rc;

use register_core::drain::SessionState;
use register_core::event::{self, Body, Phase};
use register_core::ids::SessionKey;
use register_core::record::Scope;

use super::commits::{BEGIN, link, made};
use super::turns::{begin_again, interrupted};
use super::{NOW, name, spoke};
use crate::antigravity::{ID, conversation};
use crate::disturbed::Disturbed;
use crate::{Fixture, git, write};

fn session() -> SessionKey {
    SessionKey::new(&format!("antigravity:{ID}")).unwrap()
}

/// A conversation at two hours after `BEGIN`, which ends in `text`.
fn talk(file: &str, text: &str) -> String {
    conversation(file, text).replace("2026-12-01", "2026-11-03")
}

impl Fixture {
    /// The path of a file of the conversation where the program in `folder` keeps it.
    fn of_antigravity(&self, folder: &str, name: &str) -> String {
        let logs = format!("{folder}/brain/{ID}/.system_generated/logs");
        self.dir.at(&format!("home/.gemini/{logs}/{name}"))
    }

    fn drain_all(&self) -> Disturbed {
        let mut machine = Disturbed::new(&self.code);
        self.drain_with(&mut machine);
        assert_eq!(self.queued(), [""; 0]);
        machine
    }

    /// The transcripts of the conversation in the store.
    fn talks(&self) -> Vec<String> {
        self.stored(&session())
    }
}

// REQ-CAPTURE-004, REQ-CAPTURE-006: in the folder of each of the programs, in both object formats. It is what `import` makes.
#[test]
fn a_conversation_is_captured_by_its_event() {
    for (format, folder) in [
        ("sha1", "antigravity-cli"),
        ("sha256", "antigravity"),
        ("sha1", "antigravity-ide"),
    ] {
        let fixture = Fixture::with_store(format);
        let path = fixture.of_antigravity(folder, "transcript.jsonl");
        let file = format!("{}/beds/x", fixture.code);
        write(&path, talk(&file, "Done.").as_bytes());
        fixture.said_here(1, Phase::Start, &session(), &path);
        fixture.stop(2, &session(), &path);
        fixture.drain_all();
        assert_eq!(fixture.log(), "", "{folder}");
        assert_eq!(fixture.talks(), [talk(&file, "Done.")], "{folder}");
        assert_eq!(fixture.stated(&session()), (Scope::Repo, None));
        let again = fixture.run(&["import", &path]);
        assert!(again.out.starts_with("unchanged "), "{}", again.out);
        // Nothing changed, so nothing is read.
        fixture.stop(3, &session(), &path);
        let machine = fixture.drain_all();
        assert!(!machine.opened.contains(&path));
    }
}

// REQ-CAPTURE-004: FORMATS section 5.5, the event names the file that is cut, and the other one is whole.
#[test]
fn the_full_file_beside_the_named_one_is_read() {
    let fixture = Fixture::with_store("sha1");
    let [cut, full] = ["transcript.jsonl", "transcript_full.jsonl"]
        .map(|name| fixture.of_antigravity("antigravity", name));
    write(&cut, talk("x", "Do").as_bytes());
    // One that the program has only begun is no transcript yet.
    write(&full, b"");
    fixture.stop(1, &session(), &cut);
    fixture.drain_all();
    assert_eq!(fixture.talks(), [talk("x", "Do")]);

    let fixture = Fixture::with_store("sha1");
    let [cut, full] = ["transcript.jsonl", "transcript_full.jsonl"]
        .map(|name| fixture.of_antigravity("antigravity", name));
    write(&cut, talk("x", "Do").as_bytes());
    write(&full, talk("x", "Done and more.").as_bytes());
    fixture.stop(1, &session(), &cut);
    let machine = fixture.drain_all();
    assert_eq!(fixture.talks(), [talk("x", "Done and more.")]);
    assert!(!machine.opened.contains(&cut));
    fixture.stop(2, &session(), &cut);
    let machine = fixture.drain_all();
    assert!(!machine.opened.contains(&cut));
    assert_eq!(fixture.log(), "");

    // It is stored whole or not at all, and never cut in its place.
    let fixture = Fixture::with_store("sha1");
    let [cut, full] = ["transcript.jsonl", "transcript_full.jsonl"]
        .map(|name| fixture.of_antigravity("antigravity", name));
    write(&cut, talk("x", "Do").as_bytes());
    write(&full, talk("x", "Done and more.").as_bytes());
    let size = talk("x", "Do").len().to_string();
    fixture.configure("register.maxTranscriptBytes", &size);
    fixture.stop(1, &session(), &cut);
    fixture.drain_all();
    assert_eq!(fixture.talks(), [""; 0]);
    let refused = format!(
        "drain-capture too-large session={}",
        session().id().as_str()
    );
    assert_eq!(fixture.logged(), [refused]);
}

// REQ-NFR-008: FORMATS section 5.5, a link or a directory of that name is not the full file, and nothing of where it leads
// is read.
#[test]
fn a_full_file_that_is_a_link_is_not_followed() {
    for is_link in [true, false] {
        let fixture = Fixture::with_store("sha1");
        let [cut, full, other] = ["transcript.jsonl", "transcript_full.jsonl", "other.jsonl"]
            .map(|name| fixture.of_antigravity("antigravity", name));
        write(&cut, talk("x", "Do").as_bytes());
        write(&other, talk("x", "Not this.").as_bytes());
        if is_link {
            symlink(&other, &full).unwrap();
        } else {
            fs::create_dir(&full).unwrap();
        }
        fixture.stop(1, &session(), &cut);
        let machine = fixture.drain_all();
        assert_eq!(fixture.talks(), [talk("x", "Do")]);
        assert!(!machine.opened.contains(&full) && !machine.opened.contains(&other));
    }
}

// REQ-NFR-008, REQ-CAPTURE-008: the event is set aside, and of the file not a byte was read.
#[test]
fn a_conversation_outside_the_folders_is_not_read() {
    let logs = format!("brain/{ID}/.system_generated/logs/transcript.jsonl");
    for place in [
        format!("elsewhere/{logs}"),
        format!("home/.gemini/other/{logs}"),
        format!("home/.gemini/antigravity-old/{logs}"),
        "home/.gemini/config/transcript.jsonl".to_string(),
        format!("code/.gemini/antigravity/{logs}"),
        "home/.gemini/antigravity/link.jsonl".to_string(),
    ] {
        let fixture = Fixture::with_store("sha1");
        let inside = fixture.of_antigravity("antigravity", "other.jsonl");
        write(&inside, b"");
        let path = fixture.dir.at(&place);
        if place.ends_with("link.jsonl") {
            let real = fixture.dir.at("elsewhere.jsonl");
            write(&real, talk("x", "Done.").as_bytes());
            symlink(&real, &path).unwrap();
        } else {
            write(&path, talk("x", "Done.").as_bytes());
            let beside = path.replace("transcript.", "transcript_full.");
            write(&beside, talk("x", "Done and more.").as_bytes());
        }
        fixture.stop(1, &session(), &path);
        let machine = fixture.drain_all();
        let is_transcript = |path: &&String| path.ends_with(".jsonl");
        assert_eq!(machine.opened.iter().find(is_transcript), None, "{place}");
        assert_eq!(fixture.refs(), "", "{place}");
        assert_eq!(fixture.names("events/failed"), [name(1)], "{place}");
        let id = session().id().as_str().to_string();
        let expected = format!("drain-capture outside session={id}");
        assert_eq!(fixture.logged(), [expected], "{place}");
    }
}

// REQ-LINK-006, REQ-LINK-007, REQ-CAPTURE-004: an edit is evidence for a commit by its absolute path, wherever the event says that the
// conversation worked. A relative one is none, as with every agent (ARCHITECTURE section 5.2).
#[test]
fn an_edit_is_evidence_for_a_commit_of_its_file() {
    for (below, file, is_linked) in [
        ("", "@/beds/x", true),
        ("/beds", "@/beds/x", true),
        ("", "beds/x", false),
        ("", "@/beds/y", false),
    ] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(7205, &["beds/x"]);
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        let file = file.replace('@', &fixture.code);
        write(&path, talk(&file, "Done.").as_bytes());
        let cwd = format!("{}{below}", fixture.code);
        let said = spoke(&cwd, NOW, Phase::Stop, &session(), &path);
        fixture.queue(1, said);
        fixture.queue(2, made(&fixture.code, 7205, &commit, &[]));
        fixture.drain_all();
        let linked = link(session(), "assisted", &["files:1"]);
        let expected = if is_linked { vec![linked] } else { Vec::new() };
        assert_eq!(fixture.links(&commit), expected, "{cwd} {file}");
    }
}

// REQ-LINK-006, REQ-LINK-008: a commit whose event comes when the file is gone is decided from what is stored, and that does
// not say either in which directory the commands ran.
#[test]
fn a_commit_is_decided_from_the_stored_conversation() {
    for has_facts in [true, false] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(7203, &["beds/x"]);
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        let said = format!("\"content\":\"[main {}] x\"", &commit.as_str()[..12]);
        let text = talk("/elsewhere/x", "Done.");
        let failed = "\"content\":\"no\",\"error\":\"exit status 1\"";
        let ran = text.replace(failed, &said);
        assert_ne!(ran, text);
        write(&path, ran.as_bytes());
        fixture.stop(1, &session(), &path);
        fixture.drain_all();
        fs::remove_file(&path).unwrap();
        if !has_facts {
            let key = session();
            let id = key.id();
            let facts = format!("{}/state/facts/{}", fixture.register(), id.as_str());
            fs::remove_file(facts).unwrap();
        }
        fixture.queue(2, made(&fixture.code, 7203, &commit, &[]));
        fixture.drain_all();
        let expected = link(session(), "agent", &["tool-commit"]);
        assert_eq!(fixture.links(&commit), [expected], "{has_facts}");
    }
}

// REQ-PRIV-004: a relative name is excluded where it leads from the directory of the event.
#[test]
fn an_excluded_file_leaves_the_conversation_out() {
    for (below, file, is_excluded) in [
        ("", "private/x", true),
        ("/private", "x", true),
        ("", "x", false),
    ] {
        let fixture = Fixture::with_store("sha1");
        fixture.configure("register.exclude", "private");
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        write(&path, talk(file, "Done.").as_bytes());
        let cwd = format!("{}{below}", fixture.code);
        fs::create_dir_all(&cwd).unwrap();
        fixture.queue(1, spoke(&cwd, NOW, Phase::Stop, &session(), &path));
        fixture.drain_all();
        assert_eq!(fixture.talks().is_empty(), is_excluded, "{below} {file}");
    }
}

// REQ-PRIV-004 (ARCHITECTURE section 5.3): of several directories of the conversation nobody says in which one a relative name
// starts, so one that is excluded is enough, whatever the order.
#[test]
fn a_relative_name_is_tried_from_every_directory() {
    for (belows, file, is_excluded) in [
        (&["", "/private"][..], "x", true),
        (&["/private", ""], "x", true),
        (&["/a", "/b", "/private"], "x", true),
        (&["/a", "/b", "/z"], "../private/x", true),
        (&["", "/a"], "x", false),
    ] {
        let fixture = Fixture::with_store("sha1");
        fixture.configure("register.exclude", "private");
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        write(&path, talk(file, "Done.").as_bytes());
        for (number, below) in (1..).zip(belows) {
            let cwd = format!("{}{below}", fixture.code);
            fs::create_dir_all(&cwd).unwrap();
            let said = spoke(&cwd, NOW, Phase::Stop, &session(), &path);
            fixture.queue(number, said);
        }
        fixture.drain_all();
        assert_eq!(fixture.talks().is_empty(), is_excluded, "{belows:?} {file}");
    }
}

// REQ-PRIV-004, REQ-CAPTURE-008 (ARCHITECTURE section 5.1): one turn left the conversation out for a directory of it. While the
// drain gives way, the register is deleted and made again, and nobody knows of that directory any more. What the next turn
// does is what a first drain does.
#[test]
fn a_new_register_knows_nothing_of_an_excluded_directory() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    fixture.configure("register.exclude", "private");
    let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
    write(&path, talk("x", "Done.").as_bytes());
    let private = format!("{}/private", fixture.code);
    fs::create_dir_all(&private).unwrap();
    fixture.queue(0, spoke(&private, NOW, Phase::Stop, &session(), &path));
    let of = Rc::clone(&fixture);
    let mut machine = interrupted(&fixture, &[3], move || {
        assert!(of.talks().is_empty());
        begin_again(&of);
        of.stop(100, &session(), &path);
    });
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.talks(), [talk("x", "Done.")]);
}

// REQ-STORE-005, REQ-CAPTURE-008: a call counts as a line, so the word in the log is that of a file with too many lines. The
// session is not another one, and it is not asked whether a file is excluded that nothing was read of.
#[test]
fn a_conversation_with_too_many_entries_has_too_many_lines() {
    for exclude in [None, Some("private")] {
        let fixture = Fixture::with_store("sha1");
        if let Some(exclude) = exclude {
            fixture.configure("register.exclude", exclude);
        }
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        let edit = r#"{"name":"edit_file","args":{"Path":"private/x"}}"#;
        let calls = vec![r#"{"name":""}"#; 500_001].join(",");
        let line = |index: u64| {
            format!(
                r#"{{"step_index":{index},"source":"s","type":"PLANNER_RESPONSE","created_at":"t","tool_calls":[{edit},{calls}]}}"#
            ) + "\n"
        };
        write(&path, (line(0) + &line(1)).as_bytes());
        fixture.stop(1, &session(), &path);
        fixture.drain_all();
        assert_eq!(fixture.refs(), "");
        assert_eq!(fixture.names("events/failed"), [""; 0]);
        let id = session().id().as_str().to_string();
        let expected = format!("drain-capture limit session={id}");
        assert_eq!(fixture.logged(), [expected]);
    }
}

// REQ-CAPTURE-008: a file that is none of the program is not taken for one, whatever its place says. One that can still become one
// has another word (ARCHITECTURE section 5.1).
#[test]
fn another_file_in_the_folder_is_no_conversation() {
    for (text, word) in [
        ("", "begun"),
        ("{\"step_index\":0,\"sou", "begun"),
        ("PLANTED", "other-session"),
        ("PLANTED\n", "other-session"),
        (super::CLAUDE, "other-session"),
        (super::CODEX, "other-session"),
    ] {
        let fixture = Fixture::with_store("sha1");
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        write(&path, text.as_bytes());
        fixture.stop(1, &session(), &path);
        fixture.drain_all();
        assert_eq!(fixture.refs(), "");
        let id = session().id().as_str().to_string();
        let expected = format!("drain-capture {word} session={id}");
        assert_eq!(fixture.logged(), [expected]);
    }
}

// REQ-LINK-008 (DECISIONS D60): its folders are not searched for a conversation that only the marker of a commit names.
#[test]
fn a_conversation_that_only_a_marker_names_is_not_looked_for() {
    let fixture = Fixture::with_store("sha1");
    let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
    write(&path, talk("x", "Done.").as_bytes());
    let commit = fixture.commit(7205, &["y"]);
    let marker = [("antigravity", Some(ID))];
    fixture.queue(1, made(&fixture.code, 7205, &commit, &marker));
    let mut machine = Disturbed::new(&fixture.code);
    machine.now = (BEGIN + 30 * 86_400) * 1_000_000_000;
    fixture.drain_with(&mut machine);
    assert!(!machine.opened.contains(&path));
    let home = fixture.dir.at("home/.gemini");
    assert!(!machine.listed.iter().any(|path| path.starts_with(&home)));
    assert_eq!(
        (fixture.refs(), fixture.queued()),
        (String::new(), Vec::new())
    );
}

// REQ-PRIV-004, REQ-CAPTURE-004: what one event said of a place outside holds for every snapshot after it. Here the start says
// it, which captures nothing; a commit in a later drain is the reason for the capture; and the stop does not say it again.
#[test]
fn a_conversation_that_was_outside_stays_mixed() {
    for (is_outside, scope) in [(true, Scope::Mixed), (false, Scope::Repo)] {
        let fixture = Fixture::with_store("sha1");
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        let file = format!("{}/beds/x", fixture.code);
        write(&path, talk(&file, "Done.").as_bytes());
        let started = spoke(&fixture.code, BEGIN + 7100, Phase::Start, &session(), &path);
        let Body::Session(started) = started else {
            panic!("no session");
        };
        let started = event::Session {
            is_outside,
            ..started
        };
        fixture.queue(1, Body::Session(started));
        fixture.drain_all();
        assert_eq!(fixture.talks(), [""; 0]);

        let commit = fixture.commit(7203, &["beds/x"]);
        fixture.queue(2, made(&fixture.code, 7203, &commit, &[]));
        fixture.drain_all();
        assert_eq!(fixture.talks(), [talk(&file, "Done.")]);
        assert_eq!(fixture.stated(&session()), (scope, None));

        let longer = talk(&file, "Done.") + &talk(&file, "And more.").replace("10:00", "11:00");
        write(&path, longer.as_bytes());
        fixture.stop(3, &session(), &path);
        fixture.drain_all();
        assert!(fixture.talks().contains(&longer));
        assert_eq!(fixture.stated(&session()), (scope, None));
    }
}

/// What the hook says of a conversation when a turn ends.
fn stopped(fixture: &Fixture, path: &str, is_outside: bool) -> Body {
    match spoke(&fixture.code, NOW, Phase::Stop, &session(), path) {
        Body::Session(session) => Body::Session(event::Session {
            is_outside,
            ..session
        }),
        other => panic!("{other:?}"),
    }
}

// REQ-PRIV-004, REQ-CAPTURE-005 (ARCHITECTURE section 5.3, step 3): what was `repo` becomes `mixed` when a hook says so,
// also when the transcript has not grown. After that there is nothing new, and it never goes back.
#[test]
fn a_captured_conversation_becomes_mixed_without_growing() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        let text = talk(&format!("{}/beds/x", fixture.code), "Done.");
        write(&path, text.as_bytes());
        fixture.queue(1, stopped(&fixture, &path, false));
        fixture.drain_all();
        assert_eq!(fixture.stated(&session()), (Scope::Repo, None));
        fixture.queue(2, stopped(&fixture, &path, true));
        fixture.drain_all();
        assert_eq!(fixture.stated(&session()), (Scope::Mixed, None));
        assert_eq!(fixture.talks(), [text.as_str()]);
        let after = fixture.refs();
        for (number, is_outside) in [(3, true), (4, false)] {
            fixture.queue(number, stopped(&fixture, &path, is_outside));
            let machine = fixture.drain_all();
            assert_eq!(fixture.refs(), after);
            assert!(!machine.opened.contains(&path));
        }
        assert_eq!(fixture.log(), "");
    }
}

// REQ-PRIV-004, REQ-CAPTURE-009: a hook says it while a drain writes the snapshot that says `repo`. The next round of that
// drain has looked at the same file before, and looks again.
#[test]
fn a_conversation_becomes_mixed_while_it_is_captured() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
    let text = talk("x", "Done.");
    write(&path, text.as_bytes());
    fixture.queue(1, stopped(&fixture, &path, false));
    let mut machine = Disturbed::new(&fixture.code);
    let of = Rc::clone(&fixture);
    let mut is_written = false;
    machine.meanwhile = Some(Box::new(move || {
        if !is_written {
            of.queue(2, stopped(&of, &path, true));
            is_written = true;
        }
    }));
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.stated(&session()), (Scope::Mixed, None));
    assert_eq!(fixture.talks(), [text]);
    assert_eq!((fixture.queued(), fixture.log()), (vec![], String::new()));
}

// REQ-PRIV-004 (ARCHITECTURE section 5.3, step 3; DECISIONS D39): the state can be lost, and then the snapshot still says it.
#[test]
fn a_mixed_conversation_stays_mixed_without_its_state() {
    let fixture = Fixture::with_store("sha1");
    let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
    let text = talk("x", "Done.");
    write(&path, text.as_bytes());
    fixture.queue(1, stopped(&fixture, &path, true));
    fixture.drain_all();
    assert_eq!(fixture.stated(&session()), (Scope::Mixed, None));
    fs::remove_file(fixture.state_of_talk()).unwrap();
    let longer = text + &talk("x", "And more.").replace("10:00", "11:00");
    write(&path, longer.as_bytes());
    fixture.queue(2, stopped(&fixture, &path, false));
    fixture.drain_all();
    let state = fs::read_to_string(fixture.state_of_talk()).unwrap();
    assert!(!state.contains("outside"));
    assert_eq!(fixture.talks(), [longer]);
    assert_eq!(fixture.stated(&session()), (Scope::Mixed, None));
}

// REQ-PRIV-004 (ARCHITECTURE section 5.3, step 3): with other rules of redaction a capture can stand beside the `mixed` one, when
// something was redacted there or `captured/` is lost. Without the state it is `mixed` all the same.
#[test]
fn what_stands_beside_a_mixed_conversation_is_mixed() {
    for is_captured_lost in [false, true] {
        let fixture = Fixture::with_store("sha1");
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        let text = talk("x", "Done, zebra-word.");
        write(&path, text.as_bytes());
        if !is_captured_lost {
            fixture.configure("register.redact.literal", "zebra-word");
        }
        fixture.queue(1, stopped(&fixture, &path, true));
        fixture.drain_all();
        assert_eq!(fixture.stated(&session()), (Scope::Mixed, None));

        // What the person says of sharing takes nothing from the ledger.
        assert_eq!(fixture.run(&["private", session().as_str()]).status, 0);
        fs::remove_file(fixture.state_of_talk()).unwrap();
        if is_captured_lost {
            let id = session().id().as_str().to_string();
            fs::remove_file(format!("{}/state/captured/{id}", fixture.register())).unwrap();
        }
        fixture.configure("register.redact.literal", "Done");
        fixture.queue(2, stopped(&fixture, &path, false));
        fixture.drain_all();
        let state = fixture.ledger().session(&session()).unwrap();
        let entries = state.current().iter().flat_map(|id| state.entries(id));
        let scopes: Vec<Scope> = entries.map(|entry| entry.body().scope()).collect();
        assert_eq!(scopes, [Scope::Mixed, Scope::Mixed]);
    }
}

// REQ-PRIV-004: a conversation that is taken up again with another place says so with its start, and the drain of that event
// makes the new snapshot.
#[test]
fn a_start_that_says_outside_is_enough_for_a_captured_conversation() {
    let fixture = Fixture::with_store("sha1");
    let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
    write(&path, talk("x", "Done.").as_bytes());
    fixture.queue(1, stopped(&fixture, &path, false));
    fixture.drain_all();
    assert_eq!(fixture.stated(&session()), (Scope::Repo, None));
    let Body::Session(stopped) = stopped(&fixture, &path, true) else {
        panic!("no session");
    };
    let started = event::Session {
        phase: Phase::Start,
        ..stopped
    };
    fixture.queue(2, Body::Session(started));
    fixture.drain_all();
    assert_eq!(fixture.stated(&session()), (Scope::Mixed, None));
}

// REQ-PRIV-004: a commit that needs the facts of the conversation in the same drain gets its link too.
#[test]
fn a_commit_is_linked_to_a_conversation_that_becomes_mixed() {
    let fixture = Fixture::with_store("sha1");
    let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
    let file = format!("{}/beds/x", fixture.code);
    write(&path, talk(&file, "Done.").as_bytes());
    fixture.queue(1, stopped(&fixture, &path, false));
    fixture.drain_all();
    let commit = fixture.commit(7205, &["beds/x"]);
    fixture.queue(2, stopped(&fixture, &path, true));
    fixture.queue(3, made(&fixture.code, 7205, &commit, &[]));
    fixture.drain_all();
    assert_eq!(fixture.stated(&session()), (Scope::Mixed, None));
    let linked = link(session(), "assisted", &["files:1"]);
    assert_eq!(fixture.links(&commit), [linked]);
}

// REQ-PRIV-004 (ARCHITECTURE section 5.3, step 3): what a state said that cannot be read any more is not known, so of an agent
// whose hook can say it, it said that the conversation was outside. The hook of Claude Code never does.
#[test]
fn a_damaged_state_counts_as_one_that_said_outside() {
    for damage in [&b""[..], b"{}", b"PLANTED"] {
        let fixture = Fixture::with_store("sha1");
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        write(&path, talk("x", "Done.").as_bytes());
        let state =
            |id: &SessionKey| format!("{}/state/sessions/{}", fixture.register(), id.id().as_str());
        let other = fixture.place("p/s.jsonl", super::CLAUDE);
        let claude = super::claude(super::CLAUDE_ID);
        fixture.stop(1, &session(), &path);
        fixture.stop(2, &claude, &other);
        fixture.drain_all();
        assert_eq!(fixture.stated(&session()), (Scope::Repo, None));
        let before = fixture.stated(&claude);
        write(&state(&session()), damage);
        write(&state(&claude), damage);
        fixture.stop(3, &session(), &path);
        fixture.stop(4, &claude, &other);
        fixture.drain_all();
        assert_eq!(fixture.stated(&session()), (Scope::Mixed, None));
        assert_eq!(fixture.stated(&claude), before);
        let written = |id: &SessionKey| fs::read_to_string(state(id)).unwrap();
        assert!(written(&session()).contains("\"outside\":true"));
        assert!(!written(&claude).contains("outside"));
    }
}

// REQ-PRIV-004, REQ-CAPTURE-005: of a file that somebody imports nobody says the directory, so its scope is `mixed` in any
// case, and `import` never takes back what a hook said.
#[test]
fn an_import_does_not_take_back_that_a_conversation_was_outside() {
    for is_outside in [true, false] {
        let fixture = Fixture::with_store("sha1");
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        write(&path, talk("x", "Done.").as_bytes());
        fixture.queue(1, stopped(&fixture, &path, is_outside));
        fixture.drain_all();
        let longer = talk("x", "Done.") + &talk("x", "And more.").replace("10:00", "11:00");
        write(&path, longer.as_bytes());
        assert_eq!(fixture.run(&["import", &path]).status, 0);
        assert_eq!(fixture.stated(&session()), (Scope::Mixed, None));
    }
}

impl Fixture {
    /// Where the state of the conversation is.
    fn state_of_talk(&self) -> String {
        let id = session().id().as_str().to_string();
        format!("{}/state/sessions/{id}", self.register())
    }

    /// The conversation changed `file` in these directories below the repository, and a drain knows of them. None are said of a
    /// conversation without a state. Gives its transcript.
    fn talked_in(&self, belows: &[&str], file: &str) -> String {
        let path = self.of_antigravity("antigravity", "transcript.jsonl");
        write(&path, talk(file, "Done.").as_bytes());
        for (number, below) in (1..).zip(belows) {
            let cwd = format!("{}{below}", self.code);
            fs::create_dir_all(&cwd).unwrap();
            self.queue(number, spoke(&cwd, NOW, Phase::Start, &session(), &path));
        }
        self.drain_all();
        assert_eq!(
            fs::exists(self.state_of_talk()).unwrap(),
            !belows.is_empty()
        );
        assert_eq!(self.talks(), [""; 0]);
        path
    }
}

// REQ-PRIV-004 (ARCHITECTURE section 5.3): what holds for the drain holds for `import`: a relative name is tried from each
// directory that the state of the session has.
#[test]
fn an_import_tries_every_directory_of_the_state() {
    for (belows, file, is_excluded) in [
        (&["", "/private"][..], "x", true),
        (&["/private", ""], "x", true),
        (&["/a", "/b", "/z"], "../private/x", true),
        (&["", "/a"], "x", false),
        // What `import` tried before.
        (&["/a", "/b"], "private/x", true),
    ] {
        let fixture = Fixture::with_store("sha1");
        fixture.configure("register.exclude", "private");
        let path = fixture.talked_in(belows, file);
        let before = fixture.refs();
        let ran = fixture.run(&["import", &path]);
        assert_eq!((ran.status, &*ran.err), (0, ""), "{belows:?} {file}");
        let is_said = ran.out.starts_with("excluded: not captured  ");
        assert_eq!(is_said, is_excluded, "{belows:?} {file}: {}", ran.out);
        assert_eq!(fixture.talks().is_empty(), is_excluded, "{belows:?} {file}");
        assert_eq!(fixture.refs() == before, is_excluded, "{belows:?} {file}");
    }
}

// REQ-PRIV-004: without a state nobody says a directory, and a relative name is one from the top of the worktree. A damaged
// state counts as none, as in the drain, and so does one that is about another session.
#[test]
fn an_import_without_a_state_tries_the_name_as_it_is() {
    for state in ["none", "damaged", "empty", "of another"] {
        for (file, is_excluded) in [("x", false), ("private/x", true)] {
            let fixture = Fixture::with_store("sha1");
            fixture.configure("register.exclude", "private");
            let path = fixture.talked_in(&[], file);
            let private = format!("{}/private", fixture.code);
            let other = super::claude(super::CLAUDE_ID);
            let Body::Session(other) = spoke(&private, NOW, Phase::Stop, &other, &path) else {
                panic!("no session");
            };
            let other = SessionState::fold(None, [&other]).unwrap();
            match state {
                "none" => {}
                "damaged" => write(&fixture.state_of_talk(), b"PLANTED"),
                "empty" => write(&fixture.state_of_talk(), b""),
                _ => write(&fixture.state_of_talk(), &other.encode().unwrap()),
            }
            let ran = fixture.run(&["import", &path]);
            assert_eq!((ran.status, &*ran.err), (0, ""));
            let is_said = ran.out.starts_with("excluded: not captured  ");
            assert_eq!(is_said, is_excluded, "{file}: {}", ran.out);
            assert_eq!(fixture.talks().is_empty(), is_excluded, "{file}");
        }
    }
}

// REQ-PRIV-004, REQ-NFR-007: what the state says cannot be known when it cannot be read or a newer version wrote it. Then
// nothing is stored, as in the drain. Without `register.exclude` nobody asks.
#[test]
fn an_import_stops_at_a_state_that_it_cannot_read() {
    for (is_newer, advice) in [(true, "update gitregister"), (false, "state/sessions")] {
        let fixture = Fixture::with_store("sha1");
        let path = fixture.talked_in(&["", "/private"], "x");
        let state = fixture.state_of_talk();
        let newer = fs::read_to_string(&state)
            .unwrap()
            .replace("\"v\":1", "\"v\":2");
        assert!(newer.contains("\"v\":2"));
        fs::remove_file(&state).unwrap();
        match is_newer {
            true => write(&state, newer.as_bytes()),
            false => fs::create_dir(&state).unwrap(),
        }
        fixture.configure("register.exclude", "private");
        let before = fixture.refs();
        let ran = fixture.run(&["import", &path]);
        assert_eq!((ran.status, &*ran.out), (2, ""));
        assert!(ran.err.contains(advice), "{}", ran.err);
        assert!(!ran.err.contains("Done."));
        assert_eq!(fixture.refs(), before);
        git(&fixture.code, &["config", "--unset", "register.exclude"]);
        assert_eq!(fixture.run(&["import", &path]).status, 0);
        assert_eq!(fixture.talks().len(), 1);
    }
}

// REQ-NFR-008: where a captured conversation lay there can be a link later. Whether it changed is asked of no file outside
// the folders.
#[test]
fn a_captured_conversation_that_moved_out_is_not_read() {
    for is_moved in [false, true] {
        let fixture = Fixture::with_store("sha1");
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        let full = fixture.of_antigravity("antigravity", "transcript_full.jsonl");
        write(&path, talk("x", "Done.").as_bytes());
        fixture.stop(1, &session(), &path);
        fixture.drain_all();
        assert_eq!(fixture.talks(), [talk("x", "Done.")]);
        // It was opened again, and nothing came after that.
        let again = spoke(&fixture.code, NOW + 1, Phase::Start, &session(), &path);
        fixture.queue(2, again);
        fixture.drain_all();
        write(&full, talk("x", "Done and more.").as_bytes());
        if is_moved {
            let brain = fixture.dir.at("home/.gemini/antigravity/brain");
            let moved = fixture.dir.at("elsewhere");
            fs::rename(&brain, &moved).unwrap();
            symlink(&moved, &brain).unwrap();
        }
        let commit = fixture.commit(7205, &["y"]);
        let marker = [("antigravity", Some(ID))];
        fixture.queue(3, made(&fixture.code, 7205, &commit, &marker));
        let mut machine = Disturbed::new(&fixture.code);
        machine.now = (BEGIN + 30 * 86_400) * 1_000_000_000;
        fixture.drain_with(&mut machine);
        assert_eq!(machine.opened.contains(&full), !is_moved);
    }
}

// REQ-PRIV-004, REQ-CAPTURE-004 (D107): all paths of the file are known to the first drain. No second
// directory event has to come, even if the hook died at once. A retry of the same file has the same effect.
// model: Workspaces.NoExcludedCapture
// model: Workspaces.EveryPublishedEventSettles
#[test]
fn one_file_is_enough_to_check_every_workspace() {
    for count in 2..=8 {
        let fixture = Fixture::with_store("sha1");
        fixture.configure("register.exclude", "private");
        let path = fixture.of_antigravity("antigravity", "transcript.jsonl");
        write(&path, talk("x", "Done.").as_bytes());
        let Body::Session(mut group) = spoke(&fixture.code, NOW, Phase::Stop, &session(), &path)
        else {
            panic!("session")
        };
        for index in 1..count {
            let last = index + 1 == count;
            let name = if last && count % 2 == 0 {
                "private".to_string()
            } else {
                index.to_string()
            };
            let cwd = format!("{}/{name}", fixture.code);
            fs::create_dir_all(&cwd).unwrap();
            group.also.push(super::absolute(&cwd));
        }
        for n in 1..=2 {
            fixture.queue(n, Body::Session(group.clone()));
            fixture.drain_all();
            assert!(fixture.queued().is_empty(), "{count} {n}");
            assert_eq!(fixture.talks().is_empty(), count % 2 == 0, "{count} {n}");
        }
    }
}

// REQ-PRIV-004, REQ-CAPTURE-004 (D107): the last, excluded directory does not fit in the state.
// The 64 remembered directories cannot establish that this relative edit is safe.
// model: Workspaces.NoExcludedCapture
#[test]
fn more_workspaces_than_the_state_holds_block_capture() {
    let fixture = Fixture::with_store("sha1");
    fixture.configure("register.exclude", "private");
    let mut names: Vec<String> = (0..64).map(|n| format!("/{n:02}")).collect();
    names.push("/private".into());
    let folders: Vec<&str> = names.iter().map(String::as_str).collect();
    let path = fixture.talked_in(&folders, "x");
    let before = fixture.refs();
    fixture.queue(99, stopped(&fixture, &path, false));
    fixture.drain_all();
    assert!(fixture.queued().is_empty() && fixture.talks().is_empty());
    let imported = fixture.run(&["import", &path]);
    assert_eq!(imported.status, 2);
    assert!(imported.err.contains("directories"), "{}", imported.err);
    assert_eq!(fixture.refs(), before);
}
