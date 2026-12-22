//! The behaviour of `register_kernel::names` (kernel property K6 of ARCHITECTURE section 8.3), by example.

use register_kernel::hex;
use register_kernel::names::*;

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/ids.txt"
));

const SHORT: &str = "3f786850e387550fdab836ed7e6dc881de23001b";
const LONG: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
const RECORD: &str = "8e8adbe57ca2d82cecfa88518678045e9c0a81a5244dda1cab3c1e494313d8e2";

/// The fields after `kind` of each vector of that kind.
fn vectors(kind: &str) -> Vec<Vec<&'static str>> {
    VECTORS
        .lines()
        .map(|line| line.split(' ').collect::<Vec<_>>())
        .filter(|fields| fields[0] == kind)
        .map(|fields| fields[1..].to_vec())
        .collect()
}

/// The text of a field that is written as hex, or as `-` when it is empty.
fn unhex(field: &str) -> String {
    let digits = if field == "-" { "" } else { field };
    String::from_utf8(hex::decode(digits).unwrap()).unwrap()
}

// REQ-STORE-006, REQ-NFR-008
#[test]
fn every_vector_line_has_a_known_kind() {
    let known = [
        ("session", 3),
        ("bad-session", 13),
        ("commit", 2),
        ("bad-commit", 8),
        ("remote", 7),
        ("bad-remote", 20),
    ];
    for (kind, count) in known {
        assert_eq!(vectors(kind).len(), count, "{kind} vectors read");
    }
    let lines = VECTORS.lines().filter(|line| !line.starts_with('#'));
    assert_eq!(lines.count(), known.iter().map(|(_, count)| count).sum());
}

// REQ-STORE-006, REQ-NFR-008
#[test]
fn session_vectors_give_their_id_and_ref() {
    for fields in vectors("session") {
        let key = unhex(fields[0]);
        let (provider, native) = split_session_key(&key).unwrap();
        assert_eq!(format!("{provider}:{native}"), key);
        assert_eq!(session_id(&key).as_deref(), Some(fields[1]), "{key}");
        assert_eq!(session_ref(fields[1]).as_deref(), Some(fields[2]), "{key}");
        assert_eq!(parse_session_ref(fields[2]), Some(fields[1]), "{key}");
    }
    for fields in vectors("bad-session") {
        let key = unhex(fields[0]);
        assert_eq!(split_session_key(&key), None, "{key:?}");
        assert_eq!(session_id(&key), None, "{key:?}");
    }
}

// REQ-NFR-008
#[test]
fn commit_vectors_are_judged_as_stated() {
    for fields in vectors("commit") {
        assert!(is_commit_id(fields[0]), "{}", fields[0]);
    }
    for fields in vectors("bad-commit") {
        let id = unhex(fields[0]);
        assert!(!is_commit_id(&id), "{id:?}");
    }
}

// REQ-NFR-008
#[test]
fn remote_vectors_are_judged_as_stated() {
    for fields in vectors("remote") {
        let name = fields[0];
        assert!(is_remote_name(name), "{name}");
        let ledger = format!("refs/register/remotes/{name}/ledger");
        assert_eq!(remote_ledger_ref(name), Some(ledger));
        let session = format!("refs/register/remotes/{name}/sessions/9f/{LONG}");
        assert_eq!(
            remote_session_ref(name, LONG).as_ref(),
            Some(&session),
            "{name}"
        );
        assert_eq!(parse_remote_session_ref(name, &session), Some(LONG));
    }
    for fields in vectors("bad-remote") {
        let name = unhex(fields[0]);
        assert!(!is_remote_name(&name), "{name:?}");
        assert_eq!(remote_ledger_ref(&name), None, "{name:?}");
        assert_eq!(remote_session_ref(&name, LONG), None, "{name:?}");
        let session = format!("refs/register/remotes/{name}/sessions/9f/{LONG}");
        assert_eq!(
            parse_remote_session_ref(&name, &session),
            None,
            "{session:?}"
        );
    }
}

