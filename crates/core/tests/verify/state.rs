//! The state file `verified`, and what a file in `captured/` is worth.

use register_core::ids::CommitId;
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

/// The file with this value of `signed`.
fn with_signed(signed: &str) -> String {
    let id = "a".repeat(40);
    format!(r#"{{"commit":"{id}","signed":{signed},"t":"verified","v":1}}"#)
}

// REQ-LEDGER-003: the ledger commits of remotes whose signatures were accepted, sorted and without doubles.
#[test]
fn the_file_can_name_the_commits_with_accepted_signatures() {
    let (one, two) = ("1".repeat(40), "f".repeat(40));
    let bytes = with_signed(&format!(r#"["{one}","{two}"]"#));
    let StateFile::Known(verified) = Verified::parse(bytes.as_bytes()) else {
        panic!("{bytes}");
    };
    let signed: Vec<&str> = verified.signed.iter().map(CommitId::as_str).collect();
    assert_eq!(signed, [&one, &two]);
    assert_eq!(verified.encode().unwrap(), bytes.as_bytes());
}

// REQ-LEDGER-003: a member that cannot be read says that no signature is accepted yet. The commit beside it counts.
#[test]
fn a_damaged_list_of_signed_commits_is_an_empty_one() {
    let (one, two) = ("1".repeat(40), "f".repeat(40));
    let plain = Verified {
        commit: commit('a'),
        signed: Default::default(),
        signed_from: Default::default(),
    };
    for signed in [
        "[]".to_string(),
        "1".to_string(),
        "\"\"".to_string(),
        "{}".to_string(),
        "[1]".to_string(),
        format!(r#"["{one}",1]"#),
        format!(r#"["{one}","abc"]"#),
        format!(r#"["{two}","{one}"]"#),
        format!(r#"["{one}","{one}"]"#),
    ] {
        let read = Verified::parse(with_signed(&signed).as_bytes());
        assert_eq!(read, StateFile::Known(plain.clone()), "{signed}");
    }
    // An unknown key beside it is damage as before.
    let other = with_signed("[]").replace("\"signed\"", "\"n\":1,\"signed\"");
    assert_eq!(Verified::parse(other.as_bytes()), StateFile::Damaged);
}

// REQ-LEDGER-003: the note about the ledger is not lost because there are too many remotes for the file.
#[test]
fn more_signed_commits_than_the_file_takes_are_left_out() {
    let ids =
        |count: u64| (0..count).map(|number| CommitId::new(&format!("{number:064x}")).unwrap());
    let note = |count| Verified {
        commit: commit('a'),
        signed: ids(count).collect(),
        signed_from: Default::default(),
    };
    let read = |note: Verified| match Verified::parse(&note.encode().unwrap()) {
        StateFile::Known(read) => read,
        other => panic!("{other:?}"),
    };
    assert_eq!(read(note(900)), note(900));
    assert_eq!(read(note(1_000)), note(0));
    // The limit is one for both lists, and neither says anything without the other.
    let with_from = |signed, from: u64| Verified {
        signed_from: ids(from).collect(),
        ..note(signed)
    };
    assert_eq!(read(with_from(450, 450)), with_from(450, 450));
    assert_eq!(read(with_from(500, 500)), note(0));
    assert_eq!(read(with_from(0, 3)), note(0));
}

// REQ-LEDGER-006: what the accepted signatures were accepted without stands beside them. When it cannot be read, or when it is
// alone, no signature is accepted yet.
#[test]
fn the_file_can_name_the_commits_up_to_which_nothing_was_asked() {
    let (one, two) = ("1".repeat(40), "f".repeat(40));
    let with = |from: &str| {
        let signed = format!(r#"["{two}"],"signedFrom":{from}"#);
        with_signed(&signed)
    };
    let bytes = with(&format!(r#"["{one}","{two}"]"#));
    let StateFile::Known(verified) = Verified::parse(bytes.as_bytes()) else {
        panic!("{bytes}");
    };
    assert_eq!(verified.signed, [commit('f')].into());
    assert_eq!(verified.signed_from, [commit('1'), commit('f')].into());
    assert_eq!(verified.encode().unwrap(), bytes.as_bytes());

    let plain = Verified {
        commit: commit('a'),
        signed: Default::default(),
        signed_from: Default::default(),
    };
    let alone = with("[]").replace(&format!(r#""signed":["{two}"],"#), "");
    let alone = alone.replace("[]", &format!(r#"["{one}"]"#));
    for damaged in [
        with("1"),
        with("{}"),
        with(r#"["abc"]"#),
        with(&format!(r#"["{two}","{one}"]"#)),
        with(&format!(r#"["{one}","{one}"]"#)),
        with(&format!(r#"["{one}"]"#)).replace(&format!(r#"["{two}"]"#), "7"),
        alone,
    ] {
        let read = Verified::parse(damaged.as_bytes());
        assert_eq!(read, StateFile::Known(plain.clone()), "{damaged}");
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
        Reason::NothingNew.to_string(),
        Reason::NothingPublished.to_string(),
        Reason::NoSignatureProgram.to_string(),
        Reason::NoBoolean("register.sign").to_string(),
        Reason::NoConfiguration.to_string(),
        Reason::NotInLedger.to_string(),
        Reason::NoSignedFrom.to_string(),
    ];
    let mut distinct = words.to_vec();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), words.len());
    assert!(words.iter().all(|words| words.len() > 10));
    assert_eq!(Reason::NothingRecorded.to_string(), "nothing is recorded");
    assert_eq!(Reason::NotRequired.to_string(), "signing is not required");
    let words = Reason::NoBoolean("register.sign").to_string();
    assert!(words.contains("register.sign"), "{words}");
}
