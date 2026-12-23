//! The consent for a remote, and whether it still stands.

use register_core::event::RemoteName;
use register_core::sync::consent::{Changed, Consent, Resolved, Standing, standing};
use register_core::sync::{FileError, Level, Parsed};

use crate::world::time;

const ONE: &str = "https://example.org/one.git";
const TWO: &str = "git@example.org:two.git";

fn urls(urls: &[&str]) -> Vec<String> {
    urls.iter().map(|url| url.to_string()).collect()
}

fn agreed(level: Level, fetch: &[&str], push: &[&str], commits: Option<&str>) -> Consent {
    let commits = commits.map(|name| RemoteName::new(name).unwrap());
    let now = Resolved {
        fetch: &urls(fetch),
        push: &urls(push),
        commits: commits.as_ref(),
    };
    Consent::new(time(5), level, now).unwrap()
}

// REQ-SYNC-001
#[test]
fn a_consent_stands_only_for_what_was_agreed_to() {
    use Level::{All, Ledger, None as Off};
    use Standing::{Good, Never};
    let changed = Standing::Changed;
    let both: &[&str] = &[ONE, TWO];
    let stored = agreed(Ledger, both, both, Some("code"));
    let full = agreed(All, both, both, None);
    let code = Some("code");
    // The stored consent, the level, the fetch URLs, the push URLs and the `commits` remote now.
    type Row<'a> = (
        &'static str,
        Option<&'a Consent>,
        Level,
        &'a [&'a str],
        &'a [&'a str],
        Option<&'a str>,
        Standing,
    );
    let rows: &[Row<'_>] = &[
        ("no file", None, All, both, both, code, Never),
        ("no file, level none", None, Off, both, both, code, Never),
        ("level none", Some(&stored), Off, both, both, code, Never),
        (
            "level none, all else changed",
            Some(&stored),
            Off,
            &[],
            &[],
            None,
            Never,
        ),
        (
            "the same",
            Some(&stored),
            Ledger,
            both,
            both,
            code,
            Good(Ledger),
        ),
        (
            "the same with all",
            Some(&full),
            All,
            both,
            both,
            None,
            Good(All),
        ),
        (
            "another order",
            Some(&stored),
            Ledger,
            &[TWO, ONE],
            &[TWO, ONE],
            code,
            Good(Ledger),
        ),
        (
            "a repeat",
            Some(&stored),
            Ledger,
            &[ONE, TWO, ONE],
            both,
            code,
            Good(Ledger),
        ),
        (
            "fetch changed",
            Some(&stored),
            Ledger,
            &[ONE],
            both,
            code,
            changed(Changed::Urls),
        ),
        (
            "push added",
            Some(&stored),
            Ledger,
            both,
            &[ONE, TWO, "x"],
            code,
            changed(Changed::Urls),
        ),
        (
            "push removed",
            Some(&stored),
            Ledger,
            both,
            &[TWO],
            code,
            changed(Changed::Urls),
        ),
        (
            "no push URL",
            Some(&stored),
            Ledger,
            both,
            &[],
            code,
            changed(Changed::Urls),
        ),
        (
            "level raised",
            Some(&stored),
            All,
            both,
            both,
            code,
            changed(Changed::Level),
        ),
        (
            "level lowered",
            Some(&full),
            Ledger,
            both,
            both,
            None,
            Good(Ledger),
        ),
        (
            "commits added",
            Some(&full),
            All,
            both,
            both,
            code,
            changed(Changed::Commits),
        ),
        (
            "commits removed",
            Some(&stored),
            Ledger,
            both,
            both,
            None,
            changed(Changed::Commits),
        ),
        (
            "commits changed",
            Some(&stored),
            Ledger,
            both,
            both,
            Some("x"),
            changed(Changed::Commits),
        ),
    ];
    for (name, stored, level, fetch, push, commits, expected) in rows {
        let commits = commits.map(|name| RemoteName::new(name).unwrap());
        let now = Resolved {
            fetch: &urls(fetch),
            push: &urls(push),
            commits: commits.as_ref(),
        };
        assert_eq!(standing(*stored, *level, now), *expected, "{name}");
    }
}

// REQ-SYNC-001, REQ-NFR-007
#[test]
fn a_file_of_a_newer_version_is_no_consent() {
    for bytes in [
        &br#"{"t":"consent","v":2}"#[..],
        br#"{"at":5,"level":"all","push":["x"],"t":"consent-of-many","v":1}"#,
    ] {
        let parsed = Consent::parse(bytes).unwrap();
        assert_eq!(parsed, Parsed::Newer);
        let now = Resolved {
            fetch: &[],
            push: &urls(&["x"]),
            commits: None,
        };
        let stored = parsed.known();
        assert_eq!(standing(stored.as_ref(), Level::All, now), Standing::Never);
    }
}

