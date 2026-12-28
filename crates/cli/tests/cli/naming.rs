//! Which session the start of an ID names (ARCHITECTURE section 7.5).

use register_core::ids::SessionKey;

use crate::disturbed::Disturbed;
use crate::machines::watched;
use crate::recorded::{key, linked, tombstone};
use crate::{Fixture, make, real, run_on};

const OTHER: &str = "codex:x";

/// Two sessions whose IDs have the same first eight digits, and these digits.
pub fn two_alike() -> ([SessionKey; 2], String) {
    // The first two that are alike among `codex:0`, `codex:1` and so on.
    let keys = [143_489, 203_769].map(make::session);
    let start = keys[0].id().as_str()[..8].to_string();
    assert!(keys[0] != keys[1] && keys[1].id().as_str().starts_with(&start));
    (keys, start)
}

// REQ-LINK-009, REQ-QUERY-005: whatever the ledger knows can be named by the ID that `sessions --json` gives, also what it
// knows from a link or a withdrawal alone.
#[test]
fn a_session_that_only_a_link_knows_is_named_by_its_id() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        fixture.ok(&["link", "HEAD", OTHER]);
        let list = fixture.run(&["sessions", "--json"]).json();
        let listed = &list.get("sessions").unwrap().as_array().unwrap()[0];
        let id = listed.get("id").unwrap().as_str().unwrap().to_string();
        assert_eq!(id, key(OTHER).id().as_str());
        for name in [&id[..], &id[..8]] {
            let out = fixture.ok(&["unlink", "HEAD", name]);
            assert!(out.starts_with("withdrawn  codex:x  from "), "{out}");
            // Now the pair is withdrawn, and nothing else names the session.
            let out = fixture.ok(&["link", "HEAD", name]);
            assert!(out.starts_with("linked again  codex:x  to "), "{out}");
        }
        let ran = fixture.run(&["transcript", &id[..8], "--json"]);
        let json = ran.json();
        let session = json.get("session").unwrap();
        assert_eq!(session.get("key").unwrap().as_str(), Some(OTHER));
        let state = json.get("transcript").unwrap().get("state").unwrap();
        assert_eq!((ran.status, state.as_str()), (2, Some("never captured")));
    }

    // A withdrawal in advance alone.
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["unlink", "HEAD", OTHER]);
    let start = key(OTHER).id().as_str()[..8].to_string();
    let out = fixture.ok(&["link", "HEAD~1", &start]);
    assert!(out.starts_with("linked  codex:x  to "), "{out}");
}

// REQ-LINK-009: a session that is captured has no precedence over one that is only linked or withdrawn.
#[test]
fn digits_of_a_captured_and_of_a_linked_session_name_none() {
    let ([captured, other], start) = two_alike();
    for command in ["link", "unlink"] {
        let fixture = Fixture::with_store("sha1");
        fixture.record(captured.as_str(), "A prompt", 1);
        assert!(fixture.ok(&["transcript", &start]).contains("A prompt"));
        fixture.ok(&[command, "HEAD", other.as_str()]);
        for arguments in [
            &["transcript", &start][..],
            &["link", "HEAD~1", &start],
            &["unlink", "HEAD", &start],
        ] {
            let refs = fixture.refs();
            let err = fixture.refused(arguments);
            assert!(err.contains("the IDs of 2 sessions"), "{err}");
            for one in [&captured, &other] {
                assert!(err.contains(one.as_str()), "{err}");
            }
            assert_eq!(fixture.refs(), refs);
        }
    }
}

/// An agent's own ID of a session, as most agents make them.
const OWN: &str = "3f9a0c1d-77aa-41d4-9c1e-0123456789ab";

// REQ-QUERY-010: what the agent shows to the person names the session in every command that takes one, whatever the ledger
// knows it by: a capture, a link or a tombstone.
#[test]
fn a_session_is_named_by_the_start_of_the_own_id_of_its_agent() {
    let fixture = Fixture::with_store("sha1");
    let captured = format!("claude-code:{OWN}");
    fixture.record(&captured, "A prompt", 1);
    fixture.ok(&["link", "HEAD", "codex:run_42_of_Monday"]);
    fixture.add(vec![tombstone("codex:0.9_purged-one", None)]);
    for (start, session) in [
        (OWN, captured.as_str()),
        (&OWN[..8], &captured),
        (&OWN[..13], &captured),
        ("run_42_o", "codex:run_42_of_Monday"),
        ("run_42_of_Monday", "codex:run_42_of_Monday"),
        ("0.9_purg", "codex:0.9_purged-one"),
    ] {
        let state = format!(
            "{}/state/sharing/{}",
            fixture.register(),
            key(session).id().as_str()
        );
        for (command, says) in [
            (&["private", start][..], format!("{session} is private: ")),
            (&["allow", start], format!("{session} may be shared ")),
            // It is linked again when an earlier name of the same session did it before.
            (&["link", "HEAD~1", start], format!("  {session}  to ")),
            (&["unlink", "HEAD~1", start], format!("  {session}  from ")),
        ] {
            let out = fixture.ok(command);
            assert!(out.contains(&says), "{command:?}: {out}");
        }
        assert!(std::fs::exists(state).unwrap());
    }
    assert!(fixture.ok(&["transcript", &OWN[..8]]).contains("A prompt"));
    // Seven characters are too few, letters are compared as they are, and only the start counts.
    for (name, says) in [
        (&OWN[..7], "does not name a session"),
        ("Run_42_of_Monday", "no session is recorded whose ID starts"),
        ("un_42_of_Monday", "no session is recorded whose ID starts"),
        (
            "run_42_of_Monday2",
            "no session is recorded whose ID starts",
        ),
        ("run_42 of", "does not name a session"),
        (&"r".repeat(129), "does not name a session"),
    ] {
        for command in [
            &["link", "HEAD", name][..],
            &["unlink", "HEAD", name],
            &["transcript", name],
        ] {
            let refs = fixture.refs();
            let err = fixture.refused(command);
            assert!(err.contains(says), "{err}");
            // Each sentence says all ways to name one.
            assert!(
                err.contains("key") && err.contains("agent's own ID") && err.contains("session ID"),
                "{err}"
            );
            assert_eq!(fixture.refs(), refs);
        }
    }
}

