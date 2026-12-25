//! What Git makes of each form of an address, and that nothing private of it is in the words of a result. The program for
//! the connection is a stand-in that says whom it was to connect to, as ssh does.

use register_core::sync::transport::{Ask, Change, RemoteRef};
use register_host::transport::{TransportError, Words};

use crate::support::git;
use crate::{Clone, Field, each_git, passed, script};

/// An address, in which `T` stands for the token, and whom Git then connects to. Of these the words are passed on.
const PLAIN: &[(&str, &str)] = &[
    ("T@host.example:x", "T@host.example"),
    ("T@[host.example]:x", "T@host.example"),
    ("T@[host.example:22]:x", "T@host.example"),
    ("T@[::1]:x", "T@::1"),
    ("ssh://T@host.example/x", "T@host.example"),
    ("ssh://T@host.example:22/x", "T@host.example"),
    ("ssh://T@[::1]/x", "T@::1"),
    ("ssh://T@[::1]:22/x", "T@::1"),
    ("ssh://T@[host.example:22]/x", "T@host.example"),
    ("git+ssh://T@host.example/x", "T@host.example"),
];

/// The same for those of which the words are held back.
const ODD: &[(&str, &str)] = &[
    ("[T@host.example]:x", "T@host.example"),
    ("[T@host.example:22]:x", "T@host.example"),
    ("[T@::1]:x", "T@::1"),
    ("T:p/w@[::1]:x", "T:p/w@::1"),
    ("[ada:T@host.example:22]:x", "ada:T@host.example:22"),
    ("ssh://[T@host.example]/x", "T@host.example"),
    ("ssh://[T@host.example:22]/x", "T@host.example"),
    ("ssh://[T@::1]/x", "T@::1"),
    ("ssh://[T@::1]:22/x", "T@::1"),
    ("ssh://%5BT@host.example%5D/x", "T@host.example"),
    ("ssh://T%40host.example/x", "T@host.example"),
    ("ssh://T?x@host.example/x", "T?x@host.example"),
    ("ssh+git://[T@host.example:22]/x", "T@host.example"),
    // Git decodes the URL, and the host ends at the first `/`.
    ("ssh://ada:T%2Fxyzzy1@host.example/x", "ada:T"),
    ("ssh://T%2Fxyzzy1@host.example/x", "T"),
    // The program takes what is behind the last `@` for the host.
    (
        "ssh://me%40example.com:T%2Fxyzzy1@host.example/x",
        "me@example.com:T",
    ),
    (
        "ssh://me@example.com:T%2Fxyzzy1@host.example/x",
        "me@example.com:T",
    ),
    // Without the scheme the name is the host, or it is the address of a person with one in it. The password is in the path.
    ("T:xyzzy1@host.example/x", "T"),
    ("me@example.com:T@host.example/x", "me@example.com"),
    ("me@example.com:T!xyzzy1@host.example/x", "me@example.com"),
    ("[me@example.com]:T@host.example/x", "me@example.com"),
    ("[me@example.com:22]:T@host.example/x", "me@example.com"),
    ("[host.example:22]:T@other.example/x", "host.example"),
];

/// A look that has no answer from this address, after a check that nothing that is told of it has one of the secrets.
fn words_of(a: &mut Clone, url: &str, secrets: &[&str]) -> Words {
    git(&a.code, &["config", "remote.origin.url", url]);
    let error = a.look(&[Ask::Heads]).unwrap_err();
    let TransportError::Unreachable { words, .. } = &error else {
        panic!("{url}: {error:?}");
    };
    let said = match words {
        Words::Passed(words) => words.as_str(),
        Words::HeldBack { .. } => "",
    };
    for text in [said, &error.to_string(), &format!("{error:?}")] {
        let low = text.to_lowercase();
        for secret in secrets {
            assert!(!low.contains(&secret.to_lowercase()), "{url}: {text}");
        }
    }
    words.clone()
}

