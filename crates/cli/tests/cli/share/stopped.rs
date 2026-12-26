//! Ends of sharing that something is in the way of, and names that a file system can take for one (ARCHITECTURE section 5.5).

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;

/// Runs `share origin none`, which cannot set the key, and gives what it says. Nothing is shared then all the same.
fn stopped_without_the_key(fixture: &Fixture) -> String {
    let before = settings(fixture);
    let ran = fixture.run(&["share", "origin", "none", "--json"]);
    assert_eq!(ran.status, 2);
    assert!(consent(fixture, "origin").is_none());
    assert_eq!(settings(fixture), before);
    let said = member(&ran.json(), "error").unwrap();
    assert!(said.contains("register.origin.share"), "{said}");
    assert!(ran.err.contains(&said), "{}", ran.err);
    said
}

// REQ-SYNC-001: what every sending needs is the consent, so it goes first. A configuration that cannot be written does not
// keep sharing on.
#[test]
fn sharing_stops_also_when_the_key_cannot_be_set() {
    type Prepare = fn(&Fixture);
    let causes: [Prepare; 2] = [
        // One that was left behind.
        |fixture| fs::write(format!("{}/.git/config.lock", fixture.code), "").unwrap(),
        |fixture| {
            let key = "register.origin.share";
            drop(git(&fixture.code, &["config", "--add", key, "all"]));
        },
    ];
    for prepare in causes {
        let fixture = fixture();
        fixture.ok(&["share", "origin", "all"]);
        prepare(&fixture);
        let said = stopped_without_the_key(&fixture);
        let start = "nothing is shared with origin any more: what was agreed to is removed. But ";
        assert!(said.starts_with(start), "{said}");
        // The second time there is no agreement to take back.
        let said = stopped_without_the_key(&fixture);
        let start = "nothing is shared with origin: nothing is agreed to. But ";
        assert!(said.starts_with(start), "{said}");
    }
}

// REQ-SYNC-001, REQ-SYNC-007: on a file system that takes two names for one, one remote would have the consent of the other.
#[test]
fn names_that_differ_only_in_case_can_only_be_stopped() {
    let fixture = fixture();
    let url = "https://other.example.com/x";
    git(&fixture.code, &["remote", "add", "up", url]);
    fixture.ok(&["share", "origin", "all"]);
    let agreed = fs::read(consent_path(&fixture, "origin")).unwrap();
    git(&fixture.code, &["config", "remote.Origin.url", url]);
    let before = fixture.everything();
    for (remote, other) in [("origin", "Origin"), ("Origin", "origin")] {
        for arguments in [
            &["share", remote, "ledger"][..],
            &["share", remote],
            &["share", "up", "all", "--commits", remote],
            &["fetch", remote],
        ] {
            let ran = fixture.run(arguments);
            assert_eq!(ran.status, 2, "{arguments:?}");
            let names = format!("`remote.{other}` is another remote");
            assert!(ran.err.contains(&names), "{arguments:?}: {}", ran.err);
        }
    }
    assert_eq!(fixture.everything(), before);

    // To stop works for both, and the other one keeps what is its own.
    assert_eq!(
        result(&fixture, &["share", "Origin", "none"]),
        pair("none", "stopped")
    );
    assert!(settings(&fixture).contains(&"register.Origin.share=none".to_string()));
    assert!(settings(&fixture).contains(&"register.origin.share=all".to_string()));
    let left = fs::read(consent_path(&fixture, "origin")).ok();
    assert_eq!(left, Some(agreed));
    assert_eq!(
        result(&fixture, &["share", "origin", "none"]),
        pair("none", "stopped")
    );
    assert!(consent(&fixture, "origin").is_none());
}

/// What the state of all remotes is.
fn states(fixture: &Fixture) -> BTreeMap<PathBuf, Vec<u8>> {
    crate::everything(&format!("{}/state/remotes", fixture.register()))
}

