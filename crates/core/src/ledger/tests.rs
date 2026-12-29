//! What only a damaged ledger can show, which no public function builds.

use super::{Ledger, MergeError, Stored};
use crate::ids::{CommitId, SessionId, SessionKey, Time};
use crate::record::{Body, Record, Void};

fn damaged(files: &[(&str, &str)]) -> Ledger {
    let stored = |text: &str| Stored::Unknown {
        t: "note".to_string(),
        v: 1,
        key: None,
        bytes: text.as_bytes().to_vec(),
    };
    let records = files
        .iter()
        .map(|(path, text)| (path.to_string(), stored(text)));
    Ledger::of(records.collect())
}

// REQ-LEDGER-002
#[test]
fn a_merge_reports_the_first_path_with_two_contents() {
    let ours = damaged(&[("a", "1"), ("b", "2"), ("c", "3")]);
    let theirs = damaged(&[("a", "1"), ("b", "x"), ("c", "y")]);
    let conflict = MergeError::Conflict("b".to_string());
    assert_eq!(ours.merge(&theirs), Err(conflict.clone()));
    assert_eq!(theirs.merge(&ours), Err(conflict));
}

// REQ-LEDGER-001
#[test]
fn a_ledger_with_other_bytes_at_a_path_does_not_extend() {
    let parent = damaged(&[("a", "1"), ("b", "2"), ("c", "3")]);
    let changed = damaged(&[("a", "1"), ("b", "x"), ("c", "y"), ("d", "4")]);
    assert_eq!(changed.extends(&parent), Err("b".to_string()));
}

// REQ-NFR-008
#[test]
fn a_merge_error_shows_the_path_without_control_characters() {
    let shown = MergeError::Conflict("a\u{1b}[2J".to_string()).to_string();
    assert!(shown.contains(r"a\u{1b}[2J") && !shown.contains('\u{1b}'));
    assert!(shown.contains("git register verify"), "{shown}");
    let path = "a/`git register verify`";
    let conflict = MergeError::Conflict(path.to_string());
    let message = conflict.for_program("gitregister").to_string();
    assert!(message.contains(path) && message.ends_with("`gitregister verify`"));
    assert!(MergeError::Unsorted.to_string().contains("report"));
}

// REQ-NFR-007: whatever way a ledger was made, it knows what its records of unknown format are about.
#[test]
fn the_keys_of_records_of_unknown_format_survive_an_insert_and_a_merge() {
    let of = |digit: &str| CommitId::new(&digit.repeat(40)).unwrap();
    let session = SessionId::new(&"cd".repeat(32)).unwrap();
    let id = "0".repeat(64);
    let path = |class: &str, key: &str| format!("{class}/{}/{key}/{id}", &key[..2]);
    let (one, two) = (
        path("notes", of("a").as_str()),
        path("links", of("b").as_str()),
    );
    let about_session = path("zeta", session.as_str());
    let ours = damaged(&[(&one, "1")]);
    let theirs = damaged(&[(&two, "2"), (&about_session, "3")]);
    let commits = |ledger: &Ledger| {
        assert!(ledger.has_unknown_keys());
        let known = ["a", "b", "c"].map(|digit| ledger.has_unknown_format_of_commit(&of(digit)));
        (known, ledger.has_unknown_format_of_session(&session))
    };
    assert_eq!(commits(&ours), ([true, false, false], false));
    assert_eq!(commits(&theirs), ([false, true, false], true));
    let mut both = ours.merge(&theirs).unwrap();
    assert_eq!(commits(&both), ([true, true, false], true));
    // A record that this version understands is none of them.
    let key = SessionKey::new("codex:a").unwrap();
    let void = Void::new(of("c"), key, Time::new(1).unwrap());
    let record = Record::new(Body::Void(void)).unwrap();
    let mut known_only = Ledger::new();
    assert!(!known_only.has_unknown_keys());
    assert!(known_only.insert(record.clone()));
    assert!(!known_only.has_unknown_keys());
    assert!(both.insert(record));
    assert_eq!(commits(&both), ([true, true, false], true));
    let rebuilt = Ledger::new().merge(&both).unwrap();
    assert_eq!(rebuilt, both);
}