// REQ-PRIV-001, REQ-NFR-006
#[test]
fn the_name_in_every_form_of_an_address_is_in_no_text() {
    let short = "TOKENabcdefgh".to_string();
    let long = format!("TOKEN{}", "Abcdefghij".repeat(12));
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (seen, connect) = (field.at("seen"), field.at("bin/connect"));
        let a = field.clone("a");
        let variables = [
            ("GIT_SSH_COMMAND", connect.as_str()),
            ("GIT_SSH_VARIANT", "ssh"),
        ];
        let mut a = field.open_with(&a.code, &variables);
        // The last argument is the command for the other side, and the one before it is whom to connect to. OpenSSH prints
        // the host alone, in lower case and no more than 100 bytes. Others print all of it, or cut it with the name.
        let body = format!(
            "for arg; do whom=$last; last=$arg; done; printf %s \"$whom\" > '{seen}'
            low() {{ tr A-Z a-z; }}; cut100() {{ cut -c1-100; }}
            host=$(printf '%s\\n' \"${{whom##*@}}\" | low | cut100)
            echo \"Could not resolve hostname $host: no name\" >&2
            echo \"$whom: Permission denied (publickey).\" >&2
            printf '%s\\n' \"$whom\" | low >&2; printf '%s\\n' \"$whom\" | cut100 >&2
            echo \"not ${{whom%%@*}}\" >&2; printf '%s\\n' \"$@\" >&2; exit 255"
        );
        script(&connect, &body);
        for token in [&short, &long] {
            let plain = PLAIN.iter().map(|form| (form, true));
            let odd = ODD.iter().map(|form| (form, false));
            for ((form, whom), is_plain) in plain.chain(odd) {
                let [url, whom] = [form, whom].map(|text| text.replacen('T', token, 1));
                let words = words_of(&mut a, &url, &["TOKENabc", "xyzzy1"]);
                assert_eq!(std::fs::read_to_string(&seen).unwrap(), whom, "{form}");
                std::fs::remove_file(&seen).unwrap();
                if is_plain {
                    let (_, host) = whom.split_once('@').unwrap();
                    let words = passed(&words);
                    for says in [
                        format!("Could not resolve hostname {host}: no name\n"),
                        format!("\n{host}: Permission denied (publickey).\n"),
                    ] {
                        assert!(words.contains(&says), "{form}: {words}");
                    }
                } else {
                    let held = Words::HeldBack { status: 128 };
                    assert!(words == held, "{form}");
                }
            }
        }
    });
}

// REQ-PRIV-001, REQ-NFR-006: what Git itself says about an address that it does not use. No program is started for these.
#[test]
fn what_git_says_of_an_address_has_no_password() {
    let urls = [
        "ssh://-ada:Zq7long%01mid%2Fxyzzy1@host.example/x",
        "ada:Zq7longpw://xyzzy1@host.example:x",
        "git://ada:Zq7long%2Fxyzzy1@127.0.0.1:1/x",
    ];
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        for url in urls {
            let words = words_of(&mut a, url, &["Zq7long", "xyzzy1"]);
            assert!(words == Words::HeldBack { status: 128 }, "{url}");
        }
    });
}

// REQ-PRIV-001: a push has the status of the push, also when the look after it has another one.
#[test]
fn what_is_held_back_of_a_push_has_its_status() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let (runs, connect) = (field.at("runs"), field.at("bin/connect"));
        let a = field.clone("a");
        let variables = [
            ("GIT_SSH_COMMAND", connect.as_str()),
            ("GIT_SSH_VARIANT", "simple"),
        ];
        let mut a = field.open_with(&a.code, &variables);
        // One of two URLs takes the push, and every later run fails.
        let body = format!(
            "echo run >> '{runs}'; echo xyzzy1 >&2
            [ $(wc -l < '{runs}') -gt 1 ] && exit 255
            exec git receive-pack '{}'",
            field.remote
        );
        script(&connect, &body);
        for push in ["ada:Zq7@one.example:x", "ssh://ada:Zq7@two.example/x"] {
            git(&a.code, &["config", "--add", "remote.origin.pushurl", push]);
        }
        let url = "ssh://host.example/x";
        git(&a.code, &["config", "remote.origin.url", url]);
        let one = a.commit(&[("one", "1\n")], &[]);
        let change = Change::write(RemoteRef::ledger(), one, None);
        let pushed = a.push(&[change]).unwrap();
        assert_eq!(pushed.at.len(), 1);
        assert!(pushed.no_answer.is_some());
        let Words::HeldBack { status } = pushed.words else {
            panic!("passed on");
        };
        assert_ne!(status, 0);
    });
}
