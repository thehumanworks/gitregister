//! What `doctor` and `status` say about the hooks.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use super::{World, read};
use crate::Ran;
use crate::doctor::{check, expect};

/// The options of `init`, what is broken after it, and what `doctor` has to say.
type Damage<'a> = (&'a [&'a str], &'a dyn Fn(), &'a str);

const INIT: Option<&str> = Some("gitregister init");

/// Runs `doctor` and compares its status with what the results say.
fn doctor(world: &World) -> Ran {
    let before = world.files();
    let ran = world.run(&["doctor"]);
    let has_failed = ran.out.lines().any(|line| line.starts_with("fail"));
    assert_eq!(ran.status, u8::from(has_failed), "{}", ran.out);
    assert_eq!(world.files(), before, "doctor changes nothing");
    ran
}

// REQ-INST-003: before `init`, after it in each way, and after `uninstall`.
#[test]
fn doctor_says_which_way_the_hooks_are_installed() {
    let world = World::new();
    let nothing = "none is installed";
    let ran = doctor(&world);
    expect(&ran, "git hooks", "warn", nothing, INIT);
    let path = &format!("no hooks in {}", world.dir.at("home/.claude/settings.json"));
    expect(&ran, "claude-code", "warn", path, INIT);
    expect(&ran, "codex", "warn", "no hooks in", INIT);
    assert_eq!(
        hook_program(&ran),
        ("skip".into(), "no hook is installed".into(), None)
    );
    assert!(
        world
            .ok(&["status"])
            .contains("on; no agent hooks installed\n")
    );

    world.ok(&["init"]);
    let ran = doctor(&world);
    let place = format!("all 4 in {}", world.dir.at("code/.git/hooks"));
    expect(&ran, "git hooks", "ok", &place, None);
    assert_eq!(hook_program(&ran), ("ok".into(), world.program(), None));
    expect(&ran, "claude-code", "ok", "hooks in ", None);
    expect(&ran, "codex", "ok", "cannot be seen from here", None);
    assert!(
        world
            .ok(&["status"])
            .contains("on; agent hooks: claude-code, codex\n")
    );
    let json = world.run(&["status", "--json"]).json();
    let hooked = json.get("capture").unwrap().get("hasAgentHooks").unwrap();
    assert_eq!(hooked.as_bool(), Some(true));

    world.ok(&["init", "--hooks", "config"]);
    let place = format!("all 4 in {}", world.dir.at("code/.git/config"));
    expect(&doctor(&world), "git hooks", "ok", &place, None);

    world.ok(&["uninstall", "--agents"]);
    expect(&doctor(&world), "git hooks", "warn", nothing, INIT);
}

/// The check has two words for a name.
fn hook_program(ran: &Ran) -> (String, String, Option<String>) {
    check(ran, "hook program")
}

// REQ-INST-003: each thing that can go wrong with a hook, by its name, and `init` puts it right.
#[test]
fn doctor_names_each_hook_that_is_not_in_effect() {
    let world = World::new();
    let hook = world.hook("post-rewrite");
    let git = |args: &[&str]| world.git(&[&["config"], args].concat());
    let (files, config) = (&["init"][..], &["init", "--hooks", "config"][..]);
    let shared = world.dir.at("shared");
    let section = "hook.gitregister-post-rewrite";
    let cases: [Damage<'_>; 7] = [
        (
            files,
            &|| fs::remove_file(&hook).unwrap(),
            "post-rewrite is not installed",
        ),
        (
            files,
            &|| fs::set_permissions(&hook, fs::Permissions::from_mode(0o644)).unwrap(),
            "post-rewrite is not executable",
        ),
        (
            files,
            &|| world.put(&hook, read(&hook).replace("tee", "cat").as_bytes(), 0o755),
            "post-rewrite has lines of gitregister that are not as this version writes them",
        ),
        (
            files,
            &|| git(&["core.hooksPath", &shared]),
            "which Git does not use because core.hooksPath is ",
        ),
        (
            config,
            &|| git(&["--remove-section", section]),
            "post-rewrite is not installed",
        ),
        (
            config,
            &|| git(&[&format!("{section}.enabled"), "false"]),
            "post-rewrite is in the configuration, and not as this version writes it",
        ),
        (
            config,
            &|| git(&["--unset", &format!("{section}.event")]),
            "post-rewrite is in the configuration, and not as this version writes it",
        ),
    ];
    for (args, damage, found) in cases {
        world.ok(args);
        expect(&doctor(&world), "git hooks", "ok", "all 4 in", None);
        damage();
        expect(&doctor(&world), "git hooks", "fail", found, INIT);
        world.ok(args);
        expect(&doctor(&world), "git hooks", "ok", "all 4 in", None);
        let _ = world.try_git(&["config", "--unset", "core.hooksPath"]);
    }

    // Both ways at once record everything twice.
    world.ok(files);
    let text = read(&hook);
    world.ok(config);
    world.put(&hook, text.as_bytes(), 0o755);
    expect(
        &doctor(&world),
        "git hooks",
        "warn",
        "installed twice, as files and in the configuration: post-rewrite",
        INIT,
    );
}

// REQ-INST-003: the setting leads somewhere else than when the lines were put there.
#[test]
fn doctor_names_the_directory_where_git_looks_now() {
    let world = World::new();
    let set = |name: &str| world.git(&["config", "core.hooksPath", &world.dir.at(name)]);
    set("before");
    world.ok(&["init", "--hooks", "files", "--shared-hooks"]);
    expect(&doctor(&world), "git hooks", "ok", "all 4 in", None);
    set("after");
    let found = format!(
        "none is installed in {}, where core.hooksPath makes Git look, so commits",
        world.dir.at("after")
    );
    expect(&doctor(&world), "git hooks", "warn", &found, INIT);
}

// REQ-INST-003: the program that the hooks call is not where it was.
#[test]
fn doctor_looks_for_the_program_of_the_hooks() {
    let mut world = World::new();
    world.ok(&["init"]);
    let gone = world.program();
    let moved = world.dir.at("moved/gitregister");
    fs::create_dir(world.dir.at("moved")).unwrap();
    fs::rename(&gone, &moved).unwrap();
    let run = |world: &World| world.ran(world.command(&moved, &["doctor"]));
    let fix = "run 'gitregister init' with the gitregister that is to be used";
    let ran = run(&world);
    let found = format!(
        "the hooks run {gone}, which is not there, and there is no gitregister on PATH, so nothing is recorded"
    );
    assert_eq!(hook_program(&ran), ("fail".into(), found, Some(fix.into())));
    assert_eq!(ran.status, 1);

    // Neither a directory nor a file that cannot be run is a program.
    fs::create_dir(&gone).unwrap();
    assert_eq!(hook_program(&run(&world)).0, "fail");
    fs::remove_dir(&gone).unwrap();
    world.put(&gone, b"#!/bin/sh\n", 0o644);
    assert_eq!(hook_program(&run(&world)).0, "fail");
    fs::remove_file(&gone).unwrap();

    let path = format!(
        "{}:{}",
        world.dir.at("moved"),
        std::env::var("PATH").unwrap()
    );
    world.env.push(("PATH".to_string(), path));
    let ran = run(&world);
    let found = format!(
        "the hooks run {gone}, which is not there; the gitregister on PATH takes its place"
    );
    assert_eq!(hook_program(&ran), ("warn".into(), found, Some(fix.into())));
    assert_eq!(ran.status, 0);
}

// REQ-INST-003: an agent that is not there needs nothing, and a file that is wrong is said to be.
#[test]
fn doctor_looks_at_each_agent() {
    let world = World::new();
    fs::remove_dir(world.dir.at("home/.codex")).unwrap();
    world.ok(&["init"]);
    let ran = doctor(&world);
    expect(&ran, "codex", "skip", "home/.codex is not there", None);
    let path = world.dir.at("home/.claude/settings.json");
    let whole = read(&path);
    world.put(
        &path,
        whole.replace("SubagentStop", "Other").as_bytes(),
        0o600,
    );
    let found = format!("{path} has no hook for SubagentStop");
    expect(&doctor(&world), "claude-code", "warn", &found, INIT);
    world.put(&path, b"{", 0o600);
    let found = format!("{path} cannot be used: ");
    expect(&doctor(&world), "claude-code", "warn", &found, INIT);
}
