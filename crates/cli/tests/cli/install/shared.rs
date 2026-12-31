//! Two repositories, each with a register, on one hooks directory that `core.hooksPath` names (DECISIONS D44).

use std::fs;
use std::os::unix::fs::PermissionsExt;

use super::{HOOKS, World, lines, read};
use crate::doctor::{check, expect};

/// Two repositories of one user whose hooks are in one directory, set for both in `scope`. The lines in it are of the
/// program of the first.
pub fn two(scope: &str) -> ([World; 2], String) {
    let first = World::new();
    let mut second = World::new();
    let home = first.dir.at("home");
    second.env.push(("HOME".to_string(), home));
    let shared = first.dir.at("shared");
    fs::create_dir(&shared).unwrap();
    for world in [&first, &second] {
        world.git(&["config", scope, "core.hooksPath", &shared]);
    }
    let init = ["init", "--hooks", "files", "--shared-hooks", "--no-agents"];
    first.ok(&init);
    ([first, second], shared)
}

/// Commits, and says how many events that left.
pub fn events(world: &World) -> usize {
    let _queue = world.hold_queue();
    world.take();
    world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
    let kinds = world.take().kinds;
    assert!(kinds.iter().all(|kind| *kind == "commit"), "{kinds:?}");
    kinds.len()
}

/// Commits, and says whether that left its event.
pub fn captures(world: &World) -> bool {
    match events(world) {
        0 => false,
        1 => true,
        more => panic!("{more} events"),
    }
}

// REQ-INST-004: a plain `uninstall` leaves the lines that the other repository relies on, says where they are, and takes
// away what is this repository's alone.
#[test]
fn uninstall_leaves_the_hooks_of_another_repository() {
    for scope in ["--global", "--local"] {
        // The second one is in the configuration, or on the shared lines as the first is.
        for is_in_config in [true, false] {
            let ([first, second], shared) = two(scope);
            let config = second.dir.at("code/.git/config");
            let before = read(&config);
            if is_in_config {
                install_in_config(&second, &shared, scope);
            } else {
                second.ok(&["init", "--hooks", "files", "--shared-hooks", "--no-agents"]);
            }
            let hooks = crate::everything(&shared);
            let out = second.ok(&["uninstall"]);
            let left = lines(&out, "left");
            let places = HOOKS.map(|name| format!("{shared}/{name}: "));
            assert_eq!(left.len(), 4, "{out}");
            for (line, place) in left.iter().zip(&places) {
                assert!(line.starts_with(place), "{line}");
                assert!(
                    line.contains("'gitregister uninstall --shared-hooks'"),
                    "{line}"
                );
            }
            let removed = if is_in_config { 4 } else { 0 };
            assert_eq!(lines(&out, "removed from").len(), removed, "{out}");
            assert_eq!(read(&config), before);
            assert_eq!(crate::everything(&shared), hooks);
            assert!(captures(&first), "{scope}");
            // They call the program for this repository too, as long as it has a register.
            let still = "Commits here are still noted there, by the hooks that were left; 'gitregister pause' stops that.";
            assert!(out.contains(still), "{out}");
            assert!(captures(&second));

            // The option takes them away, for both.
            let out = second.ok(&["uninstall", "--shared-hooks"]);
            assert_eq!(lines(&out, "deleted").len(), 4, "{out}");
            assert!(!out.contains("still noted"), "{out}");
            assert_eq!(fs::read_dir(&shared).unwrap().count(), 0);
            assert!(!captures(&first) && !captures(&second));
            // With nothing left there, nothing is said of it.
            let out = second.ok(&["uninstall"]);
            assert!(!out.contains("still noted"), "{out}");
        }
    }
}

/// Puts the hooks into the configuration, and leaves the lines alone, which a move from one way to the other might not.
pub fn install_in_config(world: &World, shared: &str, scope: &str) {
    let nothing = world.dir.at("nothing");
    world.git(&["config", "core.hooksPath", &nothing]);
    world.ok(&["init", "--hooks", "config", "--no-agents"]);
    match scope {
        "--local" => world.git(&["config", "core.hooksPath", shared]),
        _ => world.git(&["config", "--unset", "core.hooksPath"]),
    }
}

