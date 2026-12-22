//! The behaviour of `register_core::ids`, by example. The grammars themselves are tested in the kernel.

use register_core::ids::{CommitId, RecordId, SessionId, SessionKey, SnapshotId, Time};
use register_kernel::sha256;

const SHORT: &str = "3f786850e387550fdab836ed7e6dc881de23001b";
const LONG: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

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
