//! The sections `hook.gitregister-*` of the configuration, when they are not, or not only, what `init` wrote.

use std::fs;

use super::{HOOKS, World, lines, read};
use crate::doctor::expect;

const SECTION: &str = "hook.gitregister-post-commit";

/// Adds a line at the end of the configuration of the repository, as an editor does.
fn append(world: &World, text: &str) {
    let config = world.dir.at("code/.git/config");
    let text = read(&config) + text;
    fs::write(config, text).unwrap();
}

/// A hook of somebody in the configuration, which happens to have the name of ours. It notes that it ran.
fn theirs(world: &World) -> String {
    let seen = world.dir.at("seen");
    append(
        world,
        &format!(
            "[hook \"gitregister-post-commit\"]\n\t; mine\n\tevent = post-commit\n\tcommand = \"echo x >>'{seen}'; :\"\n"
        ),
    );
    seen
}

fn commit(world: &World) {
    world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
}

// REQ-INST-001, REQ-INST-004: a section with the command of somebody else is not ours, whatever its name. `init` takes
// the next way and says why, and `uninstall` leaves the section.
#[test]
fn a_section_with_another_command_is_somebodys() {
    for (has_hook, way) in [(false, "files"), (true, "lines")] {
        let world = World::new();
        if has_hook {
            world.put(&world.hook("post-commit"), b"#!/bin/sh\n", 0o755);
        }
        let seen = theirs(&world);
        let config = world.dir.at("code/.git/config");
        let (before, text) = (world.installed(), read(&config));
        let plan = world.run(&["init", "--no-agents", "--dry-run", "--json"]);
        let hooks = plan.json().get("gitHooks").unwrap().clone();
        assert_eq!(hooks.get("way").unwrap().as_str(), Some(way));

        for _ in 0..2 {
            let out = world.ok(&["init", "--no-agents"]);
            let left = lines(&out, "left");
            let place = format!("{config} [{SECTION}]: ");
            assert!(left.len() == 1 && left[0].starts_with(&place), "{out}");
            assert!(
                left[0].contains("command that is not of gitregister"),
                "{out}"
            );
            assert_eq!(read(&config), text);
        }
        expect(&world.run(&["doctor"]), "git hooks", "ok", "all 4 in", None);
        let queue = world.hold_queue();
        commit(&world);
        assert_eq!(world.take().kinds, ["commit"]);
        assert_eq!(read(&seen), "x\n");
        drop(queue);

        // The way itself cannot be had, and nothing is changed for it.
        let installed = world.installed();
        let ran = world.run(&["init", "--no-agents", "--hooks", "config"]);
        assert_eq!(ran.status, 2, "{}", ran.out);
        for part in ["no hook was installed", SECTION, "--hooks files"] {
            assert!(ran.err.contains(part), "{}", ran.err);
        }
        assert_eq!(world.installed(), installed);

        let out = world.ok(&["uninstall"]);
        assert_eq!(lines(&out, "left").len(), 1, "{out}");
        assert_eq!(world.installed(), before);
        commit(&world);
        assert_eq!(read(&seen), "x\nx\n");
        let warned = "none is installed";
        let init = Some("gitregister init");
        expect(&world.run(&["doctor"]), "git hooks", "warn", warned, init);
    }
}

// REQ-INST-001: with somebody's section and somebody's hooks directory there is no way left, and both are named.
#[test]
fn no_way_is_left_beside_a_section_and_a_directory_of_somebody() {
    let world = World::new();
    world.git(&["config", "core.hooksPath", "../shared"]);
    let ran = world.run(&["init", "--no-agents", "--hooks", "files"]);
    assert_eq!(ran.status, 2, "{}", ran.out);
    assert!(!ran.err.contains("somebody else"), "{}", ran.err);
    theirs(&world);
    let before = world.installed();
    let ran = world.run(&["init", "--no-agents"]);
    assert_eq!(ran.status, 2, "{}", ran.out);
    for part in ["--shared-hooks", SECTION] {
        assert!(ran.err.contains(part), "{}", ran.err);
    }
    assert_eq!(world.installed(), before);
}

// REQ-INST-004: a key that somebody added to a section of ours stays, before and after another `init`.
#[test]
fn a_key_that_was_added_to_a_section_stays() {
    for added in ["\tnote = mine\n", "\tenabled = true\n"] {
        let world = World::new();
        world.ok(&["init", "--hooks", "config", "--no-agents"]);
        let config = world.dir.at("code/.git/config");
        // The section of `pre-push` is the last one.
        assert!(read(&config).contains("[hook \"gitregister-pre-push\"]"));
        append(&world, added);
        let with_ours = read(&config);
        let out = world.ok(&["init", "--hooks", "config", "--no-agents"]);
        assert_eq!(lines(&out, "in place").len(), 4, "{out}");
        assert_eq!(read(&config), with_ours);

        let out = world.ok(&["uninstall"]);
        assert_eq!(lines(&out, "removed from").len(), 4, "{out}");
        let kept = format!("[hook \"gitregister-pre-push\"]\n{added}");
        let after = read(&config);
        assert!(after.ends_with(&kept), "{after}");
        assert_eq!(after.matches("gitregister").count(), 1, "{after}");
        world.work();

        // What is left is not ours, and in nobody's way.
        let nothing = world.ok(&["uninstall"]);
        assert!(nothing.starts_with("No Git hook of gitregister is here.\n"));
        assert_eq!(read(&config), after);
        let ran = world.run(&["doctor"]);
        let init = Some("gitregister init");
        expect(&ran, "git hooks", "warn", "none is installed", init);
        world.ok(&["init", "--hooks", "config", "--no-agents"]);
        let queue = world.hold_queue();
        let expected = world.work();
        assert_eq!(world.take(), expected);
        drop(queue);
        world.ok(&["uninstall"]);
        assert_eq!(read(&config), after);
    }
}

