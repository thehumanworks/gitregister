//! `status`.

use std::fs;

use register_core::json::Json;
use register_host::fake::{Call, FakeHost};
use register_host::{Applied, Host, Locked, Repo, Store};
use register_kernel::names::LEDGER_REF;

use crate::machines::{fake, layout, printed, watched};
use crate::make::{adding, entry, link, redacted, session, snapshot, void};
use crate::{Fixture, git, plant, real, row, run_on, write};

fn member<'a>(json: &'a Json, path: &str) -> &'a Json {
    path.split('.').fold(json, |json, name| {
        json.get(name)
            .unwrap_or_else(|| panic!("no {path} in {json:?}"))
    })
}

fn number(json: &Json, path: &str) -> u64 {
    member(json, path).as_u64().unwrap()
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
        "store         absent (run 'gitregister init')\n\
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
         \"recorded\":{\"sessions\":0,\"sessionsWithoutTranscript\":0,\"links\":0,\"withdrawn\":0,\"newerFormat\":0,\"recordsNotOpened\":0,\"lowerBounds\":[]},\
         \"waiting\":{\"events\":0,\"failed\":0,\"lowerBounds\":[]},\"lastFailure\":null,\"disk\":{\"bytes\":0,\"lowerBounds\":[]}}\n"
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
        for name in ["events/1", "events/2", "events/failed/3"] {
            write(&format!("{register}/{name}"), b"{\"prompt\":\"secret\"}");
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
    assert_eq!(row(&ran.out, "recorded"), "cannot be counted, see below");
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

// REQ-QUERY-009
#[test]
fn a_store_that_is_no_repository_is_said_to_be_damaged() {
    let fixture = Fixture::new("sha1");
    fs::create_dir_all(format!("{}/HEAD", fixture.store())).unwrap();
    write(&format!("{}/config", fixture.store()), b"");
    let ran = fixture.run(&["status"]);
    assert_eq!(ran.status, 0);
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
    assert!(!machine.calls.iter().any(|call| call.contains("lock")));
}

// REQ-QUERY-009: a number that is not known to be complete says so.
#[test]
fn a_directory_with_too_many_events_is_a_lower_bound() {
    let mut host = FakeHost::new();
    let register = "/code/.git/register";
    for number in 0..=register_host::MAX_DIR_ENTRIES {
        host.append(&format!("{register}/events/{number}"), b"")
            .unwrap();
    }
    let ran = run_on(&["status"], &mut fake(host, Ok(layout())));
    assert_eq!(
        row(&ran.out, "waiting"),
        "at least 100,000 events, 0 failed"
    );
    assert_eq!(row(&ran.out, "disk"), "more than 0 bytes");
}

// REQ-QUERY-009: the whole of what is asked when nothing was recorded yet.
#[test]
fn an_empty_register_costs_one_question() {
    let mut host = FakeHost::new();
    let store = "/code/.git/register/store.git";
    host.append(&format!("{store}/HEAD"), b"ref: refs/heads/main\n")
        .unwrap();
    let args = [
        "for-each-ref",
        "--format=%(objectname) %(objecttype)",
        LEDGER_REF,
    ];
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
