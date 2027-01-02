//! `status`.

use std::fs;

use register_core::event::Phase;
use register_core::json::Json;
use register_host::fake::{Call, FakeHost};
use register_host::{Applied, Host, Locked, Repo, Store};
use register_kernel::names::LEDGER_REF;

use crate::disturbed::Disturbed;
use crate::drain::commits::{BEGIN, made};
use crate::drain::scenarios::of_codex;
use crate::drain::{CLAUDE_ID, CODEX, CODEX_ID, claude, codex, name, spoke};
use crate::machines::{With, fake, layout, printed, watched};
use crate::make::{adding, entry, link, redacted, session, snapshot, void};
use crate::{Fixture, git, plant, real, row, run_on, write};

/// The name of an event (FORMATS section 6).
fn event(number: u64) -> String {
    format!("{number:020}-{:010}-{:06}", 42, 1)
}

fn member<'a>(json: &'a Json, path: &str) -> &'a Json {
    path.split('.').fold(json, |json, name| {
        json.get(name)
            .unwrap_or_else(|| panic!("no {path} in {json:?}"))
    })
}

fn number(json: &Json, path: &str) -> u64 {
    member(json, path).as_u64().unwrap()
}

/// A machine in memory whose Git has no setting of any remote, which is the one thing that `status` asks it without a store.
fn without_remotes(host: FakeHost) -> With<FakeHost> {
    let mut machine = fake(host, Ok(layout()));
    machine.instead = vec![("git config --get-regexp", printed("").unwrap())];
    machine
}

