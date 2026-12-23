//! The behaviour of `register_core::ids`, by example. The grammars themselves are tested in the kernel.

use register_core::ids::{CommitId, RecordId, SessionId, SessionKey, SnapshotId, Time};
use register_core::json::{self, Json, Limits};
use register_kernel::{names, sha256};

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/ids.json"
));

const SHORT: &str = "3f786850e387550fdab836ed7e6dc881de23001b";
const LONG: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

fn field<'a>(entry: &'a Json, key: &str) -> &'a str {
    entry.get(key).unwrap().as_str().unwrap()
}

// REQ-NFR-008, REQ-STORE-006, REQ-CAPTURE-010: the last key is that of a session which another one started.
#[test]
fn every_vector_is_judged_as_stated() {
    let file = json::parse(VECTORS.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
    let list = |name: &str| {
        let items = file.get(name).unwrap().as_array().unwrap();
        assert!(!items.is_empty(), "{name}");
        items
    };
    let texts = |name: &str| {
        let items = list(name).iter();
        items.map(|item| item.as_str().unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(list("sessions").len(), 4);
    for vector in list("sessions") {
        let text = field(vector, "session_key");
        let key = SessionKey::new(text).unwrap();
        let id = key.id().as_str();
        assert_eq!([key.provider(), ":", key.native()].concat(), text);
        assert_eq!(id, field(vector, "session_id"));
        let name = names::session_ref(id).unwrap();
        assert_eq!(name, field(vector, "session_ref"));
        let name = names::remote_session_ref("origin", id).unwrap();
        assert_eq!(name, field(vector, "remote_session_ref"));
    }
    for text in texts("invalid_session_keys") {
        assert_eq!(SessionKey::new(text), None, "{text:?}");
    }
    for (name, is_valid) in [("valid_commit_ids", true), ("invalid_commit_ids", false)] {
        for text in texts(name) {
            assert_eq!(CommitId::new(text).is_some(), is_valid, "{text:?}");
        }
    }
    for (name, is_valid) in [
        ("valid_remote_names", true),
        ("invalid_remote_names", false),
    ] {
        for text in texts(name) {
            assert_eq!(names::is_remote_name(text), is_valid, "{text:?}");
        }
    }
}

// REQ-NFR-008
#[test]
fn an_id_exists_only_for_text_of_its_grammar() {
    let upper = LONG.to_uppercase();
    let cases = [
        (LONG, true, true),
        (SHORT, true, false),
        (&LONG[..63], false, false),
        (&SHORT[..39], false, false),
        (upper.as_str(), false, false),
        ("", false, false),
    ];
    for (text, is_commit, is_hash) in cases {
        let commit = CommitId::new(text);
        assert_eq!(commit.is_some(), is_commit, "{text:?} as a commit ID");
        assert!(commit.iter().all(|id| id.as_str() == text));

        let hashes = [
            SessionId::new(text).map(|id| id.as_str().to_string()),
            RecordId::new(text).map(|id| id.as_str().to_string()),
            SnapshotId::new(text).map(|id| id.as_str().to_string()),
        ];
        let expected = is_hash.then(|| text.to_string());
        assert_eq!(hashes, [expected.clone(), expected.clone(), expected]);
    }
}

// REQ-LINK-002
#[test]
fn a_session_key_knows_its_provider_native_id_and_session_id() {
    let text = "claude-code:5f0c2a9e-7b1d";
    let key = SessionKey::new(text).unwrap();
    assert_eq!(key.as_str(), text);
    assert_eq!(key.provider(), "claude-code");
    assert_eq!(key.native(), "5f0c2a9e-7b1d");
    assert_eq!(key.id().as_str(), sha256::hex_digest(text.as_bytes()));

    for bad in [
        "",
        "claude-code",
        "claude-code:",
        ":x",
        "A:x",
        "a:x y",
        "a:b:c",
    ] {
        assert_eq!(SessionKey::new(bad), None, "{bad:?}");
    }
}

// REQ-NFR-008
#[test]
fn a_time_ends_at_the_limit_of_the_format() {
    assert_eq!(Time::new(0).map(Time::seconds), Some(0));
    assert_eq!(
        Time::new(99_999_999_999).map(Time::seconds),
        Some(99_999_999_999)
    );
    assert_eq!(Time::new(100_000_000_000), None);
}
