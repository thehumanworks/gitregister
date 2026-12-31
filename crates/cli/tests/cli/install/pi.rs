//! Pi finds extensions in its agent directory. Only the complete file that init wrote belongs to us.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use super::{World, lines, read};
use crate::doctor::expect;

const EXTENSION: &str = "home/.pi/agent/extensions/gitregister.js";

// REQ-INST-002, REQ-STORE-004: a link above the new file can lead into a working tree.
#[test]
fn pi_inside_a_worktree_is_left_for_manual_installation() {
    let world = World::new();
    fs::create_dir_all(world.dir.at("home/.pi/agent")).unwrap();
    symlink(world.code(), world.dir.at("home/.pi/agent/extensions")).unwrap();
    let ran = world.run(&["init", "--agent", "pi"]);
    assert_eq!(ran.status, 1, "{}", ran.out);
    assert!(ran.out.contains("inside a worktree"), "{}", ran.out);
    assert!(!fs::exists(world.dir.at("code/gitregister.js")).unwrap());
    let original = register_core::install::Program::at(&world.program()).unwrap();
    let manual = register_core::install::agent::pi_extension(&original);
    assert!(ran.out.contains(&manual), "{}", ran.out);
}

// REQ-INST-002, REQ-INST-003, REQ-INST-004
#[test]
fn pi_is_found_by_its_directory_and_only_our_extension_changes() {
    let world = World::new();
    let path = world.dir.at(EXTENSION);
    let other = world.dir.at("home/.pi/agent/extensions/other.js");
    world.put(&other, b"export default () => {};\n", 0o600);
    world.ok(&["init", "--no-agents"]);
    let before = world.files();
    let plan = world.ok(&["init", "--dry-run"]);
    assert!(
        plan.contains("would create") && plan.contains(&path),
        "{plan}"
    );
    assert_eq!(world.files(), before);
    assert!(!fs::exists(&path).unwrap());
    let out = world.ok(&["init"]);
    assert!(lines(&out, "created").contains(&path.as_str()), "{out}");
    let original = read(&path);
    assert!(original.contains(&world.program()));
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let out = world.ok(&["init", "--agent", "pi"]);
    assert!(lines(&out, "in place").contains(&path.as_str()), "{out}");
    expect(&world.run(&["doctor"]), "pi", "ok", &path, None);
    assert!(
        world
            .ok(&["status"])
            .contains("agent hooks: claude-code, codex, pi\n")
    );

    // Only Pi still refers to this program.
    let gone = world.dir.at("gone");
    fs::write(&path, original.replace(&world.program(), &gone)).unwrap();
    let fix = "run 'gitregister init' with the gitregister that is to be used";
    expect(
        &world.run(&["doctor"]),
        "hook program",
        "fail",
        &gone,
        Some(fix),
    );
    let out = world.ok(&["init"]);
    assert_eq!(lines(&out, "updated"), [path.as_str()]);
    world.ok(&["uninstall"]);
    assert_eq!(read(&path), original);
    let out = world.ok(&["uninstall", "--agents"]);
    assert_eq!(lines(&out, "deleted"), [path.as_str()]);
    assert!(!fs::exists(&path).unwrap());
    assert_eq!(read(&other), "export default () => {};\n");
}

// REQ-INST-002, REQ-INST-003, REQ-INST-004
#[test]
fn naming_pi_creates_its_own_directory_and_respects_the_override() {
    let mut world = World::new();
    let directory = world.dir.at("my pi");
    world
        .env
        .push(("PI_CODING_AGENT_DIR".into(), directory.clone()));
    let path = format!("{directory}/extensions/gitregister.js");
    world.ok(&["init"]);
    expect(&world.run(&["doctor"]), "pi", "skip", &directory, None);
    assert!(!fs::exists(&directory).unwrap());
    let out = world.ok(&["init", "--agent", "pi"]);
    assert_eq!(lines(&out, "created"), [path.as_str()]);
    assert!(!fs::exists(world.dir.at(EXTENSION)).unwrap());
    let original = read(&path);
    let target = world.dir.at("user-file");
    fs::rename(&path, &target).unwrap();
    symlink(&target, &path).unwrap();
    for args in [&["init", "--agent", "pi"][..], &["uninstall", "--agents"]] {
        let ran = world.run(args);
        assert_eq!(ran.status, 1, "{}", ran.out);
        assert!(ran.out.contains("symbolic link"), "{}", ran.out);
        assert_eq!(read(&target), original);
        assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
    }
}

// REQ-INST-002, REQ-INST-003, REQ-INST-004
#[test]
fn pi_extensions_that_are_not_exactly_ours_are_left_untouched() {
    let world = World::new();
    let path = world.dir.at(EXTENSION);
    world.ok(&["init", "--agent", "pi"]);
    let original = read(&path);
    for file in [
        "",
        "export default () => {};",
        &format!("{original}// my edit\n"),
    ] {
        fs::write(&path, file).unwrap();
        let ran = world.run(&["init", "--agent", "pi", "--json"]);
        assert_eq!(ran.status, 1, "{}", ran.out);
        let json = ran.json();
        let step = &json.get("agentHooks").unwrap().as_array().unwrap()[0];
        assert_eq!(
            step.get("byHand").unwrap().as_str(),
            Some(original.as_str())
        );
        assert_eq!(read(&path), file);
        expect(
            &world.run(&["doctor"]),
            "pi",
            "warn",
            &path,
            Some("move this file aside, then run 'gitregister init --agent pi'"),
        );
        assert!(world.ok(&["status"]).contains("no agent hooks installed"));
        let ran = world.run(&["uninstall", "--agents"]);
        assert_eq!(
            ran.status,
            u8::from(file.starts_with(&original)),
            "{}",
            ran.out
        );
        assert_eq!(read(&path), file);
    }
}