// REQ-INST-001: `init` puts a damaged section of ours right and leaves the keys that are not its own.
#[test]
fn a_damaged_section_keeps_the_keys_of_somebody() {
    let world = World::new();
    world.ok(&["init", "--hooks", "config", "--no-agents"]);
    world.git(&["config", &format!("{SECTION}.note"), "mine"]);
    for damage in [
        &["--unset", "hook.gitregister-post-commit.command"][..],
        &["--add", "hook.gitregister-post-commit.command", "false"],
        &["--add", "hook.gitregister-post-commit.event", "pre-commit"],
        &["hook.gitregister-post-commit.enabled", "false"],
    ] {
        world.git(&[&["config"], damage].concat());
        let out = world.ok(&["init", "--hooks", "config", "--no-agents"]);
        assert_eq!(lines(&out, "updated").len(), 1, "{damage:?}: {out}");
        assert_eq!(
            crate::git(world.code(), &["config", &format!("{SECTION}.note")]),
            "mine\n"
        );
        expect(&world.run(&["doctor"]), "git hooks", "ok", "all 4 in", None);
        let _queue = world.hold_queue();
        commit(&world);
        assert_eq!(world.take().kinds, ["commit"]);
    }
}

// REQ-INST-003: an event without a command stops every commit. `doctor` names the key, and the command that it prints is
// all that is needed.
#[test]
fn doctor_names_an_event_without_its_command() {
    for name in HOOKS {
        let world = World::new();
        world.ok(&["init", "--hooks", "config"]);
        let section = format!("hook.gitregister-{name}");
        world.git(&["config", "--unset", &format!("{section}.command")]);
        let commit = ["commit", "-q", "--allow-empty", "-m", "x"];
        assert!(!world.try_git(&commit).status.success());
        let ran = world.run(&["doctor"]);
        assert_eq!(ran.status, 1);
        let found = format!("{section}.event is set ");
        let fix = format!("git config --local --unset-all {section}.event");
        expect(&ran, "git hooks", "fail", &found, Some(&fix));
        let words: Vec<&str> = fix.split(' ').skip(1).collect();
        world.git(&words);
        world.git(&commit);
        assert!(!read(&world.dir.at("code/.git/config")).contains(&section));
        // The rest of the way back is `init`.
        let ran = world.run(&["doctor"]);
        let found = format!("{name} is not installed");
        let fix = Some("gitregister init --hooks config");
        expect(&ran, "git hooks", "fail", &found, fix);
    }
}

// REQ-INST-003: such keys of several hooks take one command.
#[test]
fn doctor_names_every_event_without_its_command() {
    let world = World::new();
    world.ok(&["init", "--hooks", "config"]);
    for name in ["post-commit", "pre-push"] {
        world.git(&[
            "config",
            "--unset",
            &format!("hook.gitregister-{name}.command"),
        ]);
    }
    let fix = "git config --local --unset-all hook.gitregister-post-commit.event && git config --local --unset-all hook.gitregister-pre-push.event";
    let ran = world.run(&["doctor"]);
    let found = "hook.gitregister-post-commit.event and hook.gitregister-pre-push.event are set ";
    expect(&ran, "git hooks", "fail", found, Some(fix));
    // Taking everything away helps too, and so does putting it right.
    world.ok(&["uninstall"]);
    commit(&world);
}

// REQ-INST-001: a section that `init` puts right stays where it was in the file.
#[test]
fn a_section_that_is_put_right_keeps_its_place() {
    let world = World::new();
    let init = ["init", "--hooks", "config", "--no-agents"];
    world.ok(&init);
    let config = world.dir.at("code/.git/config");
    let whole = read(&config);
    world.git(&["config", "--unset", &format!("{SECTION}.event")]);
    assert_ne!(read(&config), whole);
    assert_eq!(lines(&world.ok(&init), "updated").len(), 1);
    assert_eq!(read(&config), whole);
}

// REQ-INST-001, REQ-INST-004, REQ-SYNC-008. Existing config hooks used to discard push input.
#[test]
fn init_replaces_an_older_pre_push_command_once() {
    let world = World::new();
    let args = ["init", "--hooks", "config", "--no-agents"];
    world.ok(&args);
    let key = "hook.gitregister-pre-push.command";
    let command = |key| {
        crate::git(world.code(), &["config", "--get", key])
            .trim_end()
            .to_string()
    };
    let current = command(key);
    let previous = command("hook.gitregister-post-commit.command")
        .replace("hook post-commit ", "hook pre-push ");
    assert_ne!(current, previous);
    world.git(&["config", key, &previous]);
    world.ok(&args);
    assert_eq!(command(key), current);
    assert_eq!(lines(&world.ok(&args), "in place").len(), 4);
    world.ok(&["uninstall"]);
    assert!(!read(&world.dir.at("code/.git/config")).contains("gitregister-pre-push"));
}
