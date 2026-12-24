//! `private` and `allow`.

use std::fs;

use register_core::json::{Limits, parse};
use register_core::sync::{Parsed, State, StateFile};
use register_kernel::names::LEDGER_REF;

use crate::import::EXAMPLE;
use crate::make::{link, session, tombstone};
use crate::naming::two_alike;
use crate::plant::{self, file, ledger_format};
use crate::{Fixture, write};

/// A register that knows `codex:1` by a link, `codex:2` by a tombstone and `codex:3` by nothing.
fn fixture() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    let records = [link(1, 1, 0), tombstone(2, None)];
    let files = records.map(|record| file(record.path(), record.encode()));
    let files: Vec<_> = files.into_iter().chain([ledger_format()]).collect();
    let store = fixture.store();
    let id = plant::commit(&store, &files);
    plant::point(&store, LEDGER_REF, id.as_str());
    fixture
}

fn path(fixture: &Fixture, number: u64) -> String {
    let id = session(number).id().as_str().to_string();
    format!("{}/state/sharing/{id}", fixture.register())
}

fn state(fixture: &Fixture, number: u64) -> State {
    let bytes = fs::read(path(fixture, number)).unwrap();
    let Ok(Parsed::Known(file)) = StateFile::parse(&bytes) else {
        panic!("{}", String::from_utf8_lossy(&bytes));
    };
    file.state
}

// REQ-PRIV-004: each says what is now the case, the second time too, and the store is as it was.
#[test]
fn a_session_is_made_private_and_allowed_again() {
    let fixture = fixture();
    let head = plant_head(&fixture);
    for number in [1, 2] {
        let id = session(number).id().as_str()[..8].to_uppercase();
        let key = format!("codex:{number}");
        for name in [&key, &id] {
            let out = fixture.ok(&["private", name]);
            assert!(out.starts_with(&format!("{key} is private: ")), "{out}");
            assert_eq!(state(&fixture, number), State::Never);
            let before = fs::read(path(&fixture, number)).unwrap();
            let out = fixture.ok(&["private", name]);
            assert!(
                out.starts_with(&format!("{key} is private already: ")),
                "{out}"
            );
            assert_eq!(fs::read(path(&fixture, number)).unwrap(), before);

            let out = fixture.ok(&["allow", name]);
            assert!(
                out.starts_with(&format!("{key} may be shared when ")),
                "{out}"
            );
            assert_eq!(state(&fixture, number), State::Allow);
            let out = fixture.ok(&["allow", name]);
            assert!(
                out.starts_with(&format!("{key} may be shared already ")),
                "{out}"
            );
        }
    }
    assert_eq!(plant_head(&fixture), head);
}

fn plant_head(fixture: &Fixture) -> String {
    crate::git(fixture.store(), &["for-each-ref"])
}

// REQ-PRIV-004: a session that is not recorded, and a name that is none.
#[test]
fn an_unknown_session_is_refused() {
    let fixture = fixture();
    let id = session(3).id().as_str().to_string();
    for command in ["private", "allow"] {
        for name in ["codex:3", id.as_str(), &id[..8]] {
            let ran = fixture.run(&[command, name]);
            assert_eq!((ran.status, ran.out.as_str()), (1, ""), "{name}");
            let said = format!(
                "gitregister: no session '{name}' is recorded here, and nothing was changed. "
            );
            assert!(ran.err.starts_with(&said) && ran.err.contains("'gitregister sessions'"));
        }
        for name in ["codex", "abc", ""] {
            assert!(
                fixture
                    .refused(&[command, name])
                    .contains("does not name a session")
            );
        }
    }
    assert!(!fs::exists(format!("{}/state", fixture.register())).unwrap());

    // Nothing is recorded at all, and no register.
    let empty = Fixture::with_store("sha1");
    assert_eq!(empty.run(&["private", "codex:1"]).status, 1);
    assert_eq!(empty.run(&["private", &id]).status, 1);
    let none = Fixture::new("sha1");
    assert!(
        none.refused(&["private", "codex:1"])
            .contains("no register yet")
    );
    assert!(!fs::exists(none.register()).unwrap());
}

// REQ-PRIV-004, ARCHITECTURE section 7.5: digits that two sessions have name neither, one of them known by a link alone.
#[test]
fn digits_of_two_sessions_change_nothing() {
    let ([linked, purged], start) = two_alike();
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD", linked.as_str()]);
    fixture.add(vec![crate::recorded::tombstone(purged.as_str(), None)]);
    let said = fixture.refused(&["private", &start]);
    assert!(said.contains("the IDs of 2 sessions"), "{said}");
    assert!(!fs::exists(format!("{}/state", fixture.register())).unwrap());
    fixture.ok(&["private", linked.id().as_str()]);
}

