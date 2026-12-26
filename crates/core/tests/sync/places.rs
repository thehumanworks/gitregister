//! Whether a remote is one repository, and what `share` says of it.

use register_core::event::RemoteName;
use register_core::sync::transport::{Remote, Settings};
use register_core::sync::{Level, Places, check_one_push_url, words};

fn origin(settings: &[(&str, &str)]) -> (RemoteName, Remote) {
    let entries = settings.iter();
    let printed: String = entries
        .map(|(key, value)| format!("{key}\n{value}\0"))
        .collect();
    let name = RemoteName::new("origin").unwrap();
    let remote = Settings::read(printed.as_bytes()).remote(&name);
    (name, remote.ok().unwrap())
}

/// Settings, and what the message about them names, if there is one.
type Row<'a> = (&'a [(&'a str, &'a str)], Option<&'a str>);

const URL: &str = "remote.origin.url";
const PUSH: &str = "remote.origin.pushurl";

// REQ-SYNC-001, REQ-SYNC-006: DECISIONS D50.
#[test]
fn a_remote_with_several_push_urls_is_not_published_to() {
    let to_base = ("url./base/.pushinsteadof", "/x/");
    let rows: &[Row] = &[
        (&[(URL, "/a")], None),
        (&[(URL, "/a"), (PUSH, "/b")], None),
        (&[(URL, "/a"), (URL, "/b"), (PUSH, "/c")], None),
        (&[(URL, "/a"), (PUSH, "/b"), (PUSH, "/c")], Some(PUSH)),
        // Git would push twice, and each push has an answer of its own.
        (&[(URL, "/a"), (PUSH, "/b"), (PUSH, "/b")], Some(PUSH)),
        (&[(URL, "/a"), (URL, "/b")], Some(URL)),
        // The setting that a push goes by, also when `url` has as many values, or the same ones.
        (
            &[(URL, "/a"), (URL, "/b"), (PUSH, "/c"), (PUSH, "/d")],
            Some(PUSH),
        ),
        (
            &[(URL, "/a"), (URL, "/b"), (PUSH, "/a"), (PUSH, "/b")],
            Some(PUSH),
        ),
        (
            &[(URL, "/x/a"), (URL, "/x/b"), (URL, "/c"), to_base],
            Some(URL),
        ),
    ];
    for (settings, expected) in rows {
        let (name, remote) = origin(settings);
        let refusal = check_one_push_url(&name, &remote).err();
        let said = refusal.map(|refusal| refusal.to_string());
        assert_eq!(said.is_some(), expected.is_some(), "{settings:?}");
        if let (Some(said), Some(setting)) = (said, expected) {
            assert!(said.starts_with(&format!("`{setting}` ")), "{said}");
            assert!(said.contains("git remote add"), "{said}");
        }
    }
}

// REQ-SYNC-001
#[test]
fn a_push_url_that_is_spelled_differently_is_noticed() {
    use Places::{Apart, One, Unseen};
    let (one, other) = ("https://ada:one@host/x", "https://eve:two@host/x");
    let rows: &[(&[(&str, &str)], Places)] = &[
        (&[(URL, "/a")], One),
        (&[(URL, "/a"), (PUSH, "/a")], One),
        (&[(URL, "/a"), (PUSH, "/b")], Apart),
        // Git looks at the first one.
        (&[(URL, "/a"), (URL, "/b"), (PUSH, "/a")], One),
        (&[(URL, "/a"), (URL, "/b"), (PUSH, "/b")], Apart),
        (&[(URL, "/a"), (URL, "/b")], Apart),
        (&[(URL, "/x/a"), ("url./y/.pushinsteadof", "/x/")], Apart),
        // They look the same when they are shown.
        (&[(URL, one), (PUSH, one)], One),
        (&[(URL, one), (PUSH, other)], Unseen),
        (&[(URL, one), (PUSH, "https://host/x")], Unseen),
        (&[(URL, one), (PUSH, one), (PUSH, other)], Unseen),
        (&[(URL, one), (PUSH, other), (PUSH, "/a")], Apart),
    ];
    for (settings, expected) in rows {
        assert_eq!(Places::of(&origin(settings).1), *expected, "{settings:?}");
    }
}

// REQ-SYNC-001, REQ-SYNC-002: what the person who agrees has to read.
#[test]
fn the_sentences_of_share_say_what_goes_and_who_can_read_it() {
    let ledger = words::what_goes(Level::Ledger);
    let all = words::what_goes(Level::All);
    for part in ["IDs", "evidence tags", "numbers"] {
        assert!(ledger.contains(part) && all.contains(part));
    }
    assert!(ledger.contains("no text of a person") && !ledger.contains("transcript"));
    assert!(all.contains("redacted transcripts") && !all.contains("no text"));
    assert!(words::what_goes(Level::None).contains("Nothing"));
    let [who, unseen, for_good] = words::READERS;
    assert!(who.contains("can read"));
    assert!(unseen.contains("cannot see who"));
    assert!(for_good.contains("cannot be taken back"));
    assert_eq!(words::of_places(Places::One), None);
    let apart = words::of_places(Places::Apart).unwrap();
    assert!(apart.contains("not the same") && apart.contains("one repository"));
    let unseen = words::of_places(Places::Unseen).unwrap();
    assert!(!unseen.contains("not the same") && unseen.contains("one repository"));
    // Which part that is cannot be said: it can also be the name of a repository with an `@` in it.
    assert!(unseen.contains("differ only in a part that is not shown"));
}

// REQ-NFR-006, ARCHITECTURE section 5.5: whoever does not see Git's words reads why, and what shows them.
#[test]
fn the_sentence_in_the_place_of_words_says_what_shows_them() {
    let said = words::held_back(&RemoteName::new("backup").unwrap(), 128);
    for part in [
        "status 128",
        "held back",
        "because a URL of this remote may hold a password",
        "'git ls-remote backup'",
    ] {
        assert!(said.contains(part), "{said}");
    }
}
