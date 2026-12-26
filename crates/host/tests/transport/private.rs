//! A URL can hold a password, and Git prints it when the URL is one of a helper. No text of a result has it.

use register_core::sync::transport::{Answer, Ask, Change, RemoteRef};
use register_host::transport::{End, TransportError, Words};

use crate::support::git;
use crate::{Field, each_git, script, session};

/// The first ones have a password before the host or behind it, so that no words are passed on.
const URLS: [&str; 3] = [
    "secret::https://USER:SECRET@host/x?SECRET#SECRET",
    "secret::https://host/x?SECRET#SECRET",
    PLAIN,
];
const PLAIN: &str = "secret::https://host/x";

/// Fails when a text has something of the URL that is private.
fn assert_clean(text: &str) {
    for private in ["SECRET", "USER"] {
        assert!(!text.contains(private), "{text}");
    }
}

fn assert_clean_words(words: &Words, url: &str) {
    match words {
        Words::Passed(words) => {
            assert_eq!(url, PLAIN);
            assert!(words.contains("going to https://host/x"), "{words}");
            assert_clean(words);
        }
        Words::HeldBack { status } => assert!(url != PLAIN && *status != 0),
    }
}

fn assert_clean_error(error: &TransportError, url: &str) {
    if let TransportError::Unreachable { words, .. } | TransportError::NotFetched { words, .. } =
        error
    {
        assert_clean_words(words, url);
    }
    assert_clean(&error.to_string());
    // Nothing that Git said is there at all.
    let debug = format!("{error:?} {error:#?}");
    assert!(!debug.contains("host"), "{debug}");
    assert_clean(&debug);
}

// REQ-PRIV-001, REQ-NFR-006
#[test]
fn a_password_in_a_url_is_in_no_text() {
    each_git(|program| {
        URLS.iter().for_each(|url| is_in_no_text(program, url));
    });
}

fn is_in_no_text(program: &str, url: &str) {
    let field = Field::new(program, "sha1");
    // It says where it goes, as many helpers do, and connects to the remote unless there is a file `down`.
    let body = format!(
        r#"echo "going to $2" >&2
[ -e '{down}' ] && exit 1
while read -r line; do case $line in
capabilities) printf 'connect\n\n' ;;
connect*) echo; service=${{line#connect git-}}; unset $(git rev-parse --local-env-vars); exec git $service '{remote}' ;;
esac; done"#,
        down = field.at("down"),
        remote = field.remote,
    );
    script(&field.at("bin/git-remote-secret"), &body);
    let path = format!("{}:{}", field.at("bin"), field.path());
    let a = field.clone("a");
    git(&a.code, &["config", "remote.origin.url", url]);
    let mut a = field.open_with(&a.code, &[("PATH", &path)]);
    let one = a.commit(&[("one", "1\n")], &[]);
    field.remote_hook(
        "update",
        "case $1 in */88/*) echo 'see https://USER:SECRET@host/x?SECRET' >&2; exit 1;; esac",
    );
    let changes = ['7', '8'].map(|digit| Change::write(session(digit), one.clone(), None));
    let pushed = a.push(&changes).unwrap();
    let ends: Vec<End> = pushed.ends.iter().map(|(_, end)| *end).collect();
    assert_eq!(ends, [End::Taken, End::Refused]);
    assert_eq!(pushed.at[0].url, "secret::https://host/x");
    let Answer::NotTaken(refusal) = &pushed.at[0].refs[&session('8')] else {
        panic!("refused");
    };
    assert_eq!(refusal.is_some(), url == PLAIN);
    assert_clean(refusal.as_deref().unwrap_or_default());
    assert_clean_words(&pushed.words, url);
    let debug = format!("{pushed:?} {pushed:#?}");
    assert!(
        !debug.contains("host") && !debug.contains("rejected"),
        "{debug}"
    );
    assert!(
        debug.contains("Refused") && debug.contains("NotTaken"),
        "{debug}"
    );
    assert_clean(&debug);

    // The remote has lost a file, so it answers and cannot send.
    a.publish(&one, None);
    let blob = git(
        &field.remote,
        &["rev-parse", &format!("{}:records/one", crate::LEDGER)],
    );
    let (start, rest) = blob.trim_end().split_at(2);
    std::fs::remove_file(format!("{}/objects/{start}/{rest}", field.remote)).unwrap();
    std::fs::remove_dir_all(a.layout.register()).unwrap();
    let mut a = field.open_with(&a.code, &[("PATH", &path)]);
    let ledger = RemoteRef::ledger();
    let error = a.fetch(&ledger, &one, None).unwrap_err();
    assert!(matches!(error, TransportError::NotFetched { .. }));
    assert_clean_error(&error, url);

    std::fs::write(field.at("down"), "").unwrap();
    let own = a.commit(&[("own", "1\n")], &[]);
    let change = Change::write(session('9'), own, None);
    for error in [
        a.look(&[Ask::Heads]).unwrap_err(),
        a.fetch(&ledger, &one, None).unwrap_err(),
        a.push(&[change]).unwrap_err(),
    ] {
        assert!(matches!(error, TransportError::Unreachable { .. }));
        assert_clean_error(&error, url);
    }
}