// REQ-PRIV-004, ARCHITECTURE section 7.5: a register that is too large for its links to be read. A session that only a link
// may name is not said to be unknown.
#[test]
fn a_register_over_the_limits_says_what_it_cannot_know() {
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD", "codex:1"]);
    fixture.add(vec![crate::recorded::tombstone("codex:2", None)]);
    fixture.overfill();
    let id = session(1).id().as_str().to_string();
    for command in ["private", "allow"] {
        for name in ["codex:1", "my-agent:run_42", &id] {
            let said = fixture.refused(&[command, name]);
            assert!(
                said.contains("no captured or purged session has ")
                    && said.contains("the register is too large to look for it among the links"),
                "{said}"
            );
        }
        let said = fixture.refused(&[command, "codex:1"]);
        assert!(said.contains("the key 'codex:1'") && said.contains("'gitregister import'"));
    }
    assert!(!fs::exists(format!("{}/state", fixture.register())).unwrap());

    // An entry or a tombstone is found without the links, by the key and by the whole ID. The advice helps.
    fixture.imported(EXAMPLE);
    let captured = crate::recorded::key("my-agent:run_42");
    for key in [captured, session(2)] {
        let out = fixture.ok(&["private", key.as_str()]);
        assert!(out.starts_with(&format!("{} is private: ", key.as_str())));
        let out = fixture.ok(&["allow", key.id().as_str()]);
        assert!(out.starts_with(&format!("{} may be shared when ", key.as_str())));
    }
}

// REQ-PRIV-004: what a newer version wrote is not taken away, and what is damaged is written anew.
#[test]
fn a_file_that_cannot_be_read_counts_as_private() {
    let fixture = fixture();
    let newer = b"{\"at\":1,\"state\":\"team\",\"t\":\"sharing\",\"v\":2}";
    write(&path(&fixture, 1), newer);
    assert!(
        fixture
            .ok(&["private", "codex:1"])
            .contains("is private already")
    );
    assert!(
        fixture
            .refused(&["allow", "codex:1"])
            .contains("Update gitregister")
    );
    assert_eq!(fs::read(path(&fixture, 1)).unwrap(), newer);
    let damaged = b"damaged ".repeat(1000);
    for (command, state_after) in [("private", State::Never), ("allow", State::Allow)] {
        write(&path(&fixture, 1), &damaged);
        fixture.ok(&[command, "codex:1"]);
        assert_eq!(state(&fixture, 1), state_after);
    }
}

// FORMATS section 6: the time in the file is the one of the command, in seconds.
#[test]
fn the_file_says_when_it_was_decided() {
    let fixture = fixture();
    let now = || {
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        since.unwrap().as_secs()
    };
    let before = now();
    fixture.ok(&["private", "codex:1"]);
    let bytes = fs::read(path(&fixture, 1)).unwrap();
    let json = parse(&bytes, Limits::TRANSCRIPT_LINE).unwrap();
    let at = json.get("at").unwrap().as_u64().unwrap();
    assert!((before..=now()).contains(&at), "{at}");
}

// REQ-PRIV-004, REQ-NFR-007: records of a newer version can be about any session. One that is not found among those that
// can be read is not said to be unknown, and nothing is decided about it.
#[test]
fn a_session_that_only_newer_records_may_know_is_not_unknown() {
    let (head, known) = ("ab".repeat(20), session(1));
    let other = session(3).id().as_str().to_string();
    let newer = [
        (
            format!("sessions/{other}"),
            "{\"session\":\"codex:3\",\"t\":\"session\",\"v\":2}".to_string(),
        ),
        (
            format!("links/{head}"),
            format!("{{\"commit\":\"{head}\",\"t\":\"link\",\"v\":2}}"),
        ),
        (
            format!("notes/{head}"),
            "{\"t\":\"note\",\"v\":1}".to_string(),
        ),
    ];
    for (directory, record) in newer {
        let fixture = Fixture::with_store("sha1");
        fixture.ok(&["link", "HEAD", known.as_str()]);
        fixture.plant(&[(&directory, &record)]);
        let refs = plant_head(&fixture);
        for command in ["private", "allow"] {
            for name in ["codex:3", &other, &other[..8]] {
                let said = fixture.refused(&[command, name]);
                for part in [
                    name,
                    "written by a newer gitregister",
                    "nothing was changed",
                    "Update gitregister",
                ] {
                    assert!(said.contains(part), "{said}");
                }
                assert!(!said.contains("no session"), "{said}");
            }
        }
        assert!(!fs::exists(format!("{}/state/sharing", fixture.register())).unwrap());
        // What can be read is found as before.
        for name in [known.as_str(), &known.id().as_str()[..8]] {
            let out = fixture.ok(&["private", name]);
            assert!(out.starts_with("codex:1 is private"), "{out}");
        }
        assert_eq!(plant_head(&fixture), refs);
    }
}