// REQ-QUERY-009: a repository that was never used with gitregister. Nothing is created.
#[test]
fn without_a_register_every_row_is_there() {
    let fixture = Fixture::new("sha1");
    let before = fixture.everything();
    let ran = fixture.run(&["status"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(
        ran.out,
        "store         absent, so nothing is recorded here (run 'gitregister init')\n\
         capture       on; no agent hooks installed\n\
         recorded      0 sessions, 0 without a transcript here\n\
         \x20             0 links of a commit and a session, 0 withdrawn\n\
         waiting       0 events, 0 failed\n\
         last failure  none\n\
         disk          0 bytes\n"
    );
    let ran = fixture.run(&["status", "--json"]);
    assert_eq!(
        ran.out,
        "{\"store\":null,\"isStoreDamaged\":false,\"capture\":{\"isPaused\":false,\"hasAgentHooks\":false},\
         \"recorded\":{\"sessions\":0,\"sessionsWithoutTranscript\":0,\"sessionsWithOlderTranscript\":0,\"links\":0,\"withdrawn\":0,\"newerFormat\":0,\"recordsNotOpened\":0,\"lowerBounds\":[]},\
         \"waiting\":{\"events\":0,\"failed\":0,\"otherEntries\":0,\"sessionEvents\":0,\"commitEvents\":0,\"rewriteEvents\":0,\"pushEvents\":0,\"triedAgain\":0,\"waitingForStateFile\":0,\"waitingForTranscript\":0,\"lowerBounds\":[]},\"drain\":null,\"lastFailure\":null,\"disk\":{\"bytes\":0,\"lowerBounds\":[]},\"purgingHere\":0,\"remotes\":[]}\n"
    );
    assert_eq!(fixture.everything(), before);
}

// REQ-QUERY-009, REQ-STORE-003: every row with something in it, in both forms.
#[test]
fn the_rows_say_what_is_there() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        let of = session(1);
        let text = redacted("a secret prompt\n");
        let one = snapshot(&of, 1, &text);
        let other = snapshot(&session(2), 1, &text);
        let records = vec![
            entry(&one.manifest),
            entry(&other.manifest),
            link(1, 1, 0),
            link(1, 2, 0),
            link(2, 1, 0),
            link(3, 1, 0),
            void(3, 1, 1),
        ];
        let mut plan = adding(None, records);
        plan.replace_session(&of, None, vec![one]).unwrap();
        let layout = fixture.layout();
        let mut host = real(&fixture.code);
        let mut store = Store::new(&mut host, &layout, Default::default());
        assert!(matches!(
            store.apply(&plan, Locked::Held),
            Ok(Applied::Done(_))
        ));

        let register = fixture.register();
        write(&format!("{register}/state/paused"), b"");
        for name in ["events", "events", "events/failed"].iter().zip(1..) {
            let path = format!("{register}/{}/{}", name.0, event(name.1));
            write(&path, b"{\"prompt\":\"secret\"}");
        }
        write(
            &format!("{register}/log"),
            b"1766430000 scan git\n1766430001 drain io os=28\n",
        );

        let before = fixture.everything();
        let ran = fixture.run(&["status"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let out = &ran.out;
        assert_eq!(row(out, "store"), format!("{} ({format})", fixture.store()));
        assert_eq!(row(out, "capture"), "paused; no agent hooks installed");
        assert_eq!(
            row(out, "recorded"),
            "2 sessions, 1 without a transcript here"
        );
        assert!(out.contains("\n              3 links of a commit and a session, 1 withdrawn\n"));
        assert_eq!(row(out, "waiting"), "2 events, 1 failed");
        assert_eq!(row(out, "last failure"), "2025-12-22T19:00:01Z drain: io");
        assert!(row(out, "disk").ends_with(" KiB"), "{out}");
        assert!(!out.contains("secret") && !out.contains("newer") && !out.contains("os="));
        assert!(out.lines().count() < 24);

        let json = fixture.run(&["status", "--json"]).json();
        assert_eq!(
            member(&json, "store.path").as_str(),
            Some(&*fixture.store())
        );
        assert_eq!(member(&json, "store.objectFormat").as_str(), Some(format));
        assert_eq!(member(&json, "capture.isPaused").as_bool(), Some(true));
        for (path, expected) in [
            ("recorded.sessions", 2),
            ("recorded.sessionsWithoutTranscript", 1),
            ("recorded.links", 3),
            ("recorded.withdrawn", 1),
            ("recorded.newerFormat", 0),
            ("waiting.events", 2),
            ("waiting.failed", 1),
        ] {
            assert_eq!(number(&json, path), expected, "{path}");
        }
        assert_eq!(
            member(&json, "lastFailure.operation").as_str(),
            Some("drain")
        );
        assert_eq!(member(&json, "lastFailure.kind").as_str(), Some("io"));
        let files = before
            .iter()
            .filter(|(path, _)| path.starts_with(&register));
        let bytes: usize = files.map(|(_, content)| content.len()).sum();
        assert_eq!(number(&json, "disk.bytes"), bytes as u64);
        assert_eq!(fixture.everything(), before, "status changes nothing");
    }
}

// REQ-QUERY-009, REQ-NFR-007
#[test]
fn records_of_a_newer_format_are_named() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let note = r#"{"t":"note","v":1}"#;
    let path = plant::record_path("notes", &"a".repeat(40), note.as_bytes());
    let id = plant::commit(&store, &[plant::file(path, note), plant::ledger_format()]);
    plant::point(&store, LEDGER_REF, id.as_str());
    let out = fixture.run(&["status"]).out;
    assert!(
        out.contains("\n              1 record of a newer format: update gitregister\n"),
        "{out}"
    );
}

// REQ-QUERY-009, REQ-NFR-009: a ledger that cannot be read does not hide the other rows, and is not counted as empty.
#[test]
fn a_damaged_ledger_is_reported_with_the_rest() {
    let fixture = Fixture::with_store("sha1");
    let store = fixture.store();
    let blob = plant::object(&store, "blob", b"x");
    write(
        &format!("{store}/{LEDGER_REF}"),
        format!("{blob}\n").as_bytes(),
    );
    let ran = fixture.run(&["status"]);
    assert_eq!(ran.status, 2);
    assert_eq!(row(&ran.out, "recorded"), "unknown");
    assert_eq!(row(&ran.out, "waiting"), "0 events, 0 failed");
    assert!(ran.err.contains(&blob), "{}", ran.err);
    assert_eq!(ran.err.lines().count(), 1);

    let ran = fixture.run(&["status", "--json"]);
    assert_eq!(ran.status, 2);
    let json = ran.json();
    assert_eq!(member(&json, "recorded"), &Json::Null);
    let error = member(&json, "error").as_str().unwrap();
    assert_eq!(ran.err, format!("gitregister: {error}\n"));
}

/// Damages a store, and gives what the message has to name.
type Damage = fn(&Fixture) -> String;

// REQ-QUERY-009, REQ-INST-005, ARCHITECTURE section 7.5: a store that cannot be read has numbers, and nobody knows them.
// They are not zero: the text says "unknown", the document has none, and the status is 2. The message names what is
// damaged and sends to `doctor`.
#[test]
fn a_damaged_store_has_no_numbers() {
    let damages: [(&str, Damage); 9] = [
        ("no HEAD", |fixture| {
            fs::remove_file(format!("{}/HEAD", fixture.store())).unwrap();
            fixture.store()
        }),
        ("HEAD is a directory", |fixture| {
            let head = format!("{}/HEAD", fixture.store());
            fs::remove_file(&head).unwrap();
            fs::create_dir(&head).unwrap();
            fixture.store()
        }),
        ("a file in its place", |fixture| {
            fs::remove_dir_all(fixture.store()).unwrap();
            write(&fixture.store(), b"x");
            fixture.store()
        }),
        ("no objects", |fixture| {
            fs::remove_dir_all(format!("{}/objects", fixture.store())).unwrap();
            fixture.store()
        }),
        ("a ledger ref without an ID", |fixture| {
            write(&format!("{}/{LEDGER_REF}", fixture.store()), b"nonsense\n");
            LEDGER_REF.to_string()
        }),
        ("a ledger ref to nothing", |fixture| {
            write(
                &format!("{}/{LEDGER_REF}", fixture.store()),
                format!("{}\n", "1".repeat(40)).as_bytes(),
            );
            "1".repeat(40)
        }),
        ("a ledger ref to a blob", |fixture| {
            let blob = plant::object(&fixture.store(), "blob", b"x");
            write(
                &format!("{}/{LEDGER_REF}", fixture.store()),
                format!("{blob}\n").as_bytes(),
            );
            blob
        }),
        ("a tree that is no ledger", |fixture| {
            let files = [plant::ledger_format(), plant::file("x/y", "")];
            let id = plant::commit(&fixture.store(), &files);
            plant::point(&fixture.store(), LEDGER_REF, id.as_str());
            id.as_str().to_string()
        }),
        ("a record that is not whole", |fixture| {
            let record = link(1, 1, 0);
            let files = [plant::ledger_format(), plant::file(record.path(), "{")];
            let id = plant::commit(&fixture.store(), &files);
            plant::point(&fixture.store(), LEDGER_REF, id.as_str());
            record.path().to_string()
        }),
    ];
    for (what, damage) in damages {
        let fixture = Fixture::with_store("sha1");
        let names = damage(&fixture);
        let before = fixture.everything();
        let ran = fixture.run(&["status"]);
        assert_eq!(ran.status, 2, "{what}: {}", ran.out);
        assert_eq!(row(&ran.out, "recorded"), "unknown", "{what}");
        assert!(!ran.out.contains("session"), "{what}: {}", ran.out);
        assert_eq!(row(&ran.out, "waiting"), "0 events, 0 failed", "{what}");
        assert!(ran.err.contains(&names), "{what}: {}", ran.err);
        let end = "Run 'gitregister doctor' to check the register.\n";
        assert!(ran.err.ends_with(end), "{what}: {}", ran.err);
        assert_eq!(ran.err.matches("Run ").count(), 1, "{what}: {}", ran.err);
        assert_eq!(ran.err.lines().count(), 1, "{what}");

        let ran = fixture.run(&["status", "--json"]);
        assert_eq!(ran.status, 2, "{what}");
        let json = ran.json();
        assert_eq!(member(&json, "recorded"), &Json::Null, "{what}");
        assert!(!ran.out.contains("sessions\":"), "{what}: {}", ran.out);
        let error = member(&json, "error").as_str().unwrap();
        assert_eq!(ran.err, format!("gitregister: {error}\n"), "{what}");
        assert_eq!(fixture.everything(), before, "{what}");
    }

    // Without a store everything is known.
    let json = Fixture::new("sha1").run(&["status", "--json"]);
    assert_eq!(json.status, 0);
    assert_eq!(number(&json.json(), "recorded.sessions"), 0);
}

// REQ-QUERY-009: whether the store itself is damaged is a member of its own.
#[test]
fn a_store_that_is_no_repository_is_said_to_be_damaged() {
    let fixture = Fixture::new("sha1");
    fs::create_dir_all(format!("{}/HEAD", fixture.store())).unwrap();
    write(&format!("{}/config", fixture.store()), b"");
    let ran = fixture.run(&["status"]);
    assert_eq!(ran.status, 2);
    assert_eq!(row(&ran.out, "store"), "damaged (run 'gitregister doctor')");
    let json = fixture.run(&["status", "--json"]).json();
    assert_eq!(member(&json, "store"), &Json::Null);
    assert_eq!(member(&json, "isStoreDamaged").as_bool(), Some(true));
}

// REQ-QUERY-009, REQ-CAPTURE-008: no lock, no write, and a lock that somebody holds does not matter.
#[test]
fn status_takes_no_lock_and_writes_nothing() {
    let fixture = Fixture::with_store("sha1");
    let lock = format!("{}/lock", fixture.register());
    let mut holder = real(&fixture.code);
    assert_eq!(holder.try_lock(&lock), Ok(Locked::Held));
    // The machine of this test panics when it is asked to write.
    let mut machine = watched(real(&fixture.code));
    let ran = run_on(&["status"], &mut machine);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(!machine.calls.iter().any(|call| call.contains("lock ")));
}

// REQ-QUERY-009: a number that is not known to be complete says so.
#[test]
fn a_directory_with_too_many_events_is_a_lower_bound() {
    let mut host = FakeHost::new();
    let register = "/code/.git/register";
    for number in 0..=register_host::MAX_DIR_ENTRIES as u64 {
        host.write_file_atomic(&format!("{register}/events/{}", event(number)), b"")
            .unwrap();
    }
    let ran = run_on(&["status"], &mut without_remotes(host));
    assert_eq!(
        row(&ran.out, "waiting"),
        "at least 100,000 events, 0 failed"
    );
    assert_eq!(row(&ran.out, "disk"), "more than 0 bytes");
}

// REQ-QUERY-009: what is no event is not counted as one, and is mentioned. As many other entries as events are looked at,
// and only when there are more is a number a lower bound.
#[test]
fn entries_that_are_no_events_are_counted_apart() {
    let mut host = FakeHost::new();
    let register = "/code/.git/register";
    host.write_file_atomic(&format!("{register}/events/{}", event(1)), b"")
        .unwrap();
    for number in 0..register_host::MAX_DIR_ENTRIES {
        host.write_file_atomic(&format!("{register}/events/x{number}"), b"")
            .unwrap();
    }
    let status = |host: &FakeHost| {
        let mut machine = without_remotes(host.clone());
        let out = run_on(&["status"], &mut machine).out;
        let json = run_on(&["status", "--json"], &mut machine).json();
        let numbers = ["waiting.events", "waiting.failed", "waiting.otherEntries"];
        let numbers = numbers.map(|name| number(&json, name));
        (out, numbers, member(&json, "waiting.lowerBounds").clone())
    };
    let (out, numbers, bounds) = status(&host);
    assert_eq!(row(&out, "waiting"), "1 event, 0 failed");
    let line = "(100,000 other entries in the directory of the events are not counted)\n";
    assert!(out.contains(&format!("\n              {line}")), "{out}");
    assert_eq!(numbers, [1, 0, 100_000]);
    assert_eq!(bounds, Json::Array(vec![]));

    // The last one is not looked at, and it could be an event.
    host.write_file_atomic(&format!("{register}/events/y"), b"")
        .unwrap();
    let (out, numbers, bounds) = status(&host);
    assert_eq!(row(&out, "waiting"), "at least 1 event, 0 failed");
    assert!(out.contains(", at least 0 of pushes"), "{out}");
    let line = "(at least 100,000 other entries in the directory of the events are not counted)\n";
    assert!(out.contains(&format!("\n              {line}")), "{out}");
    assert_eq!(numbers, [1, 0, 100_000]);
    let names = [
        "events",
        "otherEntries",
        "sessionEvents",
        "commitEvents",
        "rewriteEvents",
        "pushEvents",
        "triedAgain",
        "waitingForStateFile",
        "waitingForTranscript",
    ];
    let names = names.map(|name| Json::String(name.to_string()));
    assert_eq!(bounds, Json::Array(names.to_vec()));

    // One whose name is not UTF-8 is such an entry, and `failed` is none.
    let fixture = Fixture::with_store("sha1");
    let events = format!("{}/events", fixture.register());
    fs::create_dir_all(format!("{events}/failed")).unwrap();
    let mut machine = watched(real(&fixture.code));
    machine.not_utf8 = events;
    let out = run_on(&["status"], &mut machine).out;
    assert_eq!(row(&out, "waiting"), "0 events, 0 failed");
    assert!(out.contains("(1 other entry in the directory of the events is not counted)"));
}

/// The rows about the events, without their names.
fn waiting_rows(out: &str) -> Vec<&str> {
    let rows = out.lines().skip_while(|line| !line.starts_with("waiting"));
    let rows = rows.take_while(|line| !line.starts_with("last failure"));
    rows.map(|line| &line[14..]).collect()
}

// REQ-QUERY-009 (FORMATS section 8): the rewrite of a commit that waits is named beside it in `state/tried`, and is no commit.
#[test]
fn a_rewrite_that_waits_is_no_commit_that_waits() {
    let (fixture, _, _, _) = crate::drain::rewrites::waiting();
    let expected = [
        "2 events, 0 failed",
        "0 of sessions, 1 of commits, 1 of rewrites",
        "1 commit waiting for a transcript",
    ];
    assert_eq!(waiting_rows(&fixture.run(&["status"]).out), expected);
    let json = fixture.run(&["status", "--json"]).json();
    assert_eq!(number(&json, "waiting.waitingForTranscript"), 1);
    assert_eq!(member(&json, "waiting.lowerBounds"), &Json::Array(vec![]));
}

// REQ-QUERY-009, REQ-LINEAGE-001 (ARCHITECTURE section 5.1): a commit that nothing reaches counts as an event that waits, for its
// minute, and waits for no transcript.
#[test]
fn a_commit_that_nothing_reaches_is_an_event_that_waits() {
    let fixture = Fixture::with_store("sha1");
    let lost = fixture.commit(11, &["x"]);
    git(&fixture.code, &["update-ref", "refs/heads/main", "HEAD~1"]);
    fixture.queue_commit(1, 11, &lost);
    let drains_at = |seconds: u64| {
        let mut machine = Disturbed::new(&fixture.code);
        machine.now = (BEGIN + seconds) * 1_000_000_000;
        fixture.drain_with(&mut machine);
    };
    drains_at(20);
    let tried = format!("{}/state/tried", fixture.register());
    let tried = fs::read_to_string(tried).unwrap();
    assert!(tried.contains("\"unreached\":{"), "{tried}");
    let expected = [
        "1 event, 0 failed",
        "0 of sessions, 1 of commits, 0 of rewrites",
    ];
    assert_eq!(waiting_rows(&fixture.run(&["status"]).out), expected);
    let json = fixture.run(&["status", "--json"]).json();
    let names = [
        "events",
        "commitEvents",
        "triedAgain",
        "waitingForTranscript",
    ];
    let numbers = names.map(|name| number(&json, &format!("waiting.{name}")));
    assert_eq!(numbers, [1, 1, 0, 0]);
    drains_at(80);
    let rows = fixture.run(&["status"]).out;
    assert_eq!(waiting_rows(&rows), ["0 events, 0 failed"]);
}

// REQ-QUERY-009, REQ-CAPTURE-008: what the events are about, which were tried before, and what becomes of them.
#[test]
fn the_events_that_wait_are_told_apart() {
    let fixture = Fixture::with_store("sha1");
    let (session, other) = (codex(CODEX_ID), claude(CLAUDE_ID));
    let commit = fixture.commit(11, &["x"]);
    let text = fixture.told(CODEX, &commit);
    let end = text[..text.find("\"id\":\"exec-1\"").unwrap()].rfind('\n');
    let transcript = fixture.place("c/s.jsonl", &text[..end.unwrap() + 1]);
    let drain = || {
        let mut machine = Disturbed::new(&fixture.code);
        machine.now = (BEGIN + 60) * 1_000_000_000;
        fixture.drain_with(&mut machine);
    };
    let stop = |number, session, transcript: &str| {
        let stopped = spoke(&fixture.code, BEGIN + 12, Phase::Stop, session, transcript);
        fixture.queue(number, stopped);
    };
    // The commit waits for the rest of the transcript, and the other session has none yet.
    fixture.queue_commit(1, 11, &commit);
    stop(2, &session, &transcript);
    stop(3, &other, &fixture.of_agent("p/late.jsonl"));
    let failed = "1 event failed before, tried again by the next drain";
    // Two tries fail, and a third would set the event aside.
    for _ in 0..2 {
        drain();
        assert_eq!(waiting_rows(&fixture.run(&["status"]).out)[2], failed);
    }
    let aside = format!("{}/events/failed/{}", fixture.register(), name(9));
    write(&aside, b"no event");
    stop(4, &session, &transcript);
    fixture.queue_bytes(&name(5), b"{\"prompt\":\"secret\"}");

    let before = fixture.everything();
    let ran = fixture.run(&["status"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let expected = [
        "4 events, 1 failed",
        "2 of sessions, 1 of commits, 0 of rewrites",
        failed,
        "1 commit waiting for a transcript",
        "1 failed and set aside: run 'gitregister repair' to try them again",
    ];
    assert_eq!(waiting_rows(&ran.out), expected);
    let numbers = |json: &Json| {
        let names = [
            "events",
            "failed",
            "sessionEvents",
            "commitEvents",
            "rewriteEvents",
            "triedAgain",
            "waitingForTranscript",
        ];
        names.map(|name| number(json, &format!("waiting.{name}")))
    };
    let json = fixture.run(&["status", "--json"]).json();
    assert_eq!(numbers(&json), [4, 1, 2, 1, 0, 1, 1]);
    assert_eq!(member(&json, "waiting.lowerBounds"), &Json::Array(vec![]));
    // It does not drain.
    assert_eq!(fixture.everything(), before);

    // What a newer version remembers of the events is not known, and is not told as nothing.
    let tried = format!("{}/state/tried", fixture.register());
    write(&tried, b"{\"t\":\"tried\",\"v\":3}");
    let ran = fixture.run(&["status"]);
    let rows = waiting_rows(&ran.out);
    assert_eq!(
        rows[2],
        "at least 0 events failed before, tried again by the next drain"
    );
    assert_eq!(rows[3], "at least 0 commits waiting for a transcript");
    let json = fixture.run(&["status", "--json"]).json();
    let names = ["triedAgain", "waitingForTranscript"].map(|name| Json::String(name.to_string()));
    assert_eq!(
        member(&json, "waiting.lowerBounds"),
        &Json::Array(names.to_vec())
    );
}

// REQ-QUERY-009, REQ-CAPTURE-008 (DECISIONS D102): events that stay because of the state file of their session are told with the
// reason, until a drain can write the file.
#[test]
fn a_state_file_that_cannot_be_written_is_told() {
    let fixture = Fixture::with_store("sha1");
    let sessions = [codex(CODEX_ID), claude(CLAUDE_ID)];
    let transcripts = [
        fixture.place("c/s.jsonl", CODEX),
        fixture.of_agent("p/late.jsonl"),
    ];
    let told = |number: usize, at: u64, phase| {
        let (session, transcript) = (&sessions[number], &transcripts[number]);
        spoke(&fixture.code, BEGIN + at, phase, session, transcript)
    };
    let drain = |seconds: u64, unwritten| {
        let mut machine = Disturbed::new(&fixture.code);
        machine.now = (BEGIN + seconds) * 1_000_000_000;
        machine.unwritten = unwritten;
        fixture.drain_with(&mut machine);
    };
    let waits = || {
        let before = fixture.everything();
        let json = fixture.run(&["status", "--json"]).json();
        assert_eq!(member(&json, "waiting.lowerBounds"), &Json::Array(vec![]));
        let out = fixture.run(&["status"]).out;
        assert_eq!(fixture.everything(), before);
        // Nothing of the log but the number and the last failure is shown.
        assert!(!out.contains(sessions[0].id().as_str()), "{out}");
        let rows = waiting_rows(&out).into_iter().map(str::to_string);
        (
            number(&json, "waiting.waitingForStateFile"),
            rows.collect::<Vec<_>>(),
        )
    };
    let one = "1 event waits because the state file of its session cannot be written";
    let two = "2 events wait because the state files of their sessions cannot be written";

    fixture.queue(1, told(0, 12, Phase::Start));
    // Before a drain has run, nobody knows.
    assert_eq!(waits().0, 0);
    drain(60, Some("/state/sessions/"));
    let (number, rows) = waits();
    assert_eq!(number, 1);
    assert_eq!(
        rows,
        [
            "1 event, 0 failed",
            "1 of sessions, 0 of commits, 0 of rewrites",
            one
        ]
    );
    // It was not tried and is never set aside, however often that is so.
    fixture.queue(2, told(1, 61, Phase::Start));
    for at in [70, 80, 90] {
        drain(at, Some("/state/sessions/"));
    }
    let (number, rows) = waits();
    assert_eq!((number, rows[2].as_str()), (2, two));
    assert_eq!(rows.len(), 3, "{rows:?}");

    drain(100, None);
    let empty = "0 events, 0 failed".to_string();
    assert_eq!(waits(), (0, vec![empty]));
    // The next event of the session does not wait for the file that was written since.
    fixture.queue(3, told(0, 95, Phase::Start));
    assert_eq!(waits().0, 0);
}

// REQ-QUERY-009, REQ-CAPTURE-008 (DECISIONS D102): only the marker of a commit names a session, and the state file of that session
// cannot be written. Then only the commit stays, and it is told with the same reason.
#[test]
fn a_commit_that_waits_for_a_state_file_is_told() {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(60, &["x"]);
    let text = fixture.told(CODEX, &commit);
    let text = text.replace("/work/garden", &fixture.code);
    fixture.place(&of_codex(CODEX_ID), text);
    let marker = [("codex", Some(CODEX_ID))];
    fixture.queue(1, made(&fixture.code, 60, &commit, &marker));
    for (seconds, unwritten, expected) in [(3650, Some("/state/sessions/"), 1), (3660, None, 0)] {
        let mut machine = Disturbed::new(&fixture.code);
        machine.now = (BEGIN + seconds) * 1_000_000_000;
        machine.unwritten = unwritten;
        fixture.drain_with(&mut machine);
        let json = fixture.run(&["status", "--json"]).json();
        for key in ["events", "commitEvents", "waitingForStateFile"] {
            assert_eq!(number(&json, &format!("waiting.{key}")), expected, "{key}");
        }
        assert_eq!(number(&json, "waiting.waitingForTranscript"), 0);
        let out = fixture.run(&["status"]).out;
        let row = "1 event waits because the state file of its session cannot be written";
        assert_eq!(waiting_rows(&out).contains(&row), expected == 1, "{out}");
        assert_eq!(fixture.links(&commit).len(), 1);
    }
}

// REQ-QUERY-009: the whole of what is asked when nothing was recorded yet.
#[test]
fn an_empty_register_costs_one_question_per_repository() {
    let mut host = FakeHost::new();
    let store = "/code/.git/register/store.git";
    host.write_file_atomic(&format!("{store}/HEAD"), b"ref: refs/heads/main\n")
        .unwrap();
    let args = [
        "for-each-ref",
        "--format=%(objectname) %(objecttype)",
        "refs/register/ledge[r]",
    ];
    let config = [
        "config",
        "--get-regexp",
        "-z",
        r"^register\..*\.(share|fetch|commits)$",
    ];
    host.expect(Call::git(Repo::Code, &config, b""), printed(""));
    host.expect(Call::git(Repo::Store, &args, b""), printed(""));
    let mut machine = fake(host, Ok(layout()));
    let ran = run_on(&["status"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(row(&ran.out, "disk"), "21 bytes");
    assert!(machine.host.unexpected().is_empty());
    assert_eq!(machine.host.missing(), 0);
}

// REQ-STORE-003
#[test]
fn a_worktree_shows_the_same_register() {
    let fixture = Fixture::with_store("sha1");
    let tree = fixture.dir.at("tree");
    git(&fixture.code, &["worktree", "add", "-q", &tree, "side"]);
    assert_eq!(run_on(&["status"], real(&tree)), fixture.run(&["status"]));
}

// REQ-QUERY-009, REQ-INST-005: what may not be looked at is not taken for something that is not there.
#[test]
fn a_part_that_cannot_be_looked_at_is_a_failure() {
    let fixture = Fixture::with_store("sha1");
    let register = fixture.register();
    for name in [
        "/store.git",
        "/state/paused",
        "/events",
        "/events/failed",
        "/log",
        "/log.1",
        "",
    ] {
        let path = format!("{register}{name}");
        let mut machine = watched(real(&fixture.code));
        machine.refused = path.clone();
        let ran = run_on(&["status"], &mut machine);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{path}");
        let start =
            format!("gitregister: Cannot look at \"{path}\": permission denied (os error 13).");
        assert!(ran.err.starts_with(&start), "{}", ran.err);
    }
}

// REQ-QUERY-009: a file whose name is not known has a size that is not known.
#[test]
fn a_name_that_is_not_utf8_makes_the_disk_space_a_lower_bound() {
    let fixture = Fixture::with_store("sha1");
    let mut machine = watched(real(&fixture.code));
    machine.not_utf8 = fixture.register();
    let ran = run_on(&["status"], &mut machine);
    let exact = row(&fixture.run(&["status"]).out, "disk").to_string();
    assert_eq!(row(&ran.out, "disk"), format!("more than {exact}"));
}
