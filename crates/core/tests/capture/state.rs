//! The state file `captured/<session id>` and the name of the redaction rules.

use register_core::capture::{Captured, Rules, settled};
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
    }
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
        assert_eq!(Captured::parse(bytes.as_bytes()), Some(state));
    }
    let mut state = captured(None);
    state.path = "/a\0b".to_string();
    assert_eq!(state.encode(), None);
}

// REQ-STORE-007: a cache that is damaged counts as none.
#[test]
fn anything_else_is_no_state() {
    let good = String::from_utf8(captured(None).encode().unwrap()).unwrap();
    assert!(Captured::parse(good.as_bytes()).is_some());
    let snapshot = "5".repeat(64);
    for (from, to) in [
        ("\"captured\"", "\"other\""),
        ("\"v\":1", "\"v\":2"),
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
    // A time that is none leaves the rest of use, and the file is read.
    let timeless = good.replacen("1790000000123456789", "soon", 1);
    let timeless = Captured::parse(timeless.as_bytes()).unwrap();
    assert_eq!(timeless.modified, None);
    assert_eq!(Captured::parse(b""), None);
    assert_eq!(Captured::parse(b"[]"), None);
}

// REQ-CAPTURE-005: a file is known to be unchanged when its path, its size, its time and the rules are the same.
#[test]
fn a_file_is_the_same_when_all_that_is_known_of_it_is() {
    let built_in = rules(&[]);
    let state = captured(built_in.digest());
    let path = state.path.as_str();
    assert!(state.is_of(path, 6, MODIFIED, &built_in));
    assert!(!state.is_of("/other", 6, MODIFIED, &built_in));
    assert!(!state.is_of(path, 7, MODIFIED, &built_in));
    assert!(!state.is_of(path, 6, MODIFIED + 1, &built_in));
    let without_time = Captured {
        modified: None,
        ..state.clone()
    };
    assert!(!without_time.is_of(path, 6, MODIFIED, &built_in));
    assert!(!without_time.is_of(path, 6, 0, &built_in));
    let newer = Rules::new(&[], &[], "1.1").unwrap();
    assert!(!state.is_of(path, 6, MODIFIED, &newer));
    // Two sets of rules without a digest can be different ones.
    assert!(!captured(None).is_of(path, 6, MODIFIED, &rules(&["abcd"])));
    assert!(!captured(None).is_of(path, 6, MODIFIED, &built_in));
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
