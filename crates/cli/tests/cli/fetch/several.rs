//! More than one remote, and settings that make a remote unfit.

use super::*;
use crate::write;

// REQ-SYNC-005, REQ-SYNC-007: one remote that fails does not stop the others, each has its lines, and each that was not done
// has one sentence.
#[test]
fn each_remote_stands_for_itself() {
    let pair = Pair::new("sha1");
    let ledger = pair.share(None, &[link(1, 1, 0)]);
    let code = &pair.here.code;
    let gone = pair.here.dir.at("gone.git");
    let empty = pair.here.dir.at("empty.git");
    git("/", &["init", "-q", "--bare", &empty]);
    for (name, url) in [
        ("b-gone", &gone),
        ("a-gone", &gone),
        ("empty", &empty),
        ("off", &gone),
    ] {
        git(code, &["remote", "add", name, url]);
        let fetch = if name == "off" { "false" } else { "true" };
        git(code, &["config", &format!("register.{name}.fetch"), fetch]);
    }
    git(code, &["config", "register.origin.fetch", "true"]);
    let ran = pair.here.run(&["fetch"]);
    assert_eq!(ran.status, 2);
    let first: Vec<&str> = ran
        .out
        .lines()
        .filter(|line| !line.starts_with(' '))
        .collect();
    let merged = format!("origin  merged  ({})", &ledger.as_str()[..10]);
    assert_eq!(
        first,
        [
            "a-gone  unreachable",
            "b-gone  unreachable",
            "empty  no ledger",
            &merged
        ]
    );
    let said: Vec<&str> = ran.err.lines().collect();
    assert_eq!(said.len(), 2, "{}", ran.err);
    assert!(
        said[0].starts_with("gitregister: a-gone: ")
            && said[1].starts_with("gitregister: b-gone: ")
    );

    let ran = pair.here.run(&["fetch", "--json"]);
    assert_eq!(ran.status, 2);
    assert_eq!(text(&about(&ran, "origin"), "fetched"), "unchanged");
    about(&ran, "a-gone");
    let all = text(&ran.json(), "error");
    assert_eq!(
        all,
        "not done: a-gone, b-gone. The error of each says what to do."
    );
}

// REQ-SYNC-009, REQ-SYNC-007: only what makes the fetch itself unsafe or impossible stops it.
#[test]
fn a_setting_that_is_about_a_push_does_not_stop_a_fetch() {
    let url = "remote.origin.url";
    let push = ["remote", "set-url", "--add", "--push", "origin"];
    let cases: [(&[&[&str]], Option<&str>); 9] = [
        (&[&["config", "remote.origin.mirror", "true"]], None),
        (
            &[
                &[&push[..], &["/one"]].concat(),
                &[&push[..], &["/two"]].concat(),
            ],
            None,
        ),
        (
            &[&["config", "--add", "remote.origin.fetch", "+refs/*:refs/x/*"]],
            None,
        ),
        (
            &[&["config", url, "ext::sh -c x"]],
            Some("`remote.origin.url` uses the transport `ext::`"),
        ),
        (&[&["config", url, "fd::17"]], Some("`remote.origin.url`")),
        (
            &[&["config", "--unset", url]],
            Some("`remote.origin.url` is not set"),
        ),
        (
            &[&["config", url, ""]],
            Some("`remote.origin.url` is empty"),
        ),
        (
            &[&["config", "hook.a=b.command", "true"]],
            Some("`hook.a=b`"),
        ),
        (
            &[&["remote", "remove", "origin"]],
            Some("`remote.origin.url` is not set"),
        ),
    ];
    for (commands, setting) in cases {
        let pair = Pair::new("sha1");
        pair.share(None, &[link(1, 1, 0)]);
        // So that the remote is known without Git's own section too.
        git(
            &pair.here.code,
            &["config", "register.origin.fetch", "true"],
        );
        for command in commands {
            git(&pair.here.code, command);
        }
        let config = std::fs::read(format!("{}/.git/config", pair.here.code)).unwrap();
        match setting {
            None => assert_eq!(text(&pair.fetch(0), "fetched"), "merged"),
            Some(setting) => {
                let one = pair.fetch(2);
                assert_eq!(text(&one, "fetched"), "unfit");
                let said = text(&one, "error");
                assert!(said.contains(setting), "{setting}: {said}");
                assert_eq!((pair.kept(), pair.error()), (None, None));
            }
        }
        assert_eq!(
            std::fs::read(format!("{}/.git/config", pair.here.code)).unwrap(),
            config
        );
    }
}

// REQ-SYNC-007: what came is merged also when the setting cannot be written, and the command says that it was not.
#[test]
fn a_setting_that_cannot_be_written_is_said() {
    let pair = Pair::new("sha1");
    pair.share(None, &[link(1, 1, 0)]);
    write(&format!("{}/.git/config.lock", pair.here.code), b"");
    let ran = pair.here.run(&["fetch", "origin"]);
    assert_eq!(ran.status, 2);
    assert!(ran.out.starts_with("origin  merged"), "{}", ran.out);
    assert!(ran.err.contains("register.origin.fetch"), "{}", ran.err);
    assert_eq!(pair.records().len(), 1);
}

// REQ-SYNC-006, ARCHITECTURE section 7.2: nothing is written where a link leads.
#[test]
fn a_link_in_the_state_of_a_remote_stops_that_remote() {
    let pair = Pair::new("sha1");
    pair.share(None, &[link(1, 1, 0)]);
    crate::real(&pair.here.code).ensure_store().unwrap();
    let elsewhere = pair.here.dir.at("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let remotes = format!("{}/state/remotes", pair.here.register());
    std::fs::create_dir_all(&remotes).unwrap();
    std::os::unix::fs::symlink(&elsewhere, format!("{remotes}/origin")).unwrap();
    let one = pair.fetch(2);
    assert_eq!(text(&one, "fetched"), "incomplete");
    assert!(text(&one, "error").contains("is a symbolic link"));
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    assert_eq!(pair.kept(), None);
}