/// The sections of our hooks in the configuration of a repository.
pub fn sections(world: &World) -> usize {
    let config = read(&world.dir.at("code/.git/config"));
    config.matches("[hook \"gitregister-").count()
}

// REQ-INST-001: the lines that another repository relies on are the way of this one too. `init` leaves them, puts nothing
// beside them, which would note every commit twice, and says so. Only `--shared-hooks` moves on, and then for both.
#[test]
fn init_keeps_the_lines_that_another_repository_uses() {
    let commands: [&[&str]; 2] = [
        &["init", "--no-agents"],
        &["init", "--hooks", "config", "--no-agents"],
    ];
    for scope in ["--local", "--global"] {
        // The hooks of the second one can be in the configuration from before the first one came to the directory.
        for (is_in_config, command) in [(false, 0), (true, 0), (false, 1), (true, 1)] {
            let command = commands[command];
            let ([first, second], shared) = two(scope);
            if is_in_config {
                install_in_config(&second, &shared, scope);
            }
            let hooks = crate::everything(&shared);
            let out = second.ok(command);
            assert_eq!(crate::everything(&shared), hooks);
            assert_eq!(sections(&second), 0);
            // One event for each commit, in both.
            assert!(captures(&first) && captures(&second), "{scope}");

            let left = lines(&out, "left");
            assert_eq!(left.len(), 4, "{out}");
            for (line, name) in left.iter().zip(HOOKS) {
                for part in [
                    format!("{shared}/{name}: "),
                    first.program(),
                    "'gitregister init --hooks config --shared-hooks'".to_string(),
                ] {
                    assert!(line.contains(&part), "{part}: {line}");
                }
            }
            let removed = if is_in_config { 4 } else { 0 };
            assert_eq!(lines(&out, "removed from").len(), removed, "{out}");
            assert!(lines(&out, "added to").is_empty(), "{out}");
            assert!(!out.contains("The hooks run"), "not this program: {out}");
            assert!(!out.contains("in the configuration of"), "{out}");
            let plan = second.ok(&[command, &["--dry-run"]].concat());
            assert_eq!(lines(&plan, "would leave").len(), 4, "{plan}");
            let place = format!("all 4 in {shared}");
            expect(&second.run(&["doctor"]), "git hooks", "ok", &place, None);
            let json = second.run(&[command, &["--json"]].concat()).json();
            let way = json.get("gitHooks").unwrap().get("way").unwrap();
            assert_eq!(way.as_str(), Some("lines"));

            let out = second.ok(&[command, &["--shared-hooks"]].concat());
            assert_eq!(lines(&out, "deleted").len(), 4, "{out}");
            assert_eq!(lines(&out, "added to").len(), 4, "{out}");
            assert!(out.contains("in the configuration of"), "{out}");
            assert_eq!(fs::read_dir(&shared).unwrap().count(), 0);
            assert_eq!(sections(&second), 4);
            assert!(captures(&second) && !captures(&first));
        }
    }
}

