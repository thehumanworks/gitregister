//! The state file `verified`, and what a file in `captured/` is worth.

use register_core::verify::{Fault, Lost, Reason, StateFile, Verified, captured};

use crate::commit;

// REQ-LEDGER-003, FORMATS section 6
#[test]
fn the_file_has_one_form() {
    for id in ["a".repeat(40), "b".repeat(64)] {
        let bytes = format!(r#"{{"commit":"{id}","t":"verified","v":1}}"#);
        let StateFile::Known(verified) = Verified::parse(bytes.as_bytes()) else {
            panic!("{bytes}");
        };
        assert_eq!(verified.commit.as_str(), id);
        assert_eq!(verified.encode().unwrap(), bytes.as_bytes());
    }
}

// FORMATS section 6: what a newer version wrote is not damaged.
#[test]
fn a_file_is_known_or_newer_or_damaged() {
    let id = "a".repeat(40);
    let cases = [
        (
            format!(r#"{{"commit":"{id}","t":"verified","v":2}}"#),
            "newer",
        ),
        (r#"{"t":"other","v":1}"#.to_string(), "newer"),
        (r#"{"t":"verified","v":1}"#.to_string(), "damaged"),
        (
            format!(r#"{{"commit":"{id}","t":"verified","v":0}}"#),
            "damaged",
        ),
        (format!(r#"{{"commit":"{id}","v":1}}"#), "damaged"),
        (format!(r#"{{"commit":"{id}","t":"verified"}}"#), "damaged"),
        (r#"{"t":"Other","v":2}"#.to_string(), "damaged"),
        (
            format!(r#"{{"commit":"{id}","n":1,"t":"verified","v":1}}"#),
            "damaged",
        ),
        (
            r#"{"commit":"abc","t":"verified","v":1}"#.to_string(),
            "damaged",
        ),
        (
            format!(r#"{{"commit":"{id}","t":"verified","v":1}} "#),
            "damaged",
        ),
        (String::new(), "damaged"),
        ("[]".to_string(), "damaged"),
    ];
    for (bytes, expected) in cases {
        let word = match Verified::parse(bytes.as_bytes()) {
            StateFile::Known(_) => "known",
            StateFile::Newer => "newer",
            StateFile::Damaged => "damaged",
        };
        assert_eq!(word, expected, "{bytes}");
    }
}

// REQ-INST-006
#[test]
fn a_file_of_a_capture_is_judged_in_the_same_way() {
    let snapshot = "c".repeat(64);
    let good = format!(
        r#"{{"bytes":1,"path":"/x","plain":true,"snapshot":"{snapshot}","t":"captured","v":1}}"#
    );
    let StateFile::Known(known) = captured(good.as_bytes()) else {
        panic!("a good file");
    };
    assert_eq!(known.snapshot.as_str(), snapshot);
    // It is not damage, whatever else such a file says.
    let version = |good: &str| good.replace("\"v\":1", "\"v\":2");
    let without_path = good.replace("\"path\":\"/x\",", "");
    let of_type = good.replace("\"captured\"", "\"later\"");
    for newer in [version(&good), version(&without_path), of_type] {
        assert_eq!(captured(newer.as_bytes()), StateFile::Newer, "{newer}");
    }
    let of_another = good.replace("\"captured\"", "\"facts\"");
    for damaged in [
        &good[1..],
        &good.replace("bytes", "b"),
        "{damaged",
        &without_path,
        &of_another,
    ] {
        assert_eq!(captured(damaged.as_bytes()), StateFile::Damaged);
    }
}

// REQ-INST-005, REQ-NFR-006: the words name IDs, and each of them is there.
#[test]
fn the_words_say_what_is_wrong() {
    let parent = commit('d');
    let id = parent.as_str();
    for fault in [
        Fault::Removed(parent.clone()),
        Fault::Changed(parent.clone()),
        Fault::TypeChanged(parent.clone()),
    ] {
        assert!(fault.to_string().contains(id), "{fault}");
    }
    let words = [
        Fault::NoDifferences.to_string(),
        Fault::SessionCommit.to_string(),
        Fault::NoEntry.to_string(),
        Fault::Lost(Lost::Ref).to_string(),
        Fault::Lost(Lost::Missing).to_string(),
        Fault::Lost(Lost::TooLarge).to_string(),
        Fault::Lost(Lost::Kind).to_string(),
        Reason::NothingRecorded.to_string(),
        Reason::NoLedger.to_string(),
        Reason::NotRequired.to_string(),
        Reason::NoTranscript.to_string(),
        Reason::Newer.to_string(),
    ];
    let mut distinct = words.to_vec();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), words.len());
    assert!(words.iter().all(|words| words.len() > 10));
    assert_eq!(Reason::NothingRecorded.to_string(), "nothing is recorded");
    assert_eq!(Reason::NotRequired.to_string(), "signing is not required");
}
