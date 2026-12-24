//! The state file `captured/<session id>` and the name of the redaction rules.

use register_core::capture::{Captured, Now, Part, Rules, settled};
use register_core::drain::Parsed;
use register_core::ids::SnapshotId;

use crate::world::{SECOND, rules};

const MODIFIED: u64 = 1_790_000_000_123_456_789;

fn captured(rules: Option<&str>) -> Captured {
    Captured {
        path: "/home/me/\"run\".jsonl".to_string(),
        bytes: 6,
        modified: Some(MODIFIED),
        rules: rules.map(str::to_string),
        snapshot: SnapshotId::new(&"5".repeat(64)).unwrap(),
        plain: true,
        parts: Vec::new(),
    }
}

/// The capture of a thread of three files.
fn of_three(rules: Option<&str>) -> Captured {
    let part = |path: &str, bytes, modified| Part {
        path: path.to_string(),
        bytes,
        modified,
    };
    Captured {
        parts: vec![part("/z", 7, Some(MODIFIED + 1)), part("/a", 8, None)],
        ..captured(rules)
    }
}

/// How the files of a capture are when nothing has happened to them.
fn now(state: &Captured) -> Vec<Now<'_>> {
    let first = [(&state.path, state.bytes, state.modified)].into_iter();
    let parts = state.parts.iter();
    let files = first.chain(parts.map(|part| (&part.path, part.bytes, part.modified)));
    files
        .map(|(path, bytes, modified)| Now {
            path,
            bytes,
            modified,
        })
        .collect()
}

// REQ-STORE-007: the exact bytes, which a later version has to read.
#[test]
fn the_file_has_these_bytes() {
    let digest = "a".repeat(64);
    let snapshot = "5".repeat(64);
    let expected = |modified: &str, plain: bool, rules: &str| {
        format!(
            "{{\"bytes\":6,{modified}\"path\":\"/home/me/\\\"run\\\".jsonl\",\"plain\":{plain},{rules}\"snapshot\":\"{snapshot}\",\"t\":\"captured\",\"v\":1}}"
        )
    };
    let modified = "\"modified\":\"1790000000123456789\",";
    let with = format!("\"rules\":\"{digest}\",");
    let with_little = Captured {
        modified: None,
        plain: false,
        ..captured(None)
    };
    for (state, bytes) in [
        (captured(Some(&digest)), expected(modified, true, &with)),
        (captured(None), expected(modified, true, "")),
        (with_little, expected("", false, "")),
    ] {
        assert_eq!(state.encode().unwrap(), bytes.as_bytes());
        assert_eq!(
            Captured::parse(bytes.as_bytes()),
            Some(Parsed::Known(state))
        );
    }
    let mut state = captured(None);
    state.path = "/a\0b".to_string();
    assert_eq!(state.encode(), None);

    // Of a thread of several files each file has its keys, and the first one has those that the only one has.
    let parts = "[{\"bytes\":7,\"modified\":\"1790000000123456790\",\"path\":\"/z\"},{\"bytes\":8,\"path\":\"/a\"}]";
    let bytes = expected(modified, true, "");
    let bytes = bytes.replace("\"path\"", &format!("\"parts\":{parts},\"path\""));
    let state = of_three(None);
    assert_eq!(state.encode().unwrap(), bytes.as_bytes());
    let parsed = Captured::parse(bytes.as_bytes());
    assert_eq!(parsed, Some(Parsed::Known(state)));
}