// REQ-SYNC-001: what was agreed to belongs to a name in exactly its letters, whatever the file system takes for one name.
#[test]
fn what_was_agreed_belongs_to_the_letters_of_a_name() {
    let fixture = fixture();
    fixture.ok(&["share", "origin", "all"]);
    // It is found among others.
    for name in ["aa", "other", "zz"] {
        let path = consent_path(&fixture, name);
        fs::create_dir_all(path.trim_end_matches("/consent")).unwrap();
    }
    assert_eq!(
        result(&fixture, &["share", "origin"]),
        pair("all", "unchanged")
    );
    let before = fixture.everything();
    let said = fixture.refused(&["share", "ORIGIN", "none"]);
    assert!(said.contains("no remote 'ORIGIN' here"), "{said}");
    assert_eq!(fixture.everything(), before);

    // A remote that got other letters has nothing yet, and what the old name has is not taken for its own.
    let url = git(&fixture.code, &["config", "remote.origin.url"]);
    git(&fixture.code, &["remote", "remove", "origin"]);
    git(&fixture.code, &["config", "remote.Origin.url", url.trim()]);
    git(&fixture.code, &["config", "register.Origin.share", "all"]);
    let agreed = states(&fixture);
    let is_one_name = fs::exists(consent_path(&fixture, "Origin")).unwrap();
    if is_one_name {
        for arguments in [
            &["share", "Origin", "all"][..],
            &["share", "Origin"],
            &["fetch", "Origin"],
        ] {
            let before = fixture.everything();
            let ran = fixture.run(arguments);
            assert_eq!(ran.status, 2, "{arguments:?}");
            let directory = format!(
                "{:?}",
                format!("{}/state/remotes/origin", fixture.register())
            );
            assert!(ran.err.contains(&directory), "{arguments:?}: {}", ran.err);
            assert!(ran.err.contains("the case of its letters"), "{}", ran.err);
            assert!(!ran.err.contains(SECRET));
            assert_eq!(fixture.everything(), before, "{arguments:?}");
        }
    }
    let ran = fixture.run(&["share", "Origin", "none", "--json"]);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert_eq!(states(&fixture), agreed);
    assert_eq!(
        result(&fixture, &["share", "origin", "none"]),
        pair("none", "stopped")
    );
    assert!(consent(&fixture, "origin").is_none());
    // As the sentence says: with the directory gone the name is as good as any.
    fs::remove_dir_all(format!("{}/state/remotes/origin", fixture.register())).unwrap();
    fixture.ok(&["share", "Origin", "ledger"]);
    assert_eq!(
        result(&fixture, &["share", "Origin"]),
        pair("ledger", "unchanged")
    );
}

// REQ-SYNC-001: a file that Git reads after that of the repository can have the key too. Nothing is shared then, but the
// level is still there for a `share` without one.
#[test]
fn a_level_that_another_file_still_has_is_named() {
    type Prepare = fn(&Fixture) -> String;
    let key = "register.origin.share";
    let causes: [Prepare; 2] = [
        |fixture| {
            let on = ["config", "extensions.worktreeConfig", "true"];
            git(&fixture.code, &on);
            let set = ["config", "--worktree", "register.origin.share", "ledger"];
            git(&fixture.code, &set);
            format!("{}/.git/config.worktree", fixture.code)
        },
        |fixture| {
            let more = format!("{}/.git/more config", fixture.code);
            let set = ["config", "--file", &more, "register.origin.share", "ledger"];
            git(&fixture.code, &set);
            git(&fixture.code, &["config", "include.path", &more]);
            more
        },
    ];
    for prepare in causes {
        let fixture = fixture();
        fixture.ok(&["share", "origin", "ledger"]);
        let file = prepare(&fixture);
        let starts = [
            "nothing is shared with origin any more: what was agreed to is removed. But ",
            "nothing is shared with origin: nothing is agreed to. But ",
        ];
        for start in starts {
            let ran = fixture.run(&["share", "origin", "none", "--json"]);
            assert_eq!(ran.status, 2);
            assert!(consent(&fixture, "origin").is_none());
            let said = member(&ran.json(), "error").unwrap();
            assert!(said.starts_with(start), "{said}");
            for part in [key, "'ledger'", &format!("{file:?}")] {
                assert!(said.contains(part), "{part}: {said}");
            }
            assert!(ran.err.contains(&said), "{}", ran.err);
            assert!(settings(&fixture).contains(&format!("{key}=none")));
        }
        // As the sentence says.
        git(
            &fixture.code,
            &["config", "--file", &file, "--unset-all", key],
        );
        fixture.ok(&["share", "origin", "none"]);
        assert_eq!(
            result(&fixture, &["share", "origin"]),
            pair("none", "not shared")
        );
    }
}

