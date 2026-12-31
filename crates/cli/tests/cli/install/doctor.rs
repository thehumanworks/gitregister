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
        // The hooks stay in the way that they have.
        let fix = format!("gitregister {}", args.join(" "));
        expect(&doctor(&world), "git hooks", "fail", found, Some(&fix));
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
        "fail",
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

/// Breaks one hook, takes the fix that `doctor` has for it as it is printed, and gives what it did.
fn repaired(world: &World, damage: &dyn Fn(), found: &str, fix: &str) -> String {
    damage();
    expect(&doctor(world), "git hooks", "fail", found, Some(fix));
    let args: Vec<&str> = fix.split(' ').skip(1).collect();
    let out = world.ok(&args);
    expect(&doctor(world), "git hooks", "ok", "all 4 in", None);
    out
}

// REQ-INST-003, REQ-INST-005: what a person did not take when they installed, the fix does not add: neither the hooks of an agent, nor
// another way for those of Git. What is there is updated, also by the fix for a program that is gone.
#[test]
fn a_fix_installs_only_what_this_installation_has() {
    let both = ["claude-code", "codex"];
    for (agents, option) in [
        (&["--no-agents"][..], " --no-agents"),
        (&["--agent", "codex"], " --agent codex"),
        (&["--agent", "claude-code", "--agent", "codex"], ""),
        (&[], ""),
    ] {
        for way in [&[][..], &["--hooks", "config"]] {
            let world = World::new();
            world.ok(&[&["init"], way, agents].concat());
            let files = super::agents::files(&world);
            let of_agents = || files.each_ref().map(|(_, path)| fs::read(path).ok());
            let before = of_agents();
            let way_option = way.iter().map(|word| format!(" {word}"));
            let way_option: String = way_option.collect();
            let fix = format!("gitregister init{way_option}{option}");
            let hook = world.hook("post-commit");
            let section = "hook.gitregister-post-commit";
            let damage = || match way.is_empty() {
                true => fs::remove_file(&hook).unwrap(),
                false => world.git(&["config", "--remove-section", section]),
            };
            repaired(&world, &damage, "post-commit is not installed", &fix);
            assert_eq!(of_agents(), before, "{fix}");
            let is_in_files = fs::exists(&hook).unwrap();
            assert_eq!(is_in_files, way.is_empty(), "{fix}");

            // The program is gone, and another one is to take its place.
            fs::remove_file(world.program()).unwrap();
            let moved = world.dir.at("moved");
            world.put(&moved, &fs::read(crate::binary::PROGRAM).unwrap(), 0o755);
            let ran = world.ran(world.command(&moved, &["doctor"]));
            let words = format!("run '{fix}' with the gitregister that is to be used");
            assert_eq!(hook_program(&ran).2, Some(words));

            // Each agent that was left out is named, and its own fix adds that one alone.
            for (at, name) in both.into_iter().enumerate() {
                if before[at].is_some() {
                    continue;
                }
                let one = check(&ran, name).2.unwrap();
                let others = option.contains("--agent ");
                // With the other one there it is every agent that is found, so nothing has to be left out.
                let agent = match others {
                    true => String::new(),
                    false => format!(" --agent {name}"),
                };
                assert_eq!(one, format!("gitregister init{way_option}{agent}"));
            }
        }
    }
}

// REQ-INST-003: the fix for one agent adds the hooks of that one and no others.
#[test]
fn the_fix_for_an_agent_adds_that_agent_alone() {
    let world = World::new();
    world.ok(&["init", "--no-agents"]);
    let [(_, claude), (name, codex)] = super::agents::files(&world);
    let fix = check(&doctor(&world), name).2.unwrap();
    let args: Vec<&str> = fix.split(' ').skip(1).collect();
    world.ok(&args);
    assert!(fs::exists(&codex).unwrap() && !fs::exists(&claude).unwrap());
    expect(&doctor(&world), name, "ok", "hooks in ", None);
}