// REQ-STORE-007: a cache that is damaged counts as none.
#[test]
fn anything_else_is_no_state() {
    let good = String::from_utf8(captured(None).encode().unwrap()).unwrap();
    assert!(Captured::parse(good.as_bytes()).is_some());
    let snapshot = "5".repeat(64);
    for (from, to) in [
        ("\"captured\"", "\"facts\""),
        ("\"captured\"", "\"No type\""),
        ("\"v\":1", "\"v\":0"),
        ("\"v\":1", "\"v\":\"1\""),
        (",\"v\":1", ""),
        ("\"bytes\":6", "\"bytes\":\"6\""),
        ("\"bytes\":6,", ""),
        ("\"path\"", "\"patx\""),
        ("\"plain\":true,", ""),
        ("\"plain\":true", "\"plain\":\"true\""),
        (snapshot.as_str(), "555"),
        ("\"snapshot\"", "\"snapshox\""),
        ("{", " {"),
    ] {
        let bad = good.replacen(from, to, 1);
        assert_ne!(bad, good, "{from}");
        assert_eq!(Captured::parse(bad.as_bytes()), None, "{bad}");
    }
    let good = String::from_utf8(of_three(None).encode().unwrap()).unwrap();
    for (from, to) in [
        ("\"bytes\":7", "\"bytes\":\"7\""),
        ("\"bytes\":8,", ""),
        ("\"path\":\"/a\"", "\"path\":1"),
        ("{\"bytes\":8,\"path\":\"/a\"}", "\"/a\""),
        (":[{", ":{\"a\":[{"),
    ] {
        let mut bad = good.replacen(from, to, 1);
        if from == ":[{" {
            bad = bad.replacen("}]", "}]}", 1);
        }
        assert_ne!(bad, good, "{from}");
        assert_eq!(Captured::parse(bad.as_bytes()), None, "{bad}");
    }
    let good = String::from_utf8(captured(None).encode().unwrap()).unwrap();
    // A time that is none leaves the rest of use, and the file is read.
    let timeless = good.replacen("1790000000123456789", "soon", 1);
    let Some(Parsed::Known(timeless)) = Captured::parse(timeless.as_bytes()) else {
        panic!("{timeless}");
    };
    assert_eq!(timeless.modified, None);
    assert_eq!(Captured::parse(b""), None);
    assert_eq!(Captured::parse(b"[]"), None);
}

// REQ-NFR-007: a file of a newer version is told apart from a damaged one, whatever else it says.
#[test]
fn a_newer_state_is_known_as_one() {
    let good = String::from_utf8(captured(None).encode().unwrap()).unwrap();
    for (from, to) in [
        ("\"v\":1", "\"v\":2"),
        ("\"captured\"", "\"later\""),
        ("\"plain\":true,\"snapshot\"", "\"snapshots\""),
    ] {
        let newer = good.replacen(from, to, 1).replace("\"v\":1", "\"v\":2");
        assert_ne!(newer, good, "{from}");
        assert_eq!(Captured::parse(newer.as_bytes()), Some(Parsed::Newer));
    }
    let other_type = good.replacen("\"captured\"", "\"later\"", 1);
    assert_eq!(Captured::parse(other_type.as_bytes()), Some(Parsed::Newer));
}

// REQ-CAPTURE-005: a file is known to be unchanged when its path, its size, its time and the rules are the same.
#[test]
fn a_file_is_the_same_when_all_that_is_known_of_it_is() {
    let built_in = rules(&[]);
    let state = captured(built_in.digest());
    let now = Now {
        path: &state.path,
        bytes: 6,
        modified: Some(MODIFIED),
    };
    assert!(state.is_of(&[now], &built_in));
    let other_time = |modified| Now { modified, ..now };
    let changed = [
        Now {
            path: "/other",
            ..now
        },
        Now { bytes: 7, ..now },
        other_time(Some(MODIFIED + 1)),
    ];
    for other in changed {
        assert!(!state.is_of(&[other], &built_in), "{other:?}");
        assert!(state.has_changed(&[other]), "{other:?}");
    }
    assert!(!state.is_of(&[other_time(None)], &built_in));
    let without_time = Captured {
        modified: None,
        ..state.clone()
    };
    for modified in [Some(MODIFIED), Some(0), None] {
        assert!(!without_time.is_of(&[other_time(modified)], &built_in));
        // It is read once more when somebody asks, but nothing says that it grew.
        assert!(!without_time.has_changed(&[other_time(modified)]));
    }
    assert!(without_time.has_changed(&[Now { bytes: 7, ..now }]));
    let newer = Rules::new(&[], &[], "1.1").unwrap();
    assert!(!state.is_of(&[now], &newer));
    // Two sets of rules without a digest can be different ones.
    assert!(!captured(None).is_of(&[now], &rules(&["abcd"])));
    assert!(!captured(None).is_of(&[now], &built_in));
}

