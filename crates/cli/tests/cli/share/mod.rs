//! `share`: what it shows, what it writes, and what it refuses (ARCHITECTURE section 5.5).

mod stopped;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use register_core::event::RemoteName;
use register_core::ids::Time;
use register_core::json::Json;
use register_core::sync::consent::{Consent, Resolved, Standing, standing};
use register_core::sync::{Level, Parsed};
use register_host::transport::Transport;

use crate::disturbed::{Disturbed, Fault};
use crate::support::Footprint;
use crate::{Fixture, copy, git, real, run_on};

const SECRET: &str = "hunter2hunter2";

/// A repository whose remote `origin` has a URL with a password, and without a register.
fn fixture() -> Fixture {
    let fixture = Fixture::new("sha1");
    let url = format!("https://ada:{SECRET}@git.example.com/code.git?token={SECRET}");
    git(&fixture.code, &["remote", "add", "origin", &url]);
    fixture
}

/// The settings of gitregister in the configuration of the repository.
fn settings(fixture: &Fixture) -> Vec<String> {
    let all = git(&fixture.code, &["config", "--local", "--list"]);
    let ours = all.lines().filter(|line| line.starts_with("register."));
    let mut ours: Vec<String> = ours.map(str::to_string).collect();
    ours.sort();
    ours
}

fn consent_path(fixture: &Fixture, remote: &str) -> String {
    format!("{}/state/remotes/{remote}/consent", fixture.register())
}

fn consent(fixture: &Fixture, remote: &str) -> Option<Consent> {
    let bytes = fs::read(consent_path(fixture, remote)).ok()?;
    let Ok(Parsed::Known(consent)) = Consent::parse(&bytes) else {
        panic!("not a consent");
    };
    Some(consent)
}

/// Whether anything may be sent to `origin`, as `sync` will ask it: by what is on the disk now.
fn stands(fixture: &Fixture) -> Standing {
    let get = |key: &str| {
        let all = settings(fixture).into_iter().rev();
        let start = format!("register.origin.{key}=");
        all.filter_map(|line| line.strip_prefix(&start).map(str::to_string))
            .next()
    };
    let (mut host, layout) = (real(&fixture.code), fixture.layout());
    let origin = RemoteName::new("origin").unwrap();
    let place = Transport::new(&mut host, &layout).remote(&origin).unwrap();
    let commits = get("commits").and_then(|name| RemoteName::new(&name));
    let level = get("share").map_or(Level::None, |level| Level::parse(&level).unwrap());
    let now = Resolved {
        fetch: place.fetch_urls(),
        push: place.push_urls(),
        commits: commits.as_ref(),
    };
    standing(consent(fixture, "origin").as_ref(), level, now)
}

fn member(document: &Json, name: &str) -> Option<String> {
    let Some(Json::String(text)) = document.get(name) else {
        return None;
    };
    Some(text.clone())
}

fn result(fixture: &Fixture, arguments: &[&str]) -> (String, String) {
    let ran = fixture.run(&[arguments, &["--json"]].concat());
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{arguments:?}");
    assert!(!ran.out.contains(SECRET), "{}", ran.out);
    let document = ran.json();
    let of = |name| member(&document, name).unwrap();
    (of("level"), of("result"))
}

fn pair(level: &str, result: &str) -> (String, String) {
    (level.to_string(), result.to_string())
}

