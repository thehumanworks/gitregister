//! What a person typed and an error repeats: a URL can have a password in it (REQ-NFR-006).

use register_cli::table::{COMMANDS, Command};

use crate::{Fixture, Ran, git};

/// Two forms of a login. In the second one Git takes the `?` for a part of the password.
const URLS: [&str; 2] = [
    "https://ada:hunter2pw@host.test/x",
    "ssh://ada:12?hunter2pw@host.test/x",
];

fn fixture() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    git(
        &fixture.code,
        &["commit", "-q", "--allow-empty", "-m", "One"],
    );
    git(&fixture.code, &["remote", "add", "origin", "/none.git"]);
    fixture
}

fn assert_has_no_login(ran: &Ran, arguments: &[&str]) {
    for text in [&ran.out, &ran.err] {
        for part in ["ada", "hunter", "2pw"] {
            assert!(!text.contains(part), "{arguments:?}: {text}");
        }
    }
}

/// Every call of a command with this argument in one of its places.
fn calls<'a>(command: &'static Command, url: &'a str, option: &'a str) -> Vec<Vec<&'a str>> {
    let name = command.name;
    let mut calls = vec![vec![name, option], vec![name, url, url, url, url]];
    // An argument that is right lets the next one be looked at.
    for before in [
        &[][..],
        &["HEAD"],
        &["sync"],
        &["comment"],
        &["origin"],
        &["my-agent:s1"],
    ] {
        for after in [&[][..], &["HEAD"], &["f"], &["ledger"]] {
            calls.push([&[name], before, &[url], after].concat());
            for option in command
                .options
                .iter()
                .filter(|option| option.value.is_some())
            {
                calls.push([&[name], before, &[option.name, url], after].concat());
            }
        }
    }
    calls
}

// REQ-NFR-006: no place of a URL in the arguments of any command brings its login into the output or an error.
#[test]
fn no_error_repeats_the_login_of_a_url() {
    let fixture = fixture();
    for url in URLS {
        let (option, inside) = (format!("--{url}"), format!("--option={url}"));
        let behind = format!("forge:{url}");
        for arguments in [
            &[url][..],
            &[&option],
            &[&inside],
            &[&behind],
            &["--json", url],
        ] {
            let ran = fixture.run(arguments);
            assert_eq!(ran.status, 2, "{arguments:?}");
            assert_has_no_login(&ran, arguments);
        }
        for command in COMMANDS {
            for mut arguments in calls(command, url, &option) {
                assert_has_no_login(&fixture.run(&arguments), &arguments);
                if command.json {
                    arguments.push("--json");
                    assert_has_no_login(&fixture.run(&arguments), &arguments);
                }
            }
        }
    }
}

// REQ-NFR-006, REQ-INST-005: the rest of the URL still tells which argument is meant.
#[test]
fn an_error_repeats_the_rest_of_a_url() {
    let fixture = fixture();
    let url = URLS[0];
    let shown = "https://host.test/x";
    for (arguments, words) in [
        (&[url][..], format!("there is no command '{shown}'.")),
        (&["help", url], format!("there is no command '{shown}'.")),
        (
            &["log", "--https://ada:hunter2pw@host.test/x"],
            format!("'log' has no option '--{shown}'."),
        ),
        // The `=` belongs to the password, and what stands before it is a part of it.
        (
            &["--https://ada:12=hunter2pw@host.test/x"],
            format!("there is no option '--{shown}'."),
        ),
        (
            &["show", url],
            format!("'{shown}' names no commit of this repository."),
        ),
        (
            &["import", url],
            format!("\"{shown}\" is not there. Check the path."),
        ),
        (
            &["redact", "--check", url],
            format!("\"{shown}\" is not there. Check the path."),
        ),
        (
            &["redact", url],
            format!("Run 'gitregister redact --check {shown}'."),
        ),
    ] {
        let ran = fixture.run(arguments);
        assert_eq!(ran.status, 2);
        assert!(ran.err.contains(&words), "{}", ran.err);
        assert_has_no_login(&ran, arguments);
    }
}

// REQ-NFR-006: Git's own words name the file too, in a form that is no URL any more.
#[test]
fn gits_words_about_a_url_are_not_passed_on() {
    let fixture = fixture();
    for url in URLS {
        let place = format!("{url}:1");
        for arguments in [
            &["blame", url][..],
            &["blame", "HEAD", url],
            &["why", &place],
        ] {
            let ran = fixture.run(arguments);
            assert_eq!(ran.status, 2);
            assert_has_no_login(&ran, arguments);
            assert!(ran.err.contains("Run 'git blame' "), "{}", ran.err);
        }
    }
    let ran = fixture.run(&["blame", "gone"]);
    assert!(
        ran.err.contains("Git says: fatal: no such path"),
        "{}",
        ran.err
    );
}

// REQ-NFR-006: a transcript that is right, with an option that is a URL.
#[test]
fn import_does_not_repeat_the_login_of_a_url() {
    let fixture = fixture();
    let file = fixture.dir.at("t.jsonl");
    let line = r#"{"gitregister":"transcript","v":1,"provider":"my-agent","session":"s1"}"#;
    let entry = r#"{"kind":"prompt","at":"2026-09-29T17:38:18Z","text":"Hello"}"#;
    std::fs::write(&file, format!("{line}\n{entry}\n")).unwrap();
    for option in ["--provider", "--format"] {
        let arguments = ["import", &file, option, URLS[0]];
        let ran = fixture.run(&arguments);
        assert_eq!(ran.status, 2);
        assert_has_no_login(&ran, &arguments);
    }
    let ran = fixture.run(&["import", &file, "--provider", URLS[0]]);
    let words = "--provider says 'https://host.test/x', and the file says 'my-agent'.";
    assert!(ran.err.contains(words), "{}", ran.err);
}