// REQ-QUERY-010: a name that fits the own IDs of two sessions, or the session ID of one and the own ID of another, names
// neither. The refusal has their keys, and nothing is changed.
#[test]
fn a_name_of_two_sessions_is_refused_with_their_keys() {
    let digits = key("codex:first").id().as_str()[..8].to_string();
    let own = format!("my-agent:{digits}-and-more");
    for (name, one, other) in [
        // Two agents have the same ID, and one agent has two that begin alike.
        (OWN, format!("codex:{OWN}"), format!("my-agent:{OWN}")),
        (
            "run_4242",
            "codex:run_4242".to_string(),
            "codex:run_42421".to_string(),
        ),
        (&digits, "codex:first".to_string(), own),
    ] {
        let fixture = Fixture::with_store("sha1");
        fixture.record(&one, "A prompt", 1);
        assert!(fixture.ok(&["transcript", name]).contains("A prompt"));
        fixture.ok(&["link", "HEAD", &other]);
        let before = fixture.everything();
        for command in [
            &["transcript", name][..],
            &["link", "HEAD~1", name],
            &["unlink", "HEAD", name],
            &["private", name],
            &["allow", name],
        ] {
            let err = fixture.refused(command);
            assert!(
                err.contains(&format!("'{name}' is the start of the IDs of 2 sessions: "))
                    && err.contains(&format!("{one} ("))
                    && err.contains(&format!("{other} (")),
                "{err}"
            );
            assert_eq!(fixture.everything(), before, "{command:?}");
        }
    }
}

// REQ-LINK-009, REQ-STORE-007: the digits are looked up again in each ledger that the record is planned for. Another writer
// brings a second session with the same digits before the first try is written.
#[test]
fn a_command_that_writes_looks_the_digits_up_in_every_attempt() {
    let ([one, two], start) = two_alike();
    let fixture = std::rc::Rc::new(Fixture::with_store("sha1"));
    fixture.add(vec![tombstone(one.as_str(), None)]);
    let head = fixture.id("HEAD");
    let mut machine = Disturbed::new(&fixture.code);
    machine.without_locks = true;
    let other = fixture.clone();
    let mut record = Some(linked(&head, two.as_str(), &["tool-commit"], None));
    machine.meanwhile = Some(Box::new(move || {
        if let Some(record) = record.take() {
            other.add(vec![record]);
        }
    }));
    let ran = run_on(&["link", "HEAD", &start], &mut machine);
    assert!(ran.err.contains("the IDs of 2 sessions"), "{ran:?}");
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert_eq!(fixture.ledger().len(), 2, "nothing was recorded");
}

// REQ-LINK-009, REQ-NFR-005: a key names a session without a look at the links of the ledger.
#[test]
fn a_key_costs_no_read_of_the_links() {
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD~1", OTHER]);
    let id = key(OTHER).id().as_str().to_string();
    for (name, is_read) in [(OTHER, false), (&id[..8], true)] {
        let mut machine = watched(real(&fixture.code));
        machine.without_locks = true;
        // The store is not written: the pair is linked already.
        assert_eq!(run_on(&["link", "HEAD~1", name], &mut machine).status, 0);
        let mut calls = machine.calls.iter();
        let found = calls.any(|call| call.contains("ls-tree -r "));
        assert_eq!(found, is_read, "{name} {:#?}", machine.calls);
    }
}

// REQ-LINK-009, REQ-STORE-001: digits that name nothing do not create a store.
#[test]
fn digits_without_a_store_are_refused_before_one_is_made() {
    let fixture = Fixture::new("sha1");
    let before = fixture.everything();
    for (command, says) in [
        (
            "link",
            "no session is recorded whose ID starts with '0123456789'",
        ),
        // It withdraws, and there is nothing to withdraw.
        ("unlink", "this repository has no register yet"),
    ] {
        let err = fixture.refused(&[command, "HEAD", "0123456789"]);
        assert!(err.contains(says), "{err}");
    }
    assert_eq!(fixture.everything(), before);
}
