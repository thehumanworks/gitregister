//! `state/since`, which the first `init` writes and nobody replaces.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

use register_cli::scan::since::read;
use register_core::ids::Time;

use crate::disturbed::Disturbed;
use crate::import::EXAMPLE;
use crate::support::{TempDir, make_repository};
use crate::{Fixture, git, real, run_on, write};

/// What the clock of the first `init` says in these tests, with a part of a second.
const FIRST: u64 = 1_800_000_000_999_999_999;

fn file(fixture: &Fixture) -> String {
    format!("{}/state/since", fixture.register())
}

/// The machine of the fixture, on which hooks can be installed.
fn on(fixture: &Fixture) -> Disturbed {
    let mut machine = Disturbed::new(&fixture.code);
    machine.installs = true;
    machine
}

fn init_at(fixture: &Fixture, now: u64, options: &[&str]) -> crate::Ran {
    let mut machine = on(fixture);
    machine.now = now;
    run_on(&[&["init"], options].concat(), &mut machine)
}

// REQ-CAPTURE-007 (FORMATS section 6): once, with the second at which it began, readable by the user alone.
#[test]
fn the_first_init_notes_its_time() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::new(format);
        let layout = fixture.layout();
        let since = || read(&mut real(&fixture.code), &layout);
        // A plan changes nothing.
        let ran = init_at(&fixture, FIRST, &["--dry-run"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert!(!fs::exists(fixture.register()).unwrap());
        assert_eq!(since(), None);

        let ran = init_at(&fixture, FIRST, &[]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let content = r#"{"at":1800000000,"t":"since","v":1}"#;
        assert_eq!(fs::read_to_string(file(&fixture)).unwrap(), content);
        let mode = fs::metadata(file(&fixture)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(since(), Time::new(1_800_000_000));

        let before = fixture.everything();
        let inode = fs::metadata(file(&fixture)).unwrap().ino();
        for options in [&[][..], &["--dry-run"]] {
            init_at(&fixture, FIRST + 1_000_000_000_000, options);
            assert_eq!(fixture.everything(), before);
            assert_eq!(fs::metadata(file(&fixture)).unwrap().ino(), inode);
        }
    }
}

// REQ-CAPTURE-007 (FORMATS section 6): what stands there stays, also when nobody can read it, and it is not made up afterwards.
#[test]
fn a_later_init_writes_nothing() {
    for content in ["", "{}", r#"{"at":7,"t":"since","v":2,"x":1}"#] {
        let fixture = Fixture::with_store("sha1");
        write(&file(&fixture), content.as_bytes());
        let ran = init_at(&fixture, FIRST, &[]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert_eq!(fs::read_to_string(file(&fixture)).unwrap(), content);
        let found = read(&mut real(&fixture.code), &fixture.layout());
        assert_eq!(found, None, "{content}");
    }
    // A register of an older version, or one that an import made: something was noted before.
    let fixture = Fixture::new("sha1");
    fixture.imported(EXAMPLE);
    assert!(!fs::exists(file(&fixture)).unwrap());
    let ran = init_at(&fixture, FIRST, &[]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert!(!fs::exists(file(&fixture)).unwrap());
    // One in which nothing was noted yet, as after an `init` that was killed when the store was there.
    let fixture = Fixture::with_store("sha1");
    let before = fixture.everything();
    init_at(&fixture, FIRST, &["--dry-run"]);
    assert_eq!(fixture.everything(), before);
    init_at(&fixture, FIRST, &[]);
    assert!(fs::exists(file(&fixture)).unwrap());
}

// REQ-CAPTURE-007: also in a bare repository, and one for all worktrees.
#[test]
fn a_bare_repository_and_a_worktree_have_one() {
    let dir = TempDir::new();
    let (code, bare, tree) = (dir.at("code"), dir.at("bare.git"), dir.at("tree"));
    make_repository(&code, "sha1");
    git("/", &["clone", "-q", "--bare", &code, &bare]);
    git(&code, &["worktree", "add", "-q", &tree, "side"]);
    for (at, common) in [(&bare, bare.clone()), (&tree, format!("{code}/.git"))] {
        assert_eq!(run_on(&["init"], real(at)).status, 0);
        assert!(fs::exists(format!("{common}/register/state/since")).unwrap());
    }
}

// REQ-CAPTURE-007, REQ-STORE-007: two at once leave one whole file. A hook that writes into the new register at this moment does not
// take its place.
#[test]
fn whoever_comes_first_is_not_replaced() {
    let fixture = Fixture::new("sha1");
    let path = file(&fixture);
    let other = r#"{"at":7,"t":"since","v":1}"#;
    let mut machine = on(&fixture);
    machine.before_write = Some(Box::new({
        let path = path.clone();
        move |written: &str| {
            if written == path {
                write(&path, other.as_bytes());
            }
        }
    }));
    let ran = run_on(&["init"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert_eq!(fs::read_to_string(&path).unwrap(), other);

    let fixture = Fixture::new("sha1");
    let notes = format!("{}/state/sessions/x", fixture.register());
    let mut machine = on(&fixture);
    let store = format!("{}/HEAD", fixture.store());
    machine.before_each = Some(Box::new(move || {
        if fs::exists(&store).unwrap() {
            write(&notes, b"");
        }
    }));
    assert_eq!(run_on(&["init"], &mut machine).status, 0);
    assert!(fs::exists(file(&fixture)).unwrap());
}

// REQ-STORE-001, REQ-INST-005: everything else works without the file, so `init` goes on and says what it could not do.
#[test]
fn a_time_that_cannot_be_noted_stops_nothing() {
    let fixture = Fixture::new("sha1");
    let mut machine = on(&fixture);
    machine.unwritten = Some("/state/since");
    let ran = run_on(&["init"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let line =
        "It could not be noted when this was. What is recorded from now on does not need it. ";
    assert!(
        ran.out.lines().any(|one| one.starts_with(line)),
        "{}",
        ran.out
    );
    assert!(ran.out.contains("Next:"), "{}", ran.out);
    assert!(!fs::exists(file(&fixture)).unwrap());
}

// REQ-NFR-008 (ARCHITECTURE section 7.2): a link inside the register is not followed.
#[test]
fn a_link_in_its_place_is_left() {
    let fixture = Fixture::with_store("sha1");
    let target = fixture.dir.at("target");
    symlink(&target, format!("{}/state", fixture.register())).unwrap();
    init_at(&fixture, FIRST, &[]);
    assert!(!fs::exists(&target).unwrap());
}

// REQ-INST-004: it goes with the recorded data, and stays with it. After that a register is a new one.
#[test]
fn it_goes_with_the_recorded_data() {
    let fixture = Fixture::new("sha1");
    init_at(&fixture, FIRST, &[]);
    let before = fs::read(file(&fixture)).unwrap();
    assert_eq!(fixture.run(&["uninstall"]).status, 0);
    assert_eq!(fs::read(file(&fixture)).unwrap(), before);
    let ran = fixture.run(&["uninstall", "--delete-data"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert!(!fs::exists(fixture.register()).unwrap());
    init_at(&fixture, FIRST + 5_000_000_000, &[]);
    let found = read(&mut real(&fixture.code), &fixture.layout());
    assert_eq!(found, Time::new(1_800_000_005));
}