// REQ-SYNC-001, REQ-SYNC-002: what is shown is what is agreed, and nothing else is changed.
#[test]
fn sharing_is_shown_and_then_recorded() {
    let fixture = fixture();
    let before = Footprint::of(&fixture.code);
    let mut machine = Disturbed::new(&fixture.code);
    let ran = run_on(&["share", "origin", "ledger"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let out = ran.out;
    assert!(!out.contains(SECRET) && !out.contains("ada"), "{out}");
    assert_eq!(out, READ_ONCE);
    let expected = ["register.origin.fetch=true", "register.origin.share=ledger"];
    assert_eq!(settings(&fixture), expected);
    let path = consent_path(&fixture, "origin");
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let agreed = consent(&fixture, "origin").unwrap();
    assert_eq!((agreed.level(), agreed.commits()), (Level::Ledger, None));
    assert_eq!(agreed.at(), Time::new(1_800_000_000).unwrap());
    assert_eq!(stands(&fixture), Standing::Good(Level::Ledger));

    // The second run and the one without a level say the same and write nothing.
    let state = fixture.everything();
    for arguments in [&["share", "origin", "ledger"][..], &["share", "origin"]] {
        let again = fixture.ok(arguments);
        assert_eq!(
            again,
            out.replacen("origin: shared", "origin: unchanged", 1)
        );
        assert_eq!(result(&fixture, arguments), pair("ledger", "unchanged"));
        assert_eq!(fixture.everything(), state);
    }

    // The level can go up and down, each time with a new agreement.
    for level in ["all", "ledger"] {
        assert_eq!(
            result(&fixture, &["share", "origin", level]),
            pair(level, "shared")
        );
        assert_eq!(consent(&fixture, "origin").unwrap().level().as_str(), level);
    }

    let out = fixture.ok(&["share", "origin", "none"]);
    assert!(out.starts_with("origin: stopped\n"), "{out}");
    assert!(out.contains("Nothing is sent there.\n"));
    assert!(out.contains("\nNothing was removed from the remote: what was sent stays there. 'gitregister purge' is for that.\n"));
    assert!(!fs::exists(&path).unwrap());
    let expected = ["register.origin.fetch=true", "register.origin.share=none"];
    assert_eq!(settings(&fixture), expected);
    assert_eq!(stands(&fixture), Standing::Never);
    let unchanged = pair("none", "unchanged");
    assert_eq!(result(&fixture, &["share", "origin", "none"]), unchanged);

    git(
        &fixture.code,
        &["config", "--local", "--remove-section", "register.origin"],
    );
    assert_eq!(Footprint::of(&fixture.code), before);
}

const READ_ONCE: &str = "\
origin: shared
  fetch    https://git.example.com/code.git
  push     https://git.example.com/code.git
  level    ledger: The ledger goes there: which commit belongs to which session, as IDs, evidence tags and numbers, and no text of a person.
Whoever can read the repository at these URLs can read what is sent.
gitregister cannot see who that is.
What was sent cannot be taken back from a copy that somebody made.
See what would be sent: git register sync --dry-run origin
";

// REQ-SYNC-001: a look records nothing and makes nothing.
#[test]
fn a_look_writes_nothing() {
    let fixture = fixture();
    let before = fixture.everything();
    let out = fixture.ok(&["share", "origin"]);
    assert!(out.starts_with("origin: not shared\n"), "{out}");
    let both = "run 'gitregister share origin ledger' or 'gitregister share origin all'.";
    assert!(out.contains(both), "{out}");
    let commits = fixture.ok(&["share", "origin", "--commits", "origin"]);
    let both = "run 'gitregister share origin ledger --commits origin' or 'gitregister share origin all --commits origin'.";
    assert!(commits.contains(both), "{commits}");
    assert_eq!(
        result(&fixture, &["share", "origin"]),
        pair("none", "not shared")
    );
    assert_eq!(fixture.everything(), before);

    // A level that does not exist shares nothing.
    git(&fixture.code, &["config", "register.origin.share", "most"]);
    assert_eq!(
        result(&fixture, &["share", "origin"]),
        pair("none", "not shared")
    );
    // To stop needs no register.
    assert_eq!(
        result(&fixture, &["share", "origin", "none"]),
        pair("none", "stopped")
    );
    assert!(!fs::exists(fixture.register()).unwrap());
}

// REQ-SYNC-001: other URLs need the command again, and then it stands for those.
#[test]
fn a_consent_is_renewed_for_other_urls() {
    let fixture = fixture();
    fixture.ok(&["share", "origin", "all"]);
    // What was accepted from the remote belongs to its name.
    let trusted = consent_path(&fixture, "origin").replace("/consent", "/trusted");
    fs::write(&trusted, "x").unwrap();
    git(
        &fixture.code,
        &["remote", "set-url", "origin", "https://new.example.com/x"],
    );
    assert_ne!(stands(&fixture), Standing::Good(Level::All));
    let out = fixture.ok(&["share", "origin"]);
    assert!(out.starts_with("origin: shared\n"), "{out}");
    assert!(out.contains("'gitregister sync --restore origin' brings the records to it."));
    assert!(!out.contains("one repository"), "{out}");
    assert_eq!(stands(&fixture), Standing::Good(Level::All));
    assert_eq!(fs::read(&trusted).unwrap(), b"x");
    let again = fixture.ok(&["share", "origin"]);
    assert!(again.starts_with("origin: unchanged\n") && !again.contains("--restore"));

    let set = [
        "remote",
        "set-url",
        "--push",
        "origin",
        "git@new.example.com:x",
    ];
    git(&fixture.code, &set);
    let out = fixture.ok(&["share", "origin"]);
    assert_eq!(out.matches("one repository").count(), 1);
    assert!(out.contains("\n  push     new.example.com:x\n"), "{out}");
    // The path is what the user agrees to, whole, but for what can be a password before its first `/`.
    let person = format!("me@example.com:{SECRET}@host.example/x");
    for (url, shown) in [
        (
            "git@new.example.com:org/repo@v2.git",
            "new.example.com:org/repo@v2.git",
        ),
        (&person, "example.com:host.example/x"),
        ("git@new.example.com:repo@v2.git", "new.example.com:v2.git"),
    ] {
        git(
            &fixture.code,
            &["remote", "set-url", "--push", "origin", url],
        );
        let out = fixture.ok(&["share", "origin"]);
        assert!(out.contains(&format!("\n  push     {shown}\n")), "{out}");
        let ran = fixture.run(&["share", "origin", "--json"]);
        assert!(
            ran.out.contains(&format!("\"push\":[\"{shown}\"]")),
            "{}",
            ran.out
        );
        assert!(!out.contains(SECRET) && !ran.out.contains(SECRET));
    }
}

// REQ-SYNC-002: the remote that has the code is shown, agreed, and kept.
#[test]
fn the_remote_with_the_code_is_part_of_what_is_agreed() {
    let fixture = fixture();
    git(
        &fixture.code,
        &["remote", "add", "up", "https://up.example.com/x"],
    );
    let out = fixture.ok(&["share", "origin", "all", "--commits", "up"]);
    let line = "\n  commits  up: what is on its branches and tags counts as published\n";
    assert!(out.contains(line), "{out}");
    for arguments in [&["share", "origin"][..], &["share", "origin", "ledger"]] {
        let ran = fixture.run(&[arguments, &["--json"]].concat());
        assert_eq!(member(&ran.json(), "commits").as_deref(), Some("up"));
        let agreed = consent(&fixture, "origin").unwrap();
        assert_eq!(agreed.commits().unwrap().as_str(), "up");
    }
    assert!(settings(&fixture).contains(&"register.origin.commits=up".to_string()));
    // Changed by hand, it has to be agreed to again.
    git(
        &fixture.code,
        &["config", "register.origin.commits", "origin"],
    );
    assert_eq!(
        result(&fixture, &["share", "origin"]),
        pair("ledger", "shared")
    );
    assert_eq!(
        consent(&fixture, "origin")
            .unwrap()
            .commits()
            .unwrap()
            .as_str(),
        "origin"
    );

    let before = fixture.everything();
    for (value, says) in [
        ("a b", "register.origin.commits is not the name of a remote"),
        ("gone", "there is no remote 'gone' here"),
    ] {
        git(&fixture.code, &["config", "register.origin.commits", value]);
        let refused = fixture.refused(&["share", "origin", "all"]);
        assert!(refused.contains(says), "{refused}");
    }
    git(
        &fixture.code,
        &["config", "register.origin.commits", "origin"],
    );
    assert_eq!(fixture.everything(), before);
}

// REQ-SYNC-001, REQ-SYNC-009: a remote that cannot be made safe is refused before anything is written.
#[test]
fn an_unfit_remote_is_refused_with_its_setting() {
    let url = "remote.origin.url";
    let two: &[&[&str]] = &[
        &["remote", "set-url", "--add", "--push", "origin", "/one"],
        &["remote", "set-url", "--add", "--push", "origin", "/two"],
    ];
    let cases: [(&[&[&str]], &str); 10] = [
        (
            &[&["config", "remote.origin.mirror", "true"]],
            "`remote.origin.mirror`",
        ),
        (two, "`remote.origin.pushurl`"),
        (&[&["config", "--add", url, "/two"]], "`remote.origin.url`"),
        (
            &[&["config", "--add", "remote.origin.fetch", "+refs/*:refs/x/*"]],
            "`remote.origin.fetch`",
        ),
        (&[&["config", url, "ext::sh -c x"]], "`ext::`"),
        (&[&["config", url, "fd::17"]], "`fd::`"),
        (&[&["config", "--unset", url]], "`remote.origin.url`"),
        (&[&["config", url, ""]], "`remote.origin.url`"),
        (&[&["config", "hook.a=b.command", "true"]], "`hook.a=b`"),
        (
            &[&["remote", "remove", "origin"]],
            "no remote 'origin' here",
        ),
    ];
    for (commands, setting) in cases {
        let fixture = fixture();
        for command in commands {
            git(&fixture.code, command);
        }
        let before = fixture.everything();
        for level in [&["ledger"][..], &["all"], &[]] {
            let said = fixture.refused(&[&["share", "origin"], level].concat());
            assert!(said.contains(setting), "{setting}: {said}");
            assert!(!said.contains(SECRET), "{said}");
            assert_eq!(fixture.everything(), before, "{setting}");
        }
    }
}

// REQ-SYNC-001: whatever became of a remote, sharing with it can be stopped.
#[test]
fn sharing_can_be_stopped_for_an_unfit_remote_and_one_that_is_gone() {
    for command in [
        &["config", "remote.origin.url", "fd::17"][..],
        &["config", "remote.origin.mirror", "true"],
        &["remote", "remove", "origin"],
    ] {
        let fixture = fixture();
        fixture.ok(&["share", "origin", "all"]);
        git(&fixture.code, command);
        assert_eq!(
            result(&fixture, &["share", "origin", "none"]),
            pair("none", "stopped")
        );
        assert!(consent(&fixture, "origin").is_none());
        assert!(settings(&fixture).contains(&"register.origin.share=none".to_string()));
    }
    // One that never was is a typing error.
    let fixture = fixture();
    let before = fixture.everything();
    fixture.refused(&["share", "nowhere", "none"]);
    assert_eq!(fixture.everything(), before);
}

// REQ-SYNC-001: of a name that is no remote any more, a consent or a state alone is enough to stop it, and only `none` takes
// such a name. When nothing of it is left, it is a name like any other that was never there.
#[test]
fn a_name_that_is_no_remote_can_be_stopped_while_something_of_it_is_left() {
    for file in ["consent", "trusted", "error", "pushed"] {
        let fixture = fixture();
        fixture.ok(&["share", "origin", "all"]);
        let directory = format!("{}/state/remotes/origin", fixture.register());
        let consent_bytes = fs::read(consent_path(&fixture, "origin")).unwrap();
        fs::remove_file(consent_path(&fixture, "origin")).unwrap();
        fs::write(format!("{directory}/{file}"), consent_bytes).unwrap();
        git(&fixture.code, &["remote", "remove", "origin"]);
        git(
            &fixture.code,
            &["config", "--local", "--remove-section", "register.origin"],
        );
        let before = fixture.everything();
        for arguments in [
            &["share", "origin", "ledger"][..],
            &["share", "origin"],
            &["fetch", "origin"],
        ] {
            let said = fixture.refused(arguments);
            assert!(said.contains("no remote 'origin' here"), "{said}");
        }
        assert_eq!(fixture.everything(), before);
        let stopped = self::result(&fixture, &["share", "origin", "none"]);
        assert_eq!(stopped, pair("none", "stopped"), "{file}");
        assert!(consent(&fixture, "origin").is_none());

        fs::remove_dir_all(&directory).unwrap();
        git(
            &fixture.code,
            &["config", "--local", "--remove-section", "register.origin"],
        );
        // An empty directory is nothing that is left.
        for has_directory in [false, true] {
            if has_directory {
                fs::create_dir_all(&directory).unwrap();
            }
            let before = fixture.everything();
            let said = fixture.refused(&["share", "origin", "none"]);
            assert!(said.contains("no remote 'origin' here"), "{said}");
            assert_eq!(fixture.everything(), before);
        }
        // Each of the settings is something, also the one that only `sync` reads.
        for key in ["share", "fetch", "commits", "auto"] {
            let key = format!("register.origin.{key}");
            git(&fixture.code, &["config", &key, "none"]);
            fixture.ok(&["share", "origin", "none"]);
            let section = ["config", "--remove-section", "register.origin"];
            git(&fixture.code, &section);
        }
    }
}

// REQ-SYNC-001, REQ-INST-005: arguments that make no sense change nothing, and no message repeats a password.
#[test]
fn arguments_that_make_no_sense_are_refused() {
    let fixture = fixture();
    let before = fixture.everything();
    let url = format!("https://ada:{SECRET}@example.com/x");
    for (arguments, says) in [
        (&["share"][..], "<remote> is missing"),
        (&["share", "origin", "most"], "'most' is no level"),
        (&["share", "origin", &url], "is no level"),
        (
            &["share", &url, "all"],
            "there is no remote 'https://example.com/x'",
        ),
        (
            &["share", "origin", "none", "--commits", "origin"],
            "'--commits' goes with",
        ),
        (
            &["share", "origin", "all", "--commits", "nowhere"],
            "no remote 'nowhere'",
        ),
        (&["share", "a/b", "all"], "there is no remote 'a/b'"),
    ] {
        let said = fixture.refused(arguments);
        assert!(said.contains(says), "{says}: {said}");
        assert!(!said.contains(SECRET), "{said}");
        assert_eq!(fixture.everything(), before);
    }
    let long = format!("https://example.com/{}", "x".repeat(4096));
    git(&fixture.code, &["config", "remote.origin.url", &long]);
    let said = fixture.refused(&["share", "origin", "all"]);
    assert!(said.contains("longer than 4,096 bytes"), "{said}");
    assert!(settings(&fixture).is_empty() && !fs::exists(fixture.register()).unwrap());
    // The longest one is kept, and read again.
    git(
        &fixture.code,
        &["config", "remote.origin.url", &long[..4096]],
    );
    for result in ["shared", "unchanged"] {
        assert_eq!(
            self::result(&fixture, &["share", "origin", "all"]),
            pair("all", result)
        );
    }
}

// REQ-SYNC-001: a key with two values cannot be set, and then there is no consent.
#[test]
fn a_key_that_git_does_not_set_stops_the_command() {
    let fixture = fixture();
    for value in ["ledger", "none"] {
        git(
            &fixture.code,
            &["config", "--add", "register.origin.share", value],
        );
    }
    let said = fixture.refused(&["share", "origin", "all"]);
    let key = "git config --show-origin --get-all register.origin.share";
    assert!(said.contains(key), "{said}");
    assert!(consent(&fixture, "origin").is_none());
}

// REQ-SYNC-001, ARCHITECTURE section 7.2: nothing is written where a link leads.
#[test]
fn a_link_in_the_state_of_a_remote_is_refused() {
    let fixture = fixture();
    fixture.ok(&["share", "origin", "ledger"]);
    let consent = consent_path(&fixture, "origin");
    let directory = consent.strip_suffix("/consent").unwrap();
    let elsewhere = fixture.dir.at("elsewhere");
    fs::rename(directory, &elsewhere).unwrap();
    let link = |from: &str, to: &str| std::os::unix::fs::symlink(from, to).unwrap();
    link(&elsewhere, directory);
    let said = fixture.refused(&["share", "origin", "all"]);
    assert!(
        said.contains(&format!("{directory:?} is a symbolic link")),
        "{said}"
    );
    fs::remove_file(directory).unwrap();
    fs::create_dir(directory).unwrap();
    link(&format!("{elsewhere}/consent"), &consent);
    let said = fixture.refused(&["share", "origin", "none"]);
    assert!(
        said.contains(&format!("{consent:?} is a symbolic link")),
        "{said}"
    );
}

// REQ-SYNC-001: a command that ends anywhere before its end leaves nothing enabled that was not agreed to before, and the
// next one does the rest. The old agreement is for less, for other URLs, or was taken back only in half.
#[test]
fn an_interrupted_share_enables_nothing() {
    type Prepare = fn(&Fixture);
    let cases: [Prepare; 4] = [
        |_| {},
        |fixture| drop(fixture.ok(&["share", "origin", "ledger"])),
        |fixture| {
            fixture.ok(&["share", "origin", "all"]);
            git(&fixture.code, &["remote", "set-url", "origin", "/new"]);
        },
        |fixture| {
            fixture.ok(&["share", "origin", "all"]);
            git(&fixture.code, &["config", "register.origin.share", "none"]);
        },
    ];
    for (number, prepare) in cases.into_iter().enumerate() {
        let fixture = fixture();
        prepare(&fixture);
        let (register, config) = (fixture.register(), format!("{}/.git/config", fixture.code));
        let (start, old_config) = (fixture.dir.at("start"), fs::read(&config).unwrap());
        let had_register = fs::exists(&register).unwrap();
        if had_register {
            copy(&register, &start);
        }
        let share = |fault| {
            match had_register {
                true => copy(&start, &register),
                false => drop(fs::remove_dir_all(&register)),
            }
            fs::write(&config, &old_config).unwrap();
            let mut machine = Disturbed::new(&fixture.code);
            machine.fault = fault;
            let ran = run_on(&["share", "origin", "all"], &mut machine);
            (ran, machine.calls)
        };
        let (ran, calls) = share(None);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert!((10..40).contains(&calls), "{calls}");
        let left = || {
            (
                settings(&fixture),
                fs::read(consent_path(&fixture, "origin")).unwrap(),
            )
        };
        let expected = left();
        let mut enabled = 0;
        for at in 1..=calls {
            for fault in [Fault::Fails, Fault::EndsAfter] {
                let (ran, _) = share(Some((at, fault)));
                if stands(&fixture) == Standing::Good(Level::All) {
                    // Only the last write enables it.
                    assert!(at == calls, "case {number}: {fault:?} at {at} of {calls}");
                    enabled += 1;
                }
                assert_eq!(ran.status, 2, "case {number}: {fault:?} at {at}");
                let mut machine = Disturbed::new(&fixture.code);
                let ran = run_on(&["share", "origin", "all"], &mut machine);
                assert_eq!(ran.status, 0, "{}", ran.err);
                assert_eq!(left(), expected, "case {number}: {fault:?} at {at}");
            }
        }
        assert_eq!(enabled, 1, "the last call is the consent");
    }
}
