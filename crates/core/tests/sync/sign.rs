//! Whether the published commit is signed, with which key, and whether what Git made is what was asked for.

use register_core::ids::{CommitId, Time};
use register_core::plan::{Draft, Run};
use register_core::sync::sign::{
    Key, Made, Required, Settings, ToSign, TreeId, has_signature, message, writer,
};

use crate::world::link;

/// A key of Git's configuration and its value, or none for a key alone.
type Entry<'a> = (&'a str, Option<&'a [u8]>);

/// What `git config --get-regexp -z` prints: a key with its value, or alone.
fn printed(entries: &[Entry<'_>]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (key, value) in entries {
        bytes.extend_from_slice(key.as_bytes());
        if let Some(value) = value {
            bytes.push(b'\n');
            bytes.extend_from_slice(value);
        }
        bytes.push(0);
    }
    bytes
}

fn required(entries: &[Entry<'_>]) -> Required {
    Settings::read(&printed(entries)).required()
}

const REGISTER: &str = "register.sign";
const COMMIT: &str = "commit.gpgsign";

// REQ-LEDGER-004, ARCHITECTURE section 5.5 "Signing": the nine cases.
#[test]
fn register_sign_decides_and_commit_gpgsign_stands_in_for_it() {
    let states = [None, Some(true), Some(false)];
    let mut cases = 0;
    for of_register in states {
        for of_commits in states {
            let mut entries = Vec::new();
            for (key, state) in [(REGISTER, of_register), (COMMIT, of_commits)] {
                if let Some(state) = state {
                    let value: &[u8] = if state { b"true" } else { b"false" };
                    entries.push((key, Some(value)));
                }
            }
            let expected = match of_register.or(of_commits) {
                Some(true) => Required::Yes,
                Some(false) | None => Required::No,
            };
            assert_eq!(required(&entries), expected, "{entries:?}");
            cases += 1;
        }
    }
    assert_eq!(cases, 9);
}

// REQ-LEDGER-004: a word or a number, as `git config --type=bool` reads it (tried with Git 2.34.8 and 2.56.1).
#[test]
fn a_boolean_is_what_git_takes_for_one() {
    let yes: [&[u8]; 14] = [
        b"true",
        b"TRUE",
        b"Yes",
        b"on",
        b"1",
        b"-1",
        b"+7",
        b"0x10",
        b"010",
        b"2k",
        b"1M",
        b"1g",
        b" 1",
        b"2147483647",
    ];
    let no: [&[u8]; 9] = [
        b"", b"false", b"NO", b"oFf", b"0", b"00", b"0x0", b"-0", b"0k",
    ];
    for value in yes {
        assert_eq!(required(&[(REGISTER, Some(value))]), Required::Yes);
    }
    for value in no {
        assert_eq!(required(&[(REGISTER, Some(value))]), Required::No);
    }
    // A key without a value is true.
    assert_eq!(required(&[(REGISTER, None)]), Required::Yes);
}

// REQ-LEDGER-004: a value that Git would not take is never read as "no", and the key that has it is named.
#[test]
fn a_value_that_is_no_boolean_answers_nothing() {
    let values: [&[u8]; 14] = [
        b"ture",
        b"yes ",
        b"\xff",
        b"1.0",
        b"k",
        b"0x",
        b"08",
        b"1kk",
        b"- 1",
        b"--1",
        b"2g",
        b"2147483648",
        b"99999999999999999999999999",
        "\u{661}".as_bytes(),
    ];
    for value in values {
        let value = Some(value);
        assert_eq!(
            required(&[(REGISTER, value), (COMMIT, Some(b"false"))]),
            Required::Unknown(REGISTER)
        );
        assert_eq!(
            required(&[(COMMIT, value)]),
            Required::Unknown("commit.gpgSign")
        );
        // Nobody asks the second one when the first one answers.
        for (answer, expected) in [(&b"no"[..], Required::No), (b"yes", Required::Yes)] {
            let entries = [(COMMIT, value), (REGISTER, Some(answer))];
            assert_eq!(required(&entries), expected);
        }
        // The last one counts, as Git has it.
        assert_eq!(
            required(&[(REGISTER, value), (REGISTER, Some(b"off"))]),
            Required::No
        );
    }
}

/// The argument that names the key.
fn key(entries: &[Entry<'_>]) -> String {
    let to_sign = to_sign(Settings::read(&printed(entries)).key());
    let args = to_sign.args();
    args.into_iter().find(|arg| arg.starts_with("-S")).unwrap()
}

// REQ-LEDGER-004, ARCHITECTURE section 5.5 "Signing": which key.
#[test]
fn the_key_is_the_users_own() {
    let name: Entry<'_> = ("user.name", Some(b"A U Thor"));
    let email: Entry<'_> = ("user.email", Some(b"a@example.com"));
    fn signing(value: &[u8]) -> Entry<'_> {
        ("user.signingkey", Some(value))
    }
    fn format(value: &[u8]) -> Entry<'_> {
        ("gpg.format", Some(value))
    }
    let own = "-SA U Thor <a@example.com>";
    let cases: [(&[Entry], &str); 17] = [
        // The one that is set, whatever the format.
        (&[name, email, signing(b"ABCD")], "-SABCD"),
        (&[signing(b"~/.ssh/id"), format(b"ssh")], "-S~/.ssh/id"),
        (&[signing(b"-x"), format(b"x509")], "-S-x"),
        (&[signing(b"one"), signing(b"two")], "-Stwo"),
        // Git looks for a key of the committer, who is no person here.
        (&[name, email], own),
        (&[name, email, format(b"openpgp")], own),
        (&[name, email, format(b"x509")], own),
        // Git compares the word as it is, and says what is wrong with one that it does not know.
        (&[name, email, format(b"SSH")], own),
        (&[name, email, format(b"later")], own),
        (&[format(b"ssh"), name, email, format(b"openpgp")], own),
        // With SSH Git asks the agent or a command of the user.
        (&[name, email, format(b"ssh")], "-S"),
        (&[format(b"ssh")], "-S"),
        // Without a name of the user Git says that there is no key.
        (&[], "-S"),
        (&[name], "-S"),
        (&[email], "-S"),
        // What no argument here can have is left to Git, which reads the same setting.
        (&[name, email, signing(b"\xff")], "-S"),
        (&[name, email, ("user.signingkey", None)], "-S"),
    ];
    for (entries, expected) in cases {
        assert_eq!(key(entries), expected, "{entries:?}");
    }
    assert_eq!(key(&[name, email, signing(b"")]), "-S");
}