// REQ-INST-001, REQ-INST-003: lines that may not work are not called this repository's way. Nothing is put beside them
// either, and `init` and `doctor` name the command that writes them again.
#[test]
fn init_says_when_the_shared_lines_do_not_work() {
    let again = "gitregister init --hooks files --shared-hooks";
    for is_program_gone in [false, true] {
        let ([first, second], shared) = two("--global");
        let hook = format!("{shared}/post-commit");
        if is_program_gone {
            fs::remove_file(first.program()).unwrap();
        } else {
            let text = read(&hook).replace("command -v", "command -V");
            second.put(&hook, text.as_bytes(), 0o755);
        }
        let hooks = crate::everything(&shared);
        let broken = if is_program_gone { 4 } else { 1 };
        for args in [&["init", "--no-agents"][..], &["init", "--hooks", "config"]] {
            let ran = second.run(args);
            assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{}", ran.out);
            let failed = lines(&ran.out, "not possible");
            assert_eq!(failed.len(), broken, "{}", ran.out);
            let left = lines(&ran.out, "left").into_iter();
            // Neither Antigravity nor Pi is in this home, which a run that asks for agents says too.
            let left = left.filter(|line| !line.contains("/.gemini/") && !line.contains("/.pi/"));
            assert_eq!(left.count(), 4 - broken);
            for line in failed {
                assert!(line.contains(&format!("'{again}'")), "{line}");
            }
            assert_eq!(sections(&second), 0);
            assert_eq!(crate::everything(&shared), hooks);
        }
        // Who is in the configuration already stays there with these hooks.
        install_in_config(&second, &shared, "--global");
        let out = second.ok(&["init", "--no-agents"]);
        assert_eq!(lines(&out, "in place").len(), broken, "{out}");
        assert_eq!(lines(&out, "removed from").len(), 4 - broken, "{out}");
        assert_eq!(sections(&second), broken);
        if is_program_gone {
            let twice = "installed twice, as files and in the configuration";
            let ran = second.run(&["doctor"]);
            expect(&ran, "git hooks", "fail", twice, Some(again));
        }
        second.ok(&["uninstall"]);
        let ran = second.run(&["doctor"]);
        if is_program_gone {
            let (result, _, fix) = check(&ran, "hook program");
            assert_eq!(result, "fail");
            assert!(fix.unwrap().contains(&format!("'{again}'")), "{}", ran.out);
        } else {
            let found = "post-commit has lines of gitregister that are not as";
            expect(&ran, "git hooks", "fail", found, Some(again));
        }
        let args: Vec<&str> = again.split(' ').skip(1).collect();
        second.ok(&args);
        expect(&second.run(&["doctor"]), "git hooks", "ok", "all 4", None);
        assert!(captures(&second));
    }
}

// REQ-INST-001: Git does not run a file that is not executable, so its lines are no way at all, and the configuration is
// one for that hook. The others stay with their lines.
#[test]
fn a_shared_hook_that_git_does_not_run_is_no_way() {
    let ([_first, second], shared) = two("--global");
    second.git(&["config", "advice.ignoredHook", "false"]);
    let hook = format!("{shared}/post-commit");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o644)).unwrap();
    let hooks = crate::everything(&shared);
    let out = second.ok(&["init", "--no-agents"]);
    assert_eq!(lines(&out, "added to").len(), 1, "{out}");
    assert_eq!(lines(&out, "left").len(), 4, "{out}");
    assert_eq!(crate::everything(&shared), hooks);
    assert!(captures(&second));
    expect(&second.run(&["doctor"]), "git hooks", "ok", "3 in ", None);
}

// REQ-INST-001: a call that a person added in the shared directory is a way too, and no option takes it away.
#[test]
fn nothing_is_put_beside_a_shared_call_that_was_added_by_hand() {
    let world = World::new();
    let directory = world.dir.at("shared");
    world.git(&["config", "core.hooksPath", &directory]);
    world.git(&["config", "advice.ignoredHook", "false"]);
    let hook = format!("{directory}/post-commit");
    let script = format!(
        "#!/bin/sh\ngitregister_bin='{}'\n\"$gitregister_bin\" hook post-commit\n",
        world.program()
    );
    world.put(&hook, script.as_bytes(), 0o755);
    for args in [
        &["init", "--no-agents"][..],
        &["init", "--hooks", "config", "--no-agents", "--shared-hooks"],
    ] {
        let out = world.ok(args);
        let left = lines(&out, "left");
        assert!(left.len() == 1 && left[0].starts_with(&hook), "{out}");
        assert_eq!(sections(&world), 3, "{out}");
        assert_eq!(read(&hook), script);
        assert!(captures(&world));
    }
    expect(&world.run(&["doctor"]), "git hooks", "ok", "1 in ", None);
    // In a file that Git does not run it is none.
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o644)).unwrap();
    world.ok(&["init", "--no-agents"]);
    assert_eq!(sections(&world), 4);
    assert!(captures(&world));
    expect(&world.run(&["doctor"]), "git hooks", "ok", "all 4", None);
}

