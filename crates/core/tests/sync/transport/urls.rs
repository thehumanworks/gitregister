//! What is shown of a URL (FORMATS section 6, `consent`): never the part before `@`, a query or a fragment.

use register_core::sync::transport::{Answer, read_push, shown_url, shown_words};

use super::{LEDGER, ledger};
use crate::support::{Rng, check};

// REQ-PRIV-001, REQ-NFR-006
#[test]
fn a_url_is_shown_without_what_is_private() {
    for (url, shown) in [
        ("https://host/x.git", "https://host/x.git"),
        ("https://host:8443/x.git", "https://host:8443/x.git"),
        ("https://user:pw@host/x.git", "https://host/x.git"),
        ("https://token@host:8443/x", "https://host:8443/x"),
        ("https://user:p@w@host/x", "https://host/x"),
        ("https://user:pw@host", "https://host"),
        ("https://user:pw@[::1]:80/x", "https://[::1]:80/x"),
        ("https://[::1]/x", "https://[::1]/x"),
        ("https://host/x?token=pw#pw", "https://host/x"),
        ("https://host/x#pw?pw", "https://host/x"),
        ("https://host?pw", "https://host"),
        ("ssh://git@host/x", "ssh://host/x"),
        ("file:///a@b/x", "file:///a@b/x"),
        // Git prints this one as it is.
        (
            "helper::https://user:pw@host/x?pw",
            "helper::https://host/x",
        ),
        ("a::b::https://user:pw@host/x", "a::b::https://host/x"),
        ("helper::user:pw@host/x", "helper::user:host/x"),
        ("git@host:group/x.git", "host:group/x.git"),
        // The host is what Git speaks to, whatever stands behind it.
        ("https://host/@other/x", "https://host/@other/x"),
        ("host:a@other/x", "host:other/x"),
        // No URL that works, with a password that would have to be written in another way.
        ("https://user:p/w@host/x", "https://user"),
        ("https://user:p?w@host/x", "https://user"),
        ("https://user:p#w@host/x", "https://user"),
        // Paths.
        ("/a/b@c/x?y#z", "/a/b@c/x?y#z"),
        ("../a:b@c", "../a:b@c"),
        ("", ""),
        ("@", "@"),
        ("://", "://"),
        ("https://@", "https://"),
    ] {
        assert_eq!(shown_url(url), shown, "{url}");
    }
}

// REQ-PRIV-001, REQ-NFR-006: also in what Git says, however it writes the URL.
#[test]
fn words_are_shown_without_what_is_private() {
    let odd = "helper::https://user:p w'x@host/x".to_string();
    let short = "user@host:x".to_string();
    let urls = [odd, short];
    for (words, shown) in [
        ("", ""),
        ("nothing here @ all?", "nothing here @ all?"),
        (
            "fatal: unable to access 'https://user:pw@host/x?t=pw/': no\nsee https://a@b/#c\n",
            "fatal: unable to access 'https://host/x': no\nsee https://b/\n",
        ),
        ("helper::https://user:pw@host/x", "helper::https://host/x"),
        ("(<https://user:pw@host>)", "(<https://host>)"),
        // As the configuration has it, whole and as the helper gets it.
        (
            "to 'helper::https://user:p w'x@host/x'",
            "to 'helper::https://host/x'",
        ),
        ("to 'https://user:p w'x@host/x'", "to 'https://host/x'"),
        ("at user@host:x.", "at host:x."),
        (
            "https://a@host/x or what? See b@c",
            "https://host/x or what? See b@c",
        ),
        ("https://user:pw@host/x\x1b[0m", "https://host/x\x1b[0m"),
        ("://", "://"),
        ("\u{e9}://user:pw@h \u{e9}", "\u{e9}://h \u{e9}"),
    ] {
        assert_eq!(shown_words(words, &urls), shown, "{words}");
    }
}

// REQ-PRIV-001, REQ-NFR-008: no user name, password, query or fragment is in any text that is shown.
#[test]
fn nothing_private_is_ever_shown() {
    let url = |rng: &mut Rng, size: usize| {
        let helper = *rng.pick(&["", "", "a::", "a::b-c::"]);
        let odd: Vec<char> = "ab:@%+-._~!$&*(),;=[]".chars().collect();
        let secret: String = (0..size).map(|_| *rng.pick(&odd)).collect();
        let host = *rng.pick(&["host", "host:80", "[::1]:80"]);
        let end = *rng.pick(&["", "/", "/x", "/x@y"]);
        let query = *rng.pick(&["", "?SECRET", "#SECRET", "?a=SECRET#SECRET"]);
        let shown = format!("{helper}https://{host}{end}");
        (
            format!("{helper}https://USER:{secret}SECRET@{host}{end}{query}"),
            shown,
        )
    };
    check(2_000, 12, url, |(url, shown)| {
        let words = shown_words(&format!("no: '{url}' {url}\n"), &[]);
        shown_url(url) == *shown && words == format!("no: '{shown}' {shown}\n")
    });
    let any = |rng: &mut Rng, size: usize| {
        let pieces = [
            "://", "::", ":", "@", "/", "?", "#", "a", " ", "'", "\u{e9}", "[",
        ];
        (0..size).map(|_| *rng.pick(&pieces)).collect::<String>()
    };
    check(3_000, 20, any, |text| {
        // What is shown once is shown the same again.
        let (url, words) = (
            shown_url(text),
            shown_words(text, &[text.clone(), String::new()]),
        );
        url.len() <= text.len() && words.len() <= text.len() && shown_url(&url) == url
    });
}

// REQ-PRIV-001, REQ-NFR-006: Git prints the URL of a helper with its password.
#[test]
fn a_report_has_no_password_in_any_text() {
    let id = "a".repeat(40);
    let output = format!(
        "To helper::https://USER:SECRET@host/x?SECRET\n!\t{id}^0:{LEDGER}\t[remote rejected] (see https://USER:SECRET@host/y)\nDone\n"
    );
    let report = read_push(output.as_bytes(), &[ledger(None, 'a')]);
    assert_eq!(report[0].url, "helper::https://host/x");
    let answer = report[0].refs.values().next().unwrap();
    let words = "[remote rejected] (see https://host/y)".to_string();
    assert_eq!(*answer, Answer::NotTaken(words));
    // The words of a remote and its URL are for a person who asks for them, not for a log.
    let debug = format!("{report:?}");
    for private in ["SECRET", "USER", "host", "rejected"] {
        assert!(!debug.contains(private), "{debug}");
    }
    assert!(
        debug.contains(LEDGER) && debug.contains("NotTaken"),
        "{debug}"
    );
}
