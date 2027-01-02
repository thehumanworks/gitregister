//! A symbolic link where one of the register's own directories or files belongs (ARCHITECTURE section 7.2). A repository
//! can arrive with a `.git` that somebody else prepared, so where such a link leads is not the owner's choice.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use register_core::json::Json;

use crate::import::EXAMPLE;
use crate::{Fixture, everything, real, run_on, write};

/// The names, and whether each is a directory. The empty one is `register` itself.
const NAMES: [(&str, bool); 11] = [
    ("", true),
    ("store.git", true),
    ("state", true),
    ("state/captured", true),
    ("state/sessions", true),
    ("events", true),
    ("events/failed", true),
    ("signing", true),
    ("lock", false),
    ("log", false),
    ("log.1", false),
];

/// Where the link leads: to a place with what the register had there, to nothing, or to such a place in the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leads {
    Outside,
    Nowhere,
    Inside,
}

const EVERYWHERE: [Leads; 3] = [Leads::Outside, Leads::Nowhere, Leads::Inside];

/// A repository whose register has a link under one name, and the path of the link.
fn linked(name: &str, is_directory: bool, leads: Leads) -> (Fixture, String) {
    let fixture = Fixture::with_store("sha1");
    fixture.put(EXAMPLE);
    let register = fixture.register();
    for directory in [
        "state/captured",
        "state/sessions",
        "events/failed",
        "signing",
    ] {
        fs::create_dir_all(format!("{register}/{directory}")).unwrap();
    }
    let link = format!("{register}/{name}");
    let link = link.trim_end_matches('/').to_string();
    write(&fixture.dir.at("outside/beside"), b"theirs");
    let target = match leads {
        Leads::Outside => fixture.dir.at("outside/target"),
        Leads::Nowhere => fixture.dir.at("outside/none"),
        Leads::Inside => format!("{}/.git/elsewhere", fixture.code),
    };
    match (leads, is_directory) {
        (Leads::Nowhere, true) => fs::remove_dir_all(&link).unwrap(),
        (Leads::Nowhere, false) => {}
        (_, true) => fs::rename(&link, &target).unwrap(),
        (_, false) => write(&target, b"1766430000 scan git\n"),
    }
    symlink(&target, &link).unwrap();
    (fixture, link)
}

/// Everything in the directory of a test: the repository, what the link leads to, and what is beside that.
fn all(fixture: &Fixture) -> BTreeMap<PathBuf, Vec<u8>> {
    everything(fixture.dir.path().to_str().unwrap())
}

// REQ-STORE-001, REQ-STORE-004, REQ-INST-005: every command that uses the register stops, names the link and says what to
// do. Nothing is created, changed or removed anywhere.
#[test]
fn a_command_stops_at_a_link_in_the_register() {
    for (name, is_directory) in NAMES {
        for leads in EVERYWHERE {
            let (fixture, link) = linked(name, is_directory, leads);
            let before = all(&fixture);
            let expected = format!(
                "gitregister: \"{link}\" is a symbolic link, and the register is never used through one. Nothing was changed. Look at where it leads, remove the link if you did not make it, then run the command again.\n"
            );
            for arguments in [
                vec!["init"],
                vec!["status"],
                vec!["import", &fixture.transcript()],
            ] {
                let ran = fixture.run(&arguments);
                assert_eq!(ran.status, 2, "{arguments:?}, {link}, {leads:?}");
                assert_eq!((ran.out.as_str(), &ran.err), ("", &expected));
                assert_eq!(all(&fixture), before, "{arguments:?}, {link}, {leads:?}");
            }
            let json = fixture.run(&["status", "--json"]).json();
            assert_eq!(json.as_object().unwrap().len(), 1);
            assert!(json.get("error").unwrap().as_str().unwrap().contains(&link));
        }
    }
}

// REQ-INST-003, REQ-STORE-001: `doctor` says so as a failed check with a fix. It looks at nothing behind the link, and
// does not create the lock file that a link promises.
#[test]
fn doctor_reports_a_link_in_the_register() {
    for (name, is_directory) in NAMES {
        for leads in EVERYWHERE {
            let (fixture, link) = linked(name, is_directory, leads);
            let before = all(&fixture);
            let ran = fixture.run(&["doctor"]);
            assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{link}");
            let says = format!(
                "fail  store        \"{link}\" is a symbolic link, and the register is never used through one\n      fix: look at where it leads, remove the link if you did not make it, then run 'gitregister init'\n"
            );
            assert!(ran.out.contains(&says), "{}", ran.out);
            assert_eq!(ran.out.matches("fail  ").count(), 1, "{}", ran.out);
            let skipped = ran.out.matches("needs a register without a symbolic link");
            assert_eq!(skipped.count(), 5, "{}", ran.out);

            let json = fixture.run(&["doctor", "--json"]);
            assert_eq!(json.status, 1);
            let checks = json.json();
            let checks = checks.get("checks").and_then(Json::as_array).unwrap();
            assert_eq!(checks.len(), crate::doctor::NAMES.len());
            assert_eq!(all(&fixture), before, "{link}, {leads:?}");
        }
    }
}

// REQ-STORE-001: `init` in a repository that never had a register and has a link in its place.
#[test]
fn init_creates_nothing_through_a_link() {
    let fixture = Fixture::new("sha1");
    let outside = fixture.dir.at("outside");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, fixture.register()).unwrap();
    let before = all(&fixture);
    let ran = fixture.run(&["init"]);
    assert_eq!(all(&fixture), before);
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains(&fixture.register()), "{}", ran.err);
}

// REQ-STORE-001: a link above the register is how a user keeps repositories, and is followed as Git does.
#[test]
fn a_link_above_the_register_is_followed() {
    let fixture = Fixture::new("sha1");
    let link = fixture.dir.at("link");
    symlink(&fixture.code, &link).unwrap();
    for command in ["init", "status", "doctor"] {
        let ran = run_on(&[command], real(&link));
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{command}");
    }
    assert!(Path::new(&fixture.store()).is_dir());
}