// REQ-SYNC-001: a `none` that comes from another place does not hide that the file of the repository has a level. A second
// worktree or an older Git would read that one.
#[test]
fn the_file_of_the_repository_never_keeps_a_level() {
    let key = "register.origin.share";
    let values = |fixture: &Fixture| {
        let get = ["config", "--local", "--get-all", key];
        git(&fixture.code, &get)
    };
    let fixture = fixture();
    let on = ["config", "extensions.worktreeConfig", "true"];
    git(&fixture.code, &on);
    git(&fixture.code, &["config", "--worktree", key, "none"]);
    // Whether something was agreed to or not.
    for level in ["ledger", "all"] {
        git(&fixture.code, &["config", "--local", key, level]);
        assert_eq!(
            result(&fixture, &["share", "origin", "none"]),
            pair("none", "stopped")
        );
        assert_eq!(values(&fixture), "none\n");
    }
    let before = fixture.everything();
    assert_eq!(
        result(&fixture, &["share", "origin", "none"]),
        pair("none", "unchanged")
    );
    assert_eq!(fixture.everything(), before);
    // The same when only the other place has the key at all.
    git(&fixture.code, &["config", "--local", "--unset", key]);
    assert_eq!(
        result(&fixture, &["share", "origin", "none"]),
        pair("none", "stopped")
    );
    assert_eq!(values(&fixture), "none\n");

    // Two values in the file itself, of which the last one says none: Git does not set a key like that.
    git(&fixture.code, &["config", "--local", key, "ledger"]);
    git(&fixture.code, &["config", "--local", "--add", key, "none"]);
    let said = stopped_without_the_key(&fixture);
    let start = "nothing is shared with origin: nothing is agreed to. But ";
    assert!(said.starts_with(start), "{said}");
    // As the sentence says, it can be looked for and put right.
    assert!(said.contains("whether it has several values"), "{said}");
    git(&fixture.code, &["config", "--local", "--unset-all", key]);
    fixture.ok(&["share", "origin", "none"]);
    assert_eq!(values(&fixture), "none\n");
}

// REQ-SYNC-001: two URLs that look the same when they are shown are not said to be different ones.
#[test]
fn urls_that_differ_in_what_is_not_shown_are_said_to() {
    let fixture = fixture();
    let push = "https://eve:other@git.example.com/code.git";
    let set = ["remote", "set-url", "--push", "origin", push];
    git(&fixture.code, &set);
    let out = fixture.ok(&["share", "origin", "ledger"]);
    let shown = "https://git.example.com/code.git\n";
    assert_eq!(out.matches(shown).count(), 2, "{out}");
    assert_eq!(out.matches("one repository").count(), 1, "{out}");
    let says = "\nThe two URLs differ only in a part that is not shown, ";
    assert!(out.contains(says), "{out}");
    assert!(
        !out.contains("not the same") && !out.contains("eve:"),
        "{out}"
    );
    // Two repositories directly under a host look the same too, when each has an `@` in its name.
    for (key, url) in [
        ("url", "git@host:a@v2.git"),
        ("pushurl", "git@host:b@v2.git"),
    ] {
        git(
            &fixture.code,
            &["config", &format!("remote.origin.{key}"), url],
        );
    }
    let out = fixture.ok(&["share", "origin", "ledger"]);
    assert_eq!(out.matches("host:v2.git\n").count(), 2, "{out}");
    assert!(out.contains(says) && !out.contains("password"), "{out}");
}

// REQ-SYNC-001: `none` in the configuration of one worktree hides a level that every other worktree still reads (fifth audit
// of M4-2b).
#[test]
fn a_level_that_only_other_worktrees_read_is_named() {
    let key = "register.origin.share";
    let fixture = fixture();
    fixture.ok(&["share", "origin", "ledger"]);
    let linked = fixture.dir.at("linked");
    git(
        &fixture.code,
        &["worktree", "add", "-q", "--detach", &linked],
    );
    git(
        &fixture.code,
        &["config", "extensions.worktreeConfig", "true"],
    );
    git(&fixture.code, &["config", "--worktree", key, "none"]);
    let more = format!("{}/.git/more config", fixture.code);
    git(&fixture.code, &["config", "--file", &more, key, "ledger"]);
    git(&fixture.code, &["config", "include.path", &more]);
    for start in [
        "nothing is shared with origin any more: what was agreed to is removed. But ",
        "nothing is shared with origin: nothing is agreed to. But ",
    ] {
        assert_eq!(git(&linked, &["config", key]), "ledger\n");
        let ran = fixture.run(&["share", "origin", "none", "--json"]);
        assert_eq!(ran.status, 2, "{}", ran.out);
        assert!(consent(&fixture, "origin").is_none());
        let said = member(&ran.json(), "error").unwrap();
        assert!(said.starts_with(start), "{said}");
        for part in [
            key,
            "'ledger'",
            &format!("{more:?}"),
            "every other worktree",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
    }
    // As the sentence says.
    git(
        &fixture.code,
        &["config", "--file", &more, "--unset-all", key],
    );
    fixture.ok(&["share", "origin", "none"]);
    assert_eq!(git(&linked, &["config", key]), "none\n");
}