// REQ-SYNC-001
#[test]
fn the_state_file_has_the_urls_sorted_and_reads_back() {
    let consent = agreed(Level::All, &[TWO, ONE, TWO], &[TWO], Some("code"));
    let text = r#"{"at":5,"commits":"code","fetch":["git@example.org:two.git","https://example.org/one.git"],"level":"all","push":["git@example.org:two.git"],"t":"consent","v":1}"#;
    assert_eq!(std::str::from_utf8(consent.encode()), Ok(text));
    let read = Consent::parse(text.as_bytes()).unwrap().known().unwrap();
    assert_eq!(read, consent);
    assert_eq!(read.at(), time(5));
    assert_eq!(read.level(), Level::All);
    assert_eq!(read.commits().unwrap().as_str(), "code");
    let consent = agreed(Level::Ledger, &[], &["x"], None);
    let text = r#"{"at":5,"fetch":[],"level":"ledger","push":["x"],"t":"consent","v":1}"#;
    assert_eq!(std::str::from_utf8(consent.encode()), Ok(text));
    assert_eq!(Consent::parse(text.as_bytes()), Ok(Parsed::Known(consent)));
}

// REQ-SYNC-001
#[test]
fn a_damaged_file_is_refused_with_the_key_that_is_wrong() {
    let bad = |key| Err(FileError::BadField(key));
    let long = "u".repeat(4097);
    let rows = [
        (
            r#"{"at":5,"fetch":[],"level":"ledger","push":["x"],"v":1}"#.to_string(),
            bad("t"),
        ),
        (r#"{"t":"Consent","v":1}"#.to_string(), bad("t")),
        (r#"{"t":"consent","v":0}"#.to_string(), bad("v")),
        (r#"{"t":"consent"}"#.to_string(), bad("v")),
        (
            r#"{"fetch":[],"level":"ledger","push":["x"],"t":"consent","v":1}"#.to_string(),
            bad("at"),
        ),
        (
            r#"{"at":5,"fetch":[],"level":"none","push":["x"],"t":"consent","v":1}"#.to_string(),
            bad("level"),
        ),
        (
            r#"{"at":5,"fetch":[],"level":"most","push":["x"],"t":"consent","v":1}"#.to_string(),
            bad("level"),
        ),
        (
            r#"{"at":5,"level":"all","push":["x"],"t":"consent","v":1}"#.to_string(),
            bad("fetch"),
        ),
        (
            r#"{"at":5,"fetch":[""],"level":"all","push":["x"],"t":"consent","v":1}"#.to_string(),
            bad("fetch"),
        ),
        (
            r#"{"at":5,"fetch":[],"level":"all","push":[],"t":"consent","v":1}"#.to_string(),
            bad("push"),
        ),
        (
            r#"{"at":5,"fetch":[],"level":"all","push":[7],"t":"consent","v":1}"#.to_string(),
            bad("push"),
        ),
        (
            format!(r#"{{"at":5,"fetch":[],"level":"all","push":["{long}"],"t":"consent","v":1}}"#),
            bad("push"),
        ),
        (
            r#"{"at":5,"commits":"a b","fetch":[],"level":"all","push":["x"],"t":"consent","v":1}"#
                .to_string(),
            bad("commits"),
        ),
        (
            r#"{"at":5,"commits":1,"fetch":[],"level":"all","push":["x"],"t":"consent","v":1}"#
                .to_string(),
            bad("commits"),
        ),
        (
            r#"{"at":5,"fetch":[],"level":"all","push":["b","a"],"t":"consent","v":1}"#.to_string(),
            Err(FileError::NotExact),
        ),
        (
            r#"{"at":5,"fetch":["a","a"],"level":"all","push":["a"],"t":"consent","v":1}"#
                .to_string(),
            Err(FileError::NotExact),
        ),
        (
            r#"{"at":5,"fetch":[],"level":"all","more":1,"push":["a"],"t":"consent","v":1}"#
                .to_string(),
            Err(FileError::NotExact),
        ),
    ];
    for (text, expected) in rows {
        assert_eq!(Consent::parse(text.as_bytes()), expected, "{text}");
    }
    assert!(matches!(
        Consent::parse(b"{} "),
        Err(FileError::NotCanonical(_))
    ));
    assert!(matches!(
        Consent::parse(b"\xff"),
        Err(FileError::NotCanonical(_))
    ));
}

// REQ-SYNC-001
#[test]
fn a_consent_that_no_file_can_hold_is_refused() {
    let new = |level, fetch: &[String], push: &[String]| {
        let now = Resolved {
            fetch,
            push,
            commits: None,
        };
        Consent::new(time(5), level, now).map(|_| ())
    };
    let one = urls(&["x"]);
    let sized = |bytes: usize| vec!["u".repeat(bytes)];
    assert_eq!(new(Level::All, &one, &sized(1)), Ok(()));
    assert_eq!(new(Level::All, &one, &sized(4096)), Ok(()));
    assert_eq!(
        new(Level::All, &one, &sized(4097)),
        Err(FileError::BadField("push"))
    );
    assert_eq!(
        new(Level::All, &sized(4097), &one),
        Err(FileError::BadField("fetch"))
    );
    assert_eq!(
        new(Level::All, &one, &sized(0)),
        Err(FileError::BadField("push"))
    );
    assert_eq!(
        new(Level::All, &one, &urls(&["a\0b"])),
        Err(FileError::BadField("push"))
    );
    assert_eq!(new(Level::All, &one, &[]), Err(FileError::BadField("push")));
    assert_eq!(
        new(Level::None, &one, &one),
        Err(FileError::BadField("level"))
    );
    let many: Vec<String> = (0..17).map(|n| format!("{n:04096}")).collect();
    assert_eq!(new(Level::All, &one, &many), Err(FileError::TooLarge));
}

// REQ-SYNC-001
#[test]
fn no_text_for_people_has_the_password_of_a_url() {
    let rows = [
        (
            "https://user:password@example.org/a.git",
            "https://example.org/a.git",
        ),
        (
            "https://token@example.org/a.git",
            "https://example.org/a.git",
        ),
        (
            "https://user:p@ss@example.org:8443/a.git",
            "https://example.org:8443/a.git",
        ),
        ("https://user:password@example.org", "https://example.org"),
        (
            "https://example.org/@scope/a.git",
            "https://example.org/@scope/a.git",
        ),
        (
            "https://user:password@example.org/@scope/a.git",
            "https://example.org/@scope/a.git",
        ),
        (
            "https://user:password@example.org?a=@b",
            "https://example.org?…",
        ),
        (
            "https://user:password@example.org#@b",
            "https://example.org#…",
        ),
        (
            "https://example.org/a.git?access_token=password",
            "https://example.org/a.git?…",
        ),
        (
            "https://example.org/a.git#password?password",
            "https://example.org/a.git#…",
        ),
        (
            "https://example.org/a.git?x=https://user:password@example.org/",
            "https://example.org/a.git?…",
        ),
        ("https://example.org/a.git?", "https://example.org/a.git?…"),
        ("https://example.org/a.git", "https://example.org/a.git"),
        ("git@example.org:a?b#c.git", "git@example.org:a?b#c.git"),
        ("/srv/git/a?b#c.git", "/srv/git/a?b#c.git"),
        (
            "proxy::https://user:password@example.org/a",
            "proxy::https://example.org/a",
        ),
        (
            "https://proxy.org/https://user:password@example.org/a",
            "https://proxy.org/https://example.org/a",
        ),
        ("ssh://example.org/a.git", "ssh://example.org/a.git"),
        ("git@example.org:two.git", "git@example.org:two.git"),
        ("/srv/git/user@host/a.git", "/srv/git/user@host/a.git"),
        ("://", "://"),
    ];
    for (url, shown) in rows {
        let consent = agreed(Level::All, &[url], &[ONE, url], None);
        assert_eq!(consent.shown().fetch, [shown], "{url}");
        let mut push = vec![ONE.to_string(), shown.to_string()];
        push.sort();
        let mut seen = consent.shown().push;
        seen.sort();
        assert_eq!(seen, push, "{url}");
        let debug = format!("{consent:?}");
        assert!(!debug.contains("example.org"), "{debug}");
        assert!(debug.contains("All"), "{debug}");
    }
}

// REQ-SYNC-001, REQ-SYNC-002
#[test]
fn a_level_is_one_of_three_words() {
    for (word, level) in [
        ("none", Level::None),
        ("ledger", Level::Ledger),
        ("all", Level::All),
    ] {
        assert_eq!(Level::parse(word), Ok(level));
        assert_eq!(level.as_str(), word);
    }
    for word in ["", "All", "all ", "true", "transcripts"] {
        let error = Level::parse(word).unwrap_err();
        assert!(error.to_string().contains("`none`, `ledger` or `all`"));
    }
    assert!(Level::None < Level::Ledger && Level::Ledger < Level::All);
}

// REQ-SYNC-001
#[test]
fn an_error_says_what_is_wrong_and_repeats_no_content() {
    let secret = r#"{"at":5,"fetch":["https://user:password@example.org"],"level":"none","push":[],"t":"consent","v":1}"#;
    let error = Consent::parse(secret.as_bytes()).unwrap_err();
    assert!(error.to_string().contains("`level`"));
    let error = Consent::parse(&secret.as_bytes()[1..]).unwrap_err();
    assert!(!error.to_string().is_empty());
    assert!(!format!("{error} {error:?}").contains("password"));
    assert!(FileError::NotExact.to_string().contains("unknown key"));
    assert!(FileError::TooLarge.to_string().contains("65536"));
}