fn id(digit: char, length: usize) -> String {
    digit.to_string().repeat(length)
}

fn to_sign(key: Key) -> ToSign {
    ToSign {
        tree: TreeId::new(&id('a', 40)).unwrap(),
        parents: vec![CommitId::new(&id('b', 40)).unwrap()],
        at: Time::new(1_766_430_000).unwrap(),
        key,
        place: place(),
    }
}

fn place() -> Run {
    Run::new(1_800_000_000_123_456_789, 4711, 3)
}

// REQ-LEDGER-004, REQ-STORE-004: the one form of the command, whole.
#[test]
fn the_command_has_one_form() {
    let named = |name: &str| {
        let entry = printed(&[("user.signingkey", Some(name.as_bytes()))]);
        Settings::read(&entry).key()
    };
    let (a, b) = (id('a', 40), id('b', 40));
    let start = [
        "-c",
        "i18n.commitEncoding=UTF-8",
        "-c",
        "gitregister.at=1766430000",
        "-c",
        "gitregister.in=1800000000123456789-4711-3",
        "commit-tree",
    ];
    let next = to_sign(named("a key"));
    let expected = [&start[..], &["-Sa key", "-p", &b, &a]].concat();
    assert_eq!(next.args(), expected);
    let first = ToSign {
        parents: Vec::new(),
        ..to_sign(named("k"))
    };
    assert_eq!(first.args(), [&start[..], &["-Sk", &a]].concat());
    // The one that joins two histories, in the order that is asked for.
    let c = id('c', 40);
    let mut join = to_sign(named("k"));
    join.parents.push(CommitId::new(&c).unwrap());
    let expected = [&start[..], &["-Sk", "-p", &b, "-p", &c, &a]].concat();
    assert_eq!(join.args(), expected);
    // No commit of gitregister has more.
    let mut more = join.clone();
    more.parents.push(CommitId::new(&a).unwrap());
    let args = more.args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    assert_eq!(ToSign::time_and_place(&args), None);

    for to_sign in [next, first, join] {
        let args = to_sign.args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let at = |args: &[&str]| ToSign::time_and_place(args);
        assert_eq!(at(&args), Some((to_sign.at, place())));
        // Nothing else of the command is known: no argument may be another, more, or less.
        for place in 0..args.len() {
            let mut less = args.clone();
            less.remove(place);
            assert_eq!(at(&less), None, "{less:?}");
            for other in ["-m", "", "-F", "HEAD", "--gpg-sign", "commit-tree"] {
                let mut more = args.clone();
                more.insert(place, other);
                assert_eq!(at(&more), None, "{more:?}");
                let mut changed = args.clone();
                changed[place] = other;
                assert!(changed == args || at(&changed).is_none(), "{changed:?}");
            }
        }
    }
    // The time, and the name of a directory: nothing that leads to another one.
    let others = [
        (3, "gitregister.at="),
        (3, "gitregister.at=+1"),
        (3, "gitregister.at=01"),
        (3, "gitregister.at=100000000000"),
        (5, "gitregister.in="),
        (5, "gitregister.in=1-2"),
        (5, "gitregister.in=1-2-03"),
        (5, "gitregister.in=1-2-3/.."),
        (5, "gitregister.in=../1-2-3"),
        (5, "gitregister.in=1-2-3-4"),
        (5, "gitregister.in=1-2-3/ledger"),
        (5, "gitregister.at=1-2-3"),
    ];
    for (at, other) in others {
        let mut args = start.to_vec();
        args[at] = other;
        args.extend(["-S", a.as_str()]);
        assert_eq!(ToSign::time_and_place(&args), None, "{other}");
    }
}