// REQ-NFR-008
#[test]
fn validators_accept_exactly_their_grammar() {
    type Case = (fn(&str) -> bool, &'static str, String, bool);
    let case = |check, name, text: &str, expected| -> Case { (check, name, text.into(), expected) };
    let cases = [
        case(is_hash_id, "hash", LONG, true),
        case(is_hash_id, "hash", SHORT, false),
        case(is_hash_id, "hash", &LONG.to_uppercase(), false),
        case(is_hash_id, "hash", &LONG[1..], false),
        case(is_hash_id, "hash", "", false),
        case(is_provider, "provider", "", false),
        case(is_provider, "provider", "a", true),
        case(is_provider, "provider", "7", true),
        case(is_provider, "provider", "-", false),
        case(is_provider, "provider", "claude-code", true),
        case(is_provider, "provider", "a--b", true),
        case(is_provider, "provider", "-a", false),
        case(is_provider, "provider", "a-", false),
        case(is_provider, "provider", "a_b", false),
        case(is_provider, "provider", "Ab", false),
        case(is_provider, "provider", &"a".repeat(32), true),
        case(is_provider, "provider", &"a".repeat(33), false),
        case(is_native_id, "native", "", false),
        case(is_native_id, "native", "aZ09._-", true),
        case(is_native_id, "native", "-x", true),
        case(is_native_id, "native", "a:b", false),
        case(is_native_id, "native", "a/b", false),
        case(is_native_id, "native", "é", false),
        case(is_native_id, "native", &"x".repeat(128), true),
        case(is_native_id, "native", &"x".repeat(129), false),
        case(is_class, "class", "", false),
        case(is_class, "class", "links", true),
        case(is_class, "class", "Links", false),
        case(is_class, "class", "a1", false),
        case(is_class, "class", "a-b", false),
        case(is_class, "class", &"z".repeat(16), true),
        case(is_class, "class", &"z".repeat(17), false),
    ];
    for (check, name, text, expected) in cases {
        assert_eq!(check(&text), expected, "{name}: {text:?}");
    }
}

// REQ-STORE-006
#[test]
fn the_fixed_names_are_those_of_the_format() {
    assert_eq!(LEDGER_REF, "refs/register/ledger");
    assert_eq!(LEDGER_FORMAT, b"gitregister-ledger 1\n");
    assert_eq!(SESSION_FORMAT, b"gitregister-session 1\n");
    assert_eq!(FORMAT_PATH, "format");
    assert_eq!(parse_ledger_path(FORMAT_PATH), None);
    assert_eq!(parse_session_path(FORMAT_PATH), None);
}

// REQ-STORE-006
#[test]
fn paths_are_those_of_the_format() {
    let ledger = [
        (
            LedgerPath::Link {
                commit: SHORT,
                record: RECORD,
            },
            format!("links/3f/{SHORT}/{RECORD}"),
        ),
        (
            LedgerPath::Void {
                commit: LONG,
                record: RECORD,
            },
            format!("voids/9f/{LONG}/{RECORD}"),
        ),
        (
            LedgerPath::Session {
                session: LONG,
                record: RECORD,
            },
            format!("sessions/9f/{LONG}/{RECORD}"),
        ),
        (
            LedgerPath::Tombstone {
                session: LONG,
                record: RECORD,
            },
            format!("tombstones/9f/{LONG}/{RECORD}"),
        ),
    ];
    for (path, text) in ledger {
        assert_eq!(ledger_path(path).as_ref(), Some(&text));
        assert_eq!(parse_ledger_path(&text), Some(path));
    }
    let session = [
        (
            SessionPath::Manifest { snapshot: LONG },
            format!("snapshots/{LONG}/manifest"),
        ),
        (
            SessionPath::Transcript { snapshot: LONG },
            format!("snapshots/{LONG}/transcript"),
        ),
    ];
    for (path, text) in session {
        assert_eq!(session_path(path).as_ref(), Some(&text));
        assert_eq!(parse_session_path(&text), Some(path));
    }
}

// REQ-NFR-008, REQ-STORE-006
#[test]
fn builders_refuse_every_invalid_part() {
    let upper = LONG.to_uppercase();
    let long = format!("{LONG}0");
    let climbing = format!("../{}", &LONG[3..]);
    // As long as an ID, so that only the check of each character refuses it.
    assert_eq!(climbing.len(), LONG.len());
    let option = format!("-{}", &LONG[1..]);
    for bad in [
        "",
        "9f",
        &LONG[1..],
        &long,
        &upper,
        &climbing,
        &option,
        "../x",
    ] {
        assert_eq!(session_ref(bad), None, "{bad}");
        assert_eq!(remote_session_ref("origin", bad), None, "{bad}");
        for path in [
            LedgerPath::Link {
                commit: bad,
                record: RECORD,
            },
            LedgerPath::Link {
                commit: SHORT,
                record: bad,
            },
            LedgerPath::Void {
                commit: bad,
                record: RECORD,
            },
            LedgerPath::Void {
                commit: SHORT,
                record: bad,
            },
            LedgerPath::Session {
                session: bad,
                record: RECORD,
            },
            LedgerPath::Session {
                session: LONG,
                record: bad,
            },
            LedgerPath::Tombstone {
                session: bad,
                record: RECORD,
            },
            LedgerPath::Tombstone {
                session: LONG,
                record: bad,
            },
        ] {
            assert_eq!(ledger_path(path), None, "{path:?}");
        }
        for path in [
            SessionPath::Manifest { snapshot: bad },
            SessionPath::Transcript { snapshot: bad },
        ] {
            assert_eq!(session_path(path), None, "{path:?}");
        }
    }
    // A commit ID of 40 digits is no session ID, snapshot ID or record ID.
    for path in [
        LedgerPath::Session {
            session: SHORT,
            record: RECORD,
        },
        LedgerPath::Tombstone {
            session: SHORT,
            record: RECORD,
        },
        LedgerPath::Link {
            commit: SHORT,
            record: SHORT,
        },
    ] {
        assert_eq!(ledger_path(path), None, "{path:?}");
    }
    assert_eq!(session_ref(SHORT), None);
    assert_eq!(
        session_path(SessionPath::Manifest { snapshot: SHORT }),
        None
    );
}

// REQ-NFR-008, REQ-STORE-006
#[test]
fn parsers_refuse_what_no_builder_writes() {
    for path in [
        String::new(),
        format!("links/3e/{SHORT}/{RECORD}"),
        format!("links/3f7/{SHORT}/{RECORD}"),
        format!("links/3/{SHORT}/{RECORD}"),
        format!("links//{SHORT}/{RECORD}"),
        format!("links/{SHORT}/{RECORD}"),
        format!("/links/3f/{SHORT}/{RECORD}"),
        format!("links/3f/{SHORT}/{RECORD}/"),
        format!("links/3f/{SHORT}/{RECORD}\n"),
        format!("links/3f/{SHORT}/{RECORD}/{RECORD}"),
        format!("links/3f/{SHORT}"),
        format!("links/3f/{SHORT}/{SHORT}"),
        format!("sessions/3f/{SHORT}/{RECORD}"),
        format!("tombstones/3f/{SHORT}/{RECORD}"),
        format!("notes/3f/{SHORT}/{RECORD}"),
        format!("Links/3f/{SHORT}/{RECORD}"),
    ] {
        assert_eq!(parse_ledger_path(&path), None, "{path:?}");
    }
    for path in [
        String::new(),
        format!("snapshots/{LONG}"),
        format!("snapshots/{LONG}/"),
        format!("snapshots/{LONG}/other"),
        format!("snapshots/{LONG}/manifest/"),
        format!("snapshots/{LONG}/manifest2"),
        format!("snapshots/{SHORT}/manifest"),
        format!("snapshots/9f/{LONG}/manifest"),
        format!("/snapshots/{LONG}/transcript"),
        format!("snapshot/{LONG}/transcript"),
    ] {
        assert_eq!(parse_session_path(&path), None, "{path:?}");
    }
    for name in [
        LEDGER_REF.to_string(),
        format!("refs/register/sessions/9e/{LONG}"),
        format!("refs/register/sessions/{LONG}"),
        format!("refs/register/sessions/9f/{LONG}/x"),
        format!("refs/register/sessions/3f/{SHORT}"),
        format!("refs/register/remotes/origin/sessions/9f/{LONG}"),
        format!("register/sessions/9f/{LONG}"),
    ] {
        assert_eq!(parse_session_ref(&name), None, "{name:?}");
    }
    for name in [
        format!("refs/register/sessions/9f/{LONG}"),
        format!("refs/register/remotes/other/sessions/9f/{LONG}"),
        format!("refs/register/remotes/origin2/sessions/9f/{LONG}"),
        format!("refs/register/remotes/origin/sessions/9e/{LONG}"),
        "refs/register/remotes/origin/ledger".to_string(),
    ] {
        assert_eq!(parse_remote_session_ref("origin", &name), None, "{name:?}");
    }
}

// REQ-STORE-006, REQ-NFR-008
#[test]
fn record_paths_of_any_class_are_read() {
    let short = format!("ab{}", &SHORT[2..]);
    let long = format!("ab{}", &LONG[2..]);
    for key in [&short, &long] {
        let path = format!("notes/ab/{key}/{RECORD}");
        let expected = RecordPath {
            class: "notes",
            key,
            record: RECORD,
        };
        assert_eq!(parse_record_path(&path), Some(expected));
    }
    let widest = "n".repeat(16);
    assert!(parse_record_path(&format!("{widest}/ab/{short}/{RECORD}")).is_some());
    for path in [
        FORMAT_PATH.to_string(),
        format!("notes/ac/{short}/{RECORD}"),
        format!("notes/a/{short}/{RECORD}"),
        format!("notes/ab3/{short}/{RECORD}"),
        format!("Notes/ab/{short}/{RECORD}"),
        format!("{widest}n/ab/{short}/{RECORD}"),
        format!("/ab/{short}/{RECORD}"),
        format!("notes/ab/{}/{RECORD}", &short[..39]),
        format!("notes/ab/{short}/{}", &RECORD[1..]),
        format!("notes/ab/{short}/{SHORT}"),
        format!("notes/ab/{short}/{RECORD}/x"),
        format!("notes/ab/{short}/{RECORD}/"),
        format!("notes/ab/{short}"),
    ] {
        assert_eq!(parse_record_path(&path), None, "{path:?}");
    }
}