// REQ-CAPTURE-005, REQ-NFR-004: a thread of several files is unchanged only when every file is.
#[test]
fn a_thread_is_the_same_when_every_file_of_it_is() {
    let built_in = rules(&[]);
    let mut state = of_three(built_in.digest());
    // One whose time says nothing is read each time.
    assert!(!state.is_of(&now(&state), &built_in));
    assert!(!state.has_changed(&now(&state)));
    state.parts[1].modified = Some(5);
    let same = now(&state);
    // The order in which they are joined is known only after reading them. The first is the first all the same.
    for (order, is_same) in [
        ([0, 1, 2], true),
        ([0, 2, 1], true),
        ([1, 0, 2], false),
        ([2, 1, 0], false),
    ] {
        let files = order.map(|index| same[index]);
        assert_eq!(state.is_of(&files, &built_in), is_same, "{order:?}");
        assert_eq!(state.has_changed(&files), !is_same, "{order:?}");
    }
    for index in 0..3 {
        let changed = |change: fn(&mut Now<'_>)| {
            let mut files = same.clone();
            change(&mut files[index]);
            files
        };
        for files in [
            changed(|file| file.path = "/other"),
            changed(|file| file.bytes += 1),
            changed(|file| file.modified = Some(9)),
            [&same[..index], &same[index + 1..]].concat(),
            [&same[..], &same[index..=index]].concat(),
        ] {
            assert!(!state.is_of(&files, &built_in), "{files:?}");
            assert!(state.has_changed(&files), "{files:?}");
        }
    }
    // Neither is a thread of which one more file was found since, nor one of which none is left.
    let alone = captured(built_in.digest());
    assert!(!alone.is_of(&same, &built_in));
    assert!(!state.is_of(&same[..1], &built_in));
    assert!(!state.is_of(&[], &built_in) && state.has_changed(&[]));
}

// REQ-CAPTURE-005, ARCHITECTURE section 5.3: a file that was changed less than two seconds before it was read can be
// changed again without another time, so its time says nothing.
#[test]
fn a_time_counts_once_it_is_two_seconds_old() {
    let at = MODIFIED;
    for (now, expected) in [
        (at + 2 * SECOND, Some(at)),
        (at + 9 * SECOND, Some(at)),
        (at + 2 * SECOND - 1, None),
        (at, None),
        // The clock is wrong, or the time of the file is.
        (at - 1, None),
        (at - 9 * SECOND, None),
        (0, None),
    ] {
        assert_eq!(settled(at, now), expected, "{now}");
    }
    assert_eq!(settled(u64::MAX, u64::MAX), None);
    assert_eq!(settled(u64::MAX - 1, 5), None);
    // This stands for every time before 1970, so it does not tell two of them apart.
    assert_eq!(settled(0, at), None);
    assert_eq!(settled(1, at), Some(1));
}

// REQ-NFR-006, REQ-REDACT-003: a digest of a short secret would let somebody guess it, so there is none.
#[test]
fn rules_with_secrets_of_the_user_have_no_digest() {
    assert!(rules(&[]).digest().is_some());
    assert_eq!(rules(&["abcd"]).digest(), None);
    let env = Rules::new(&[], &["abcd".to_string()], "1.0").unwrap();
    assert_eq!(env.digest(), None);
    assert!(!format!("{env:?}").contains("abcd"));
    assert!(Rules::new(&["abc".to_string()], &[], "1.0").is_err());
}
