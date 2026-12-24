//! `pause` and `resume`.

use std::fs;

use crate::Fixture;
use crate::install::World;

// REQ-PRIV-004: no hook leaves anything while it is paused, and each command says what is now the case.
#[test]
fn nothing_is_recorded_while_it_is_paused() {
    let world = World::new();
    world.ok(&["init"]);
    let _queue = world.hold_queue();
    let commit = ["commit", "-q", "--allow-empty", "-m", "x"];
    let kinds = || {
        world.git(&commit);
        world.take().kinds
    };
    assert_eq!(kinds(), ["commit"]);
    let out = world.ok(&["resume"]);
    assert_eq!(out, "Capture is on. It was not paused.\n");
    let out = world.ok(&["pause"]);
    assert!(out.starts_with("Capture is paused: "), "{out}");
    assert!(out.contains("'gitregister resume'"), "{out}");
    assert_eq!(kinds(), [""; 0]);
    let out = world.ok(&["pause"]);
    assert!(out.starts_with("Capture is paused already."), "{out}");
    assert!(world.ok(&["status"]).contains("capture       paused; "));
    assert_eq!(kinds(), [""; 0]);
    let out = world.ok(&["resume"]);
    assert!(out.starts_with("Capture is on again, "), "{out}");
    assert!(world.ok(&["status"]).contains("capture       on; "));
    assert_eq!(kinds(), ["commit"]);
}

// REQ-PRIV-004: events that wait keep waiting, and without a register there is nothing to pause.
#[test]
fn what_waits_stays_and_a_register_is_needed() {
    let world = World::new();
    for command in ["pause", "resume"] {
        let ran = world.run(&[command]);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert!(ran.err.contains("Run 'gitregister init'."), "{}", ran.err);
        assert!(!fs::exists(world.register()).unwrap());
    }
    world.ok(&["init"]);
    let _queue = world.hold_queue();
    world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
    world.ok(&["pause"]);
    assert_eq!(world.take().kinds, ["commit"]);
}

// ARCHITECTURE section 7.2: not through a link.
#[test]
fn a_state_directory_that_is_a_link_is_refused() {
    let fixture = Fixture::with_store("sha1");
    let elsewhere = fixture.dir.at("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, format!("{}/state", fixture.register())).unwrap();
    for arguments in [
        &["pause"][..],
        &["resume"],
        &["private", "codex:1"],
        &["uninstall", "--delete-data"],
    ] {
        assert!(fixture.refused(arguments).contains("is a symbolic link"));
    }
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}
