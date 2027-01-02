//! The state files about a remote: `trusted` and `error` (FORMATS section 6).

use register_core::sync::transport::RemoteRef;
use register_core::sync::{
    FileError, MAX_WORDS_BYTES, Parsed, Reason, RemoteError, Success, Trusted,
};

use crate::world::{commit, key, time};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

// REQ-LEDGER-005
#[test]
fn the_accepted_commit_is_written_and_read_back() {
    for (digit, id) in [('a', A.to_string()), ('b', "b".repeat(64))] {
        let trusted = Trusted {
            at: time(5),
            commit: commit(digit),
        };
        let bytes = trusted.encode().unwrap();
        let expected = format!(r#"{{"at":5,"commit":"{id}","t":"trusted","v":1}}"#);
        assert_eq!(text(bytes.clone()), expected);
        assert_eq!(Trusted::parse(&bytes), Ok(Parsed::Known(trusted)));
    }
}

// REQ-LEDGER-005, REQ-NFR-007
#[test]
fn a_note_about_the_accepted_commit_that_is_wrong_is_refused() {
    let bad = |key| Err(FileError::BadField(key));
    let rows = [
        (format!(r#"{{"at":5,"commit":"{A}","v":1}}"#), bad("t")),
        (r#"{"at":5,"t":"trusted","v":1}"#.into(), bad("commit")),
        (
            r#"{"at":5,"commit":"abc","t":"trusted","v":1}"#.into(),
            bad("commit"),
        ),
        (
            r#"{"at":5,"commit":7,"t":"trusted","v":1}"#.into(),
            bad("commit"),
        ),
        (
            format!(r#"{{"commit":"{A}","t":"trusted","v":1}}"#),
            bad("at"),
        ),
        (
            format!(r#"{{"at":5,"commit":"{A}","more":1,"t":"trusted","v":1}}"#),
            Err(FileError::NotExact),
        ),
        (r#"{"t":"trusted","v":2}"#.into(), Ok(Parsed::Newer)),
        (r#"{"t":"consent","v":1}"#.into(), Ok(Parsed::Newer)),
    ];
    for (text, expected) in rows {
        assert_eq!(Trusted::parse(text.as_bytes()), expected, "{text}");
    }
    for bytes in [&b""[..], b"\xff", b"{} "] {
        let read = Trusted::parse(bytes);
        assert!(matches!(read, Err(FileError::NotCanonical(_))));
    }
}

// REQ-SYNC-005
#[test]
fn the_reason_is_written_with_what_is_known() {
    let words = [
        "refused",
        "unsigned",
        "invalid",
        "replaced",
        "missing",
        "incomplete",
    ];
    for (reason, word) in Reason::ALL.into_iter().zip(words) {
        let error = RemoteError::new(time(5), reason);
        let bytes = error.encode().unwrap();
        let expected = format!(r#"{{"at":5,"kind":"{word}","t":"remote-error","v":1}}"#);
        assert_eq!(text(bytes.clone()), expected);
        assert_eq!(RemoteError::parse(&bytes), Ok(Parsed::Known(error)));
    }
    let session = RemoteRef::session(key("codex:a").id()).unwrap();
    for name in [RemoteRef::ledger(), session] {
        let error = RemoteError::new(time(5), Reason::Refused)
            .about(name.clone())
            .at_url("https://user:password@example.org/a?token=password")
            .with_words("no\n\u{1b}[31m\"entry\"");
        assert_eq!((error.at(), error.reason()), (time(5), Reason::Refused));
        assert_eq!(error.name(), Some(&name));
        assert_eq!(error.url(), Some("https://example.org/a"));
        assert_eq!(error.words(), Some("no\n\u{1b}[31m\"entry\""));
        let bytes = error.encode().unwrap();
        assert!(!text(bytes.clone()).contains("password"));
        let debug = format!("{error:?}");
        assert!(
            debug.contains("Refused") && !debug.contains("example") && !debug.contains("entry")
        );
        assert_eq!(RemoteError::parse(&bytes), Ok(Parsed::Known(error)));
    }
}

// REQ-SYNC-005, REQ-PRIV-001: the path of a remote can have an `@` behind its first `/`, which is no end of a password where
// a name stands before the host.
#[test]
fn a_url_with_an_at_in_its_path_is_kept() {
    for (url, shown) in [
        (
            "git@host.example:org/repo@v2.git",
            "host.example:org/repo@v2.git",
        ),
        (
            "me@example.com:secret@host.example/x",
            "example.com:host.example/x",
        ),
        ("git@host.example:repo@v2.git", "host.example:v2.git"),
    ] {
        let error = RemoteError::new(time(5), Reason::Refused).at_url(url);
        assert_eq!(error.url(), Some(shown));
        let bytes = error.encode().unwrap();
        assert_eq!(RemoteError::parse(&bytes), Ok(Parsed::Known(error)));
    }
    let file = r#"{"at":5,"kind":"refused","t":"remote-error","url":"example.com:secret@host.example/x","v":1}"#;
    let read = RemoteError::parse(file.as_bytes());
    assert_eq!(read, Err(FileError::NotExact));
}

// REQ-SYNC-005
#[test]
fn the_words_of_a_remote_are_cut_at_a_character() {
    let kept = |words: &str| {
        let error = RemoteError::new(time(5), Reason::Refused).with_words(words);
        let read = RemoteError::parse(&error.encode().unwrap()).unwrap();
        assert_eq!(read, Parsed::Known(error.clone()));
        error.words().unwrap().to_string()
    };
    assert_eq!(MAX_WORDS_BYTES, 1024);
    assert_eq!(kept(""), "");
    assert_eq!(kept(&"x".repeat(1024)), "x".repeat(1024));
    assert_eq!(kept(&"x".repeat(1025)), "x".repeat(1024));
    // Three bytes each: the 342nd would end at 1,026.
    assert_eq!(kept(&"\u{20ac}".repeat(500)), "\u{20ac}".repeat(341));
}

// REQ-SYNC-005, REQ-NFR-007
#[test]
fn a_reason_that_is_wrong_is_refused() {
    let bad = |key| Err(FileError::BadField(key));
    let with = |more: &str| format!(r#"{{"at":5,"kind":"refused",{more}"v":1}}"#);
    let rows = [
        (r#"{"at":5,"t":"remote-error","v":1}"#.into(), bad("kind")),
        (
            r#"{"at":5,"kind":"odd","t":"remote-error","v":1}"#.into(),
            bad("kind"),
        ),
        (
            r#"{"kind":"refused","t":"remote-error","v":1}"#.into(),
            bad("at"),
        ),
        (
            with(r#""ref":"refs/heads/main","t":"remote-error","#),
            bad("ref"),
        ),
        (with(r#""ref":1,"t":"remote-error","#), bad("ref")),
        (with(r#""t":"remote-error","url":1,"#), bad("url")),
        (
            with(r#""t":"remote-error","url":"https://a:b@c/","#),
            Err(FileError::NotExact),
        ),
        (r#"{"t":"remote-error","v":3}"#.into(), Ok(Parsed::Newer)),
    ];
    for (text, expected) in rows {
        assert_eq!(RemoteError::parse(text.as_bytes()), expected, "{text}");
    }
    let long = "x".repeat(1025);
    let long = format!(r#"{{"at":5,"kind":"refused","t":"remote-error","v":1,"words":"{long}"}}"#);
    let read = RemoteError::parse(long.as_bytes());
    assert_eq!(read, Err(FileError::NotExact));
    let odd = r#"{"at":5,"kind":"refused","t":"remote-error","v":1,"words":[]}"#;
    assert_eq!(RemoteError::parse(odd.as_bytes()), bad("words"));
}

// REQ-SYNC-005: the automatic sync goes to a remote that nothing is remembered about, and to one that this clone could not
// take everything from, which can pass by itself. Every other reason waits for somebody, and so does a file that says
// nothing to this version.
#[test]
fn what_is_remembered_stops_the_automatic_sync() {
    let at = time(5);
    assert!(RemoteError::is_tried_again(None));
    for reason in Reason::ALL {
        let bytes = RemoteError::new(at, reason).encode().unwrap();
        let is_tried = RemoteError::is_tried_again(Some(&bytes));
        assert_eq!(is_tried, reason == Reason::Incomplete, "{reason:?}");
        let newer = String::from_utf8(bytes)
            .unwrap()
            .replacen("\"v\":1", "\"v\":2", 1);
        assert!(!RemoteError::is_tried_again(Some(newer.as_bytes())));
    }
    for damaged in [&b""[..], b"{}\n", b"\xff\x00"] {
        assert!(!RemoteError::is_tried_again(Some(damaged)));
    }
}

fn ledger_and_session() -> (RemoteRef, RemoteRef) {
    let session = RemoteRef::session(key("codex:1").id()).unwrap();
    (RemoteRef::ledger(), session)
}

/// A file of this kind about a ref.
fn remembered(reason: Reason, name: &RemoteRef) -> Vec<u8> {
    let error = RemoteError::new(time(5), reason).about(name.clone());
    error.encode().unwrap()
}

// REQ-SYNC-005, REQ-LEDGER-004, model: AutoSync.ANoIsKept
#[test]
fn a_failure_never_takes_the_place_of_a_graver_one() {
    use Reason::{Incomplete, Invalid, Missing, Refused, Replaced, Unsigned};
    let place = |reason: Reason| match reason {
        Unsigned => 0,
        Refused => 1,
        Invalid | Replaced | Missing => 2,
        Incomplete => 3,
    };
    let (ledger, _) = ledger_and_session();
    for new in Reason::ALL {
        assert!(RemoteError::is_kept(new, None));
        for old in Reason::ALL {
            let file = remembered(old, &ledger);
            let is_kept = RemoteError::is_kept(new, Some(&file));
            assert_eq!(is_kept, place(new) <= place(old), "{new:?} over {old:?}");
        }
        // Nobody can tell what stands in it, so it counts as a refusal.
        for unread in [&b""[..], b"\xff", br#"{"t":"remote-error","v":2}"#] {
            let is_kept = RemoteError::is_kept(new, Some(unread));
            assert_eq!(is_kept, place(new) <= 1, "{new:?}");
        }
    }
}

// REQ-SYNC-005, model: AutoSync.NoFailureIsStale and AutoSync.ANoIsKept
#[test]
fn a_success_ends_what_it_disproves_and_nothing_else() {
    use Reason::{Refused, Unsigned};
    let (ledger, session) = ledger_and_session();
    let both = [ledger.clone(), session.clone()];
    for reason in Reason::ALL {
        for name in &both {
            let file = remembered(reason, name);
            let is_over = |success| RemoteError::is_over(&file, &success);
            assert_eq!(is_over(Success::Signed), reason == Unsigned);
            let is_of_look = reason != Unsigned && reason != Refused;
            assert_eq!(is_over(Success::Received), is_of_look, "{reason:?}");
            assert_eq!(is_over(Success::Taken(&both)), reason == Refused);
            let of_ledger = Success::Taken(&both[..1]);
            assert_eq!(is_over(of_ledger), reason == Refused && *name == ledger);
            assert!(!is_over(Success::Taken(&[])));
        }
    }
    for success in [Success::Signed, Success::Received, Success::Taken(&both)] {
        assert!(!RemoteError::is_over(b"{}", &success));
    }
}