// REQ-INST-003: somebody has a hook in the repository's own directory and asked for lines in it. The fix leaves the hooks in files,
// where a plain `init` would take them to the configuration. Where files cannot be had it does not ask for them.
#[test]
fn a_fix_leaves_lines_beside_somebodys_hook() {
    let world = World::new();
    let theirs = world.hook("pre-push");
    world.put(&theirs, b"#!/bin/sh\nexit 0\n", 0o755);
    world.ok(&["init", "--no-agents", "--hooks", "files"]);
    let hook = world.hook("post-commit");
    let config = read(&world.dir.at("code/.git/config"));
    let fix = "gitregister init --hooks files --no-agents";
    let gone = || fs::remove_file(&hook).unwrap();
    repaired(&world, &gone, "post-commit is not installed", fix);
    let other = || {
        let text = read(&theirs).replace("command -v", "command -V");
        world.put(&theirs, text.as_bytes(), 0o755);
    };
    repaired(&world, &other, "pre-push has lines of gitregister", fix);
    assert_eq!(read(&world.dir.at("code/.git/config")), config);

    let plain = "gitregister init --no-agents";
    let passed_by = || {
        fs::set_permissions(&theirs, fs::Permissions::from_mode(0o644)).unwrap();
    };
    let found = "pre-push is not executable";
    passed_by();
    expect(&doctor(&world), "git hooks", "fail", found, Some(plain));
    // Somebody else's hook, in a language that takes no lines, came in the place of ours.
    world.put(&theirs, b"#!/usr/bin/env python3\n", 0o755);
    let gone = "pre-push is not installed";
    expect(&doctor(&world), "git hooks", "fail", gone, Some(plain));
    world.ok(&["init", "--no-agents"]);
    expect(&doctor(&world), "git hooks", "ok", "all 4 in", None);
}

// REQ-INST-003: a hook of ours in the configuration of the repository, and a file of the user switches it off for every repository.
// `init` leaves that file alone, so the fix is the command that takes the key out of it, which works as it is printed.
#[test]
fn a_hook_that_is_switched_off_elsewhere_is_named() {
    let world = World::new();
    world.ok(&["init", "--hooks", "config", "--no-agents"]);
    let key = |name: &str| format!("hook.gitregister-{name}.enabled");
    let user = world.dir.at("home/it's mine");
    world.git(&["config", "--global", "include.path", &user]);
    let set = |name: &str, value: &str| world.git(&["config", "--file", &user, &key(name), value]);
    // What is no switch, and what a later file says otherwise.
    set("post-commit", "true");
    expect(&doctor(&world), "git hooks", "ok", "all 4 in", None);
    set("post-commit", "false");
    world.git(&["config", &key("post-commit"), "true"]);
    expect(&doctor(&world), "git hooks", "ok", "all 4 in", None);
    world.git(&["config", "--unset", &key("post-commit")]);

    let quoted = user.replace("it's", "it'\\''s");
    let command = |name: &str| format!("git config --file '{quoted}' --unset-all {}", key(name));
    let off = |name: &str| {
        let key = key(name);
        format!("{name} is in the configuration, and {key} in {user} switches it off")
    };
    let found = format!("not in effect: {}", off("post-commit"));
    let fix = command("post-commit");
    let _queue = world.hold_queue();
    let commit = ["commit", "-q", "--allow-empty", "-m", "x"];
    world.git(&commit);
    assert_eq!(world.take().kinds, [""; 0]);
    expect(&doctor(&world), "git hooks", "fail", &found, Some(&fix));

    // Two of them, and one that `init` puts right.
    set("pre-push", "off");
    world.git(&[
        "config",
        "--remove-section",
        "hook.gitregister-post-rewrite",
    ]);
    let fix = format!(
        "gitregister init --hooks config --no-agents && {} && {}",
        command("post-commit"),
        command("pre-push")
    );
    let found = off("pre-push");
    expect(&doctor(&world), "git hooks", "fail", &found, Some(&fix));
    drop(_queue);
    let commands = fix.split(" && ").skip(1).collect::<Vec<_>>().join(" && ");
    let done = world.command("/bin/sh", &["-c", &commands]).status();
    assert!(done.unwrap().success());
    world.ok(&["init", "--hooks", "config", "--no-agents"]);
    expect(&doctor(&world), "git hooks", "ok", "all 4 in", None);
    let _queue = world.hold_queue();
    world.git(&commit);
    assert_eq!(world.take().kinds, ["commit"]);
}

// REQ-INST-003: as a file the same hook runs whatever that key says.
#[test]
fn the_switch_of_the_configuration_says_nothing_of_a_file() {
    let world = World::new();
    world.ok(&["init", "--no-agents"]);
    let key = "hook.gitregister-post-commit.enabled";
    world.git(&["config", "--global", key, "false"]);
    expect(&doctor(&world), "git hooks", "ok", "all 4 in", None);
}