// REQ-NFR-006: what is said of the settings for a person who looks for a fault names nobody.
#[test]
fn the_settings_do_not_show_the_key() {
    let printed = printed(&[
        (COMMIT, Some(b"true")),
        ("user.name", Some(b"A U Thor")),
        ("user.email", Some(b"a@example.com")),
    ]);
    let signing = Settings::read(&printed).signing();
    assert_eq!(signing.required, Required::Yes);
    let shown = format!("{signing:?}");
    assert!(shown.contains("Yes") && !shown.contains("Thor") && !shown.contains("example"));
}

// REQ-PRIV-005, REQ-LEDGER-002: the signed commit differs from the one that the store makes by its signature alone.
#[test]
fn the_signed_commit_is_the_one_of_a_draft() {
    let asked = to_sign(Settings::read(b"").key());
    let parent = asked.parents.first().cloned();
    let draft = Draft::ledger(parent, asked.at, [link('1', "codex:a")]);
    let import = draft.import(Run::new(1, 2, 3));
    let stream = String::from_utf8(import.stream().unwrap().to_vec()).unwrap();
    let (name, email) = writer();
    let when = format!("{name} <{email}> {} +0000", asked.at.seconds());
    assert_eq!(when, WHO);
    let message = message();
    let data = format!("data {}\n{message}", message.len());
    let people = format!("author {WHO}\ncommitter {WHO}\n{data}");
    assert!(stream.contains(&people), "{stream}");
}

const WHO: &str = "gitregister <gitregister@localhost> 1766430000 +0000";

fn head(length: usize) -> String {
    let (a, b) = (id('a', length), id('b', length));
    format!("tree {a}\nparent {b}\nauthor {WHO}\ncommitter {WHO}\n")
}