// REQ-INST-001: with the program of the lines gone, they run the one on `PATH`, and are in effect as long as there is one.
#[test]
fn shared_lines_that_run_the_program_on_the_path_are_a_way() {
    let ([first, mut second], shared) = two("--global");
    fs::remove_file(first.program()).unwrap();
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", second.dir.at("bin"));
    second.env.push(("PATH".to_string(), path));
    let hooks = crate::everything(&shared);
    let out = second.ok(&["init", "--no-agents"]);
    let left = lines(&out, "left");
    assert_eq!(left.len(), 4, "{out}");
    assert!(left[0].contains("run the gitregister on PATH for"), "{out}");
    assert_eq!((sections(&second), crate::everything(&shared)), (0, hooks));
    assert!(captures(&second));
}

// REQ-INST-001, REQ-INST-003: a hook that has no lines in the shared directory goes into the configuration, so that this
// repository has all four, each once.
#[test]
fn a_hook_that_the_shared_directory_lacks_goes_into_the_configuration() {
    let ([_first, second], shared) = two("--global");
    fs::remove_file(format!("{shared}/post-commit")).unwrap();
    let hooks = crate::everything(&shared);
    let (found, fix) = (
        "post-commit is not installed",
        "gitregister init --no-agents",
    );
    let ran = second.run(&["doctor"]);
    expect(&ran, "git hooks", "fail", found, Some(fix));
    let out = second.ok(&["init", "--no-agents"]);
    assert_eq!(lines(&out, "left").len(), 3, "{out}");
    assert_eq!(lines(&out, "added to").len(), 1, "{out}");
    assert!(out.contains("in the configuration of"), "{out}");
    assert_eq!(crate::everything(&shared), hooks);
    assert!(captures(&second));
    expect(&second.run(&["doctor"]), "git hooks", "ok", "3 in ", None);
}

// REQ-INST-004: `core.hooksPath` was set after `init`, as other tools do. `uninstall` takes the lines from where `init` put
// them, and says where Git looks now and what of gitregister is there.
#[test]
fn uninstall_says_where_git_looks_for_hooks_now() {
    let none = "and gitregister has none there.";
    let left = "and not all of gitregister were removed there, as said above.";
    let gone = "and those of gitregister there were removed too.";
    // With lines in the other directory too, which another repository put there.
    for (has_lines, options, what) in [
        (false, &[][..], none),
        (true, &[][..], left),
        (true, &["--shared-hooks"][..], gone),
    ] {
        let world = World::new();
        world.ok(&["init", "--hooks", "files", "--no-agents"]);
        let shared = world.dir.at("shared");
        fs::create_dir(&shared).unwrap();
        if has_lines {
            for name in HOOKS {
                fs::copy(world.hook(name), format!("{shared}/{name}")).unwrap();
            }
        }
        world.git(&["config", "core.hooksPath", &shared]);
        let out = world.ok(&[&["uninstall"], options].concat());
        for name in HOOKS {
            assert!(!fs::exists(world.hook(name)).unwrap(), "{out}");
        }
        let line = format!("  Git looks for hooks in {shared} today (core.hooksPath), {what}");
        let lines: Vec<&str> = out
            .lines()
            .filter(|l| l.contains("core.hooksPath"))
            .collect();
        assert_eq!(lines, [line], "{out}");
        // The second time nothing goes from the repository's own directory, and nothing is said.
        assert!(!world.ok(&["uninstall"]).contains("core.hooksPath"));
    }

    let world = World::new();
    world.ok(&["init", "--hooks", "files", "--no-agents"]);
    world.git(&["config", "core.hooksPath", ""]);
    let out = world.ok(&["uninstall"]);
    let line = "\n  core.hooksPath is \"\" today, which leads nowhere from here.\n";
    assert!(out.contains(line), "{out}");
    // Where nobody set it since, there is nothing to say.
    let world = World::new();
    world.ok(&["init", "--hooks", "files", "--no-agents"]);
    assert!(!world.ok(&["uninstall"]).contains("core.hooksPath"));
}