// REQ-LEDGER-004, REQ-PRIV-005: the status of Git says nothing. The commit is taken when it is signed and exactly the one
// that was asked for (Git 2.34.8 can write one without a signature and end with 0).
#[test]
fn only_the_signed_commit_that_was_asked_for_is_taken() {
    let signature = "-----BEGIN SSH SIGNATURE-----\n U1NI\n -----END SSH SIGNATURE-----";
    for (length, header, other) in [
        (40, "gpgsig", "gpgsig-sha256"),
        (64, "gpgsig-sha256", "gpgsig"),
    ] {
        let asked = ToSign {
            tree: TreeId::new(&id('a', length)).unwrap(),
            parents: vec![CommitId::new(&id('b', length)).unwrap()],
            ..to_sign(Settings::read(b"").key())
        };
        let head = head(length);
        let good = format!("{head}{header} {signature}\n\npublish\n");
        assert_eq!(asked.judge(good.as_bytes()), Made::Signed);
        assert!(has_signature(&id_of(length), good.as_bytes()));

        for unsigned in [
            format!("{head}\npublish\n"),
            format!("{head}{header} \n\npublish\n"),
            format!("{head}{header} \n \n\npublish\n"),
            // What a program wrote that signs nothing.
            format!("{head}{header} rubbish\n\npublish\n"),
            format!("{head}{header} -----END SSH SIGNATURE-----\n\npublish\n"),
            // It does not begin where Git looks for it, or it was cut off.
            good.replace(header, &format!("{header} \n")),
            good.replace("-----BEGIN", "-----\n BEGIN"),
            good.replace("\n -----END SSH SIGNATURE-----", ""),
            good.replace("\n U1NI\n -----END SSH SIGNATURE-----", ""),
        ] {
            assert_eq!(asked.judge(unsigned.as_bytes()), Made::NotSigned);
        }
        let bare = format!("{head}\npublish\n");
        assert!(!has_signature(&id_of(length), bare.as_bytes()));

        let changed = [
            good.replace(&id('a', length), &id('c', length)),
            good.replace(&id('b', length), &id('c', length)),
            good.replacen("parent", "parent x\nparent", 1),
            good.replacen(&format!("parent {}\n", id('b', length)), "", 1),
            good.replacen("1766430000", "1766430001", 1),
            good.replace("committer gitregister", "committer A U Thor"),
            good.replacen("author gitregister", "author A U Thor", 1),
            good.replace("publish\n", "publish"),
            good.replace("publish\n", "publish\n\n"),
            good.replace("publish\n", "records\n"),
            good.replace(header, &format!("encoding latin1\n{header}")),
            good.replace("\n\npublish", "\nencoding latin1\n\npublish"),
            good.replace("\n\npublish", "\n\nmore\n\npublish"),
            good.replace(header, other),
            good.replace(header, "mergetag"),
            bare.replace("\n\npublish", "\nencoding latin1\n\npublish"),
            format!("{good}x"),
            format!("x{good}"),
            String::new(),
        ];
        for text in changed {
            assert_eq!(asked.judge(text.as_bytes()), Made::Other, "{text}");
        }
        assert_eq!(asked.judge(b"\xff"), Made::Other);

        // A commit that joins two histories has both, in the order that was asked for.
        let (b, c) = (id('b', length), id('c', length));
        let join = ToSign {
            parents: [&b, &c].map(|id| CommitId::new(id).unwrap()).into(),
            ..asked
        };
        let with = |parents: &str| good.replacen(&format!("parent {b}\n"), parents, 1);
        let both = with(&format!("parent {b}\nparent {c}\n"));
        assert_eq!(join.judge(both.as_bytes()), Made::Signed);
        for other in [
            good.clone(),
            with(&format!("parent {c}\n")),
            with(&format!("parent {c}\nparent {b}\n")),
            with(&format!("parent {b}\nparent {c}\nparent {c}\n")),
        ] {
            assert_eq!(join.judge(other.as_bytes()), Made::Other, "{other}");
        }
    }
}

fn id_of(length: usize) -> CommitId {
    CommitId::new(&id('d', length)).unwrap()
}

// REQ-LEDGER-003: only a header is a signature, and only the one of the format of the repository, as Git reads it.
#[test]
fn a_signature_is_in_the_header_of_the_repository() {
    let is_signed = |length, text: &str| has_signature(&id_of(length), text.as_bytes());
    let rest = "author x\n\nmessage\n";
    assert!(is_signed(40, &format!("tree x\ngpgsig x\n{rest}")));
    assert!(!is_signed(64, &format!("tree x\ngpgsig x\n{rest}")));
    assert!(is_signed(64, &format!("tree x\ngpgsig-sha256 x\n{rest}")));
    assert!(!is_signed(40, &format!("tree x\ngpgsig-sha256 x\n{rest}")));
    for text in [
        "tree x\n\ngpgsig x\n",
        "tree x\nmergetag x\n gpgsig x\n\nm\n",
        "gpgsigx y\n\nm\n",
        "",
    ] {
        assert!(!is_signed(40, text), "{text}");
    }
}
