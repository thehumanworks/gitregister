//! The three ways to install the Git hooks, each with commits, rewrites and pushes of real Git.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use register_core::json::Json;

use super::{HOOKS, World, lines, read};
use crate::doctor::expect;
use crate::{Footprint, git};

/// What has to be there before `init`, and its options, for each of the ways.
pub const WAYS: [(&str, bool, &[&str]); 3] = [
    ("files", false, &["init"]),
    ("config", true, &["init"]),
    ("lines", true, &["init", "--hooks", "files"]),
];

/// A repository in which `init` takes this way, and which has a hook for each name if that needs one.
fn world(has_hooks: bool, object_format: &str) -> World {
    let world = World::with_format(object_format);
    if has_hooks {
        for name in HOOKS {
            world.put(&world.hook(name), b"#!/bin/sh\nexit 0\n", 0o755);
        }
    }
    world
}

/// The way that the data of `init` names.
fn way(world: &World, args: &[&str]) -> String {
    let ran = world.run(&[args, &["--json", "--dry-run"]].concat());
    let json = ran.json();
    let way = json.get("gitHooks").unwrap().get("way").unwrap();
    way.as_str().unwrap().to_string()
}

// REQ-INST-001: every operation leaves its events, once, and Git prints nothing that is ours.
#[test]
fn every_way_records_every_operation() {
    for (name, has_hooks, args) in WAYS {
        for object_format in ["sha1", "sha256"] {
            let world = world(has_hooks, object_format);
            assert_eq!(way(&world, args), name);
            world.ok(args);
            let _queue = world.hold_queue();
            let expected = world.work();
            assert_eq!(world.take(), expected, "{name} {object_format}");
        }
    }
}

// REQ-INST-001: the program is gone, and nobody notices.
#[test]
fn without_the_program_every_operation_succeeds_in_silence() {
    for (name, has_hooks, args) in WAYS {
        let world = world(has_hooks, "sha1");
        world.ok(args);
        fs::remove_file(world.program()).unwrap();
        // It fails when Git does or when anything is printed.
        world.work();
        assert_eq!(world.take().kinds, [""; 0], "{name}");
    }
}

// REQ-INST-001: the program was moved to a directory of `PATH`.
#[test]
fn a_program_that_moved_is_found_on_path() {
    for (_, has_hooks, args) in WAYS {
        let mut world = world(has_hooks, "sha1");
        world.ok(args);
        let _queue = world.hold_queue();
        fs::create_dir(world.dir.at("other")).unwrap();
        fs::rename(world.program(), world.dir.at("other/gitregister")).unwrap();
        let path = std::env::var("PATH").unwrap();
        let path = format!("{}:{path}", world.dir.at("other"));
        world.env.push(("PATH".to_string(), path));
        world.git(&["commit", "-q", "--allow-empty", "-m", "moved"]);
        assert_eq!(world.take().kinds, ["commit"]);
    }
}

// REQ-INST-001, REQ-INST-004: twice is once, and `uninstall` gives back every byte and every mode.
#[test]
fn uninstall_gives_back_what_was_there() {
    for (name, has_hooks, args) in WAYS {
        let world = world(has_hooks, "sha1");
        world.put(&world.hook("pre-commit"), b"#!/bin/sh\n", 0o755);
        let before = world.installed();
        let settings = git(world.code(), &["config", "--list", "--local"]);
        // `uninstall` where `init` never was.
        world.ok(&["uninstall"]);
        assert_eq!(world.installed(), before);

        world.ok(args);
        let after = world.installed();
        assert_ne!(after, before);
        let again = world.ok(args);
        assert_eq!(world.installed(), after, "{name}");
        assert_eq!(lines(&again, "in place").len(), 6, "{again}");
        if name != "config" {
            let config = world.dir.at("code/.git/config");
            assert_eq!(
                after[config.as_ref() as &std::path::Path],
                before[config.as_ref() as &std::path::Path]
            );
        }

        world.ok(&["uninstall"]);
        assert_eq!(world.installed(), before, "{name}");
        assert_eq!(
            git(world.code(), &["config", "--list", "--local"]),
            settings
        );
        let nothing = world.ok(&["uninstall"]);
        assert!(nothing.starts_with("No Git hook of gitregister is here.\n"));
        assert_eq!(world.installed(), before, "{name}");
    }
}

// REQ-INST-001: `init` moves from any way to any other and leaves one of them.
#[test]
fn init_moves_from_one_way_to_another() {
    let ways: [&[&str]; 2] = [
        &["init", "--hooks", "files"],
        &["init", "--hooks", "config"],
    ];
    for has_hooks in [false, true] {
        for (first, second) in [(ways[0], ways[1]), (ways[1], ways[0])] {
            let world = world(has_hooks, "sha1");
            let before = world.installed();
            world.ok(second);
            let expected = world.installed();
            world.ok(&["uninstall"]);
            world.ok(first);
            world.ok(second);
            assert_eq!(world.installed(), expected, "{first:?} {second:?}");
            let queue = world.hold_queue();
            world.git(&["commit", "-q", "--allow-empty", "-m", "once"]);
            assert_eq!(world.take().kinds, ["commit"]);
            drop(queue);
            world.ok(&["uninstall"]);
            assert_eq!(world.installed(), before);
        }
    }
}

// REQ-INST-001, REQ-STORE-001, REQ-STORE-004: of the repository only the hook files, or four sections of the
// configuration, change.
#[test]
fn nothing_else_in_the_repository_changes() {
    for (name, has_hooks, args) in WAYS {
        let world = world(has_hooks, "sha1");
        world.put(&world.dir.at("code/file"), b"not known to Git", 0o644);
        let mut before = world.files();
        let answers = Footprint::of(world.code());
        world.ok(&["init", "--no-agents", "--dry-run"]);
        assert_eq!(world.files(), before, "a plan");
        assert!(!fs::exists(world.register()).unwrap());
        assert_eq!(Footprint::of(world.code()), answers);

        world.ok(&[args, &["--no-agents"]].concat());
        let mut after = world.files();
        let config = world.dir.at("code/.git/config");
        let hooks = world.dir.at("code/.git/hooks");
        for files in [&mut before, &mut after] {
            files.retain(|path, _| match name {
                "config" => *path != config,
                _ => !path.starts_with(&hooks),
            });
        }
        assert_eq!(after, before, "{name}");
        let settings = git(world.code(), &["config", "--list", "--local"]);
        let ours = settings.lines().filter(|line| line.starts_with("hook."));
        assert!(
            ours.clone()
                .all(|line| line.starts_with("hook.gitregister-"))
        );
        assert_eq!(ours.count(), if name == "config" { 8 } else { 0 });
    }
}

// REQ-INST-002: a plan has the lines of the deed and changes nothing, here or in the home.
#[test]
fn a_plan_says_what_would_be_done_and_does_nothing() {
    for (_, has_hooks, args) in WAYS {
        let world = world(has_hooks, "sha1");
        fs::create_dir_all(world.dir.at("home/.gemini/antigravity")).unwrap();
        fs::create_dir_all(world.dir.at("home/.pi/agent")).unwrap();
        let before = world.files();
        let plan = world.ok(&[args, &["--dry-run"]].concat());
        assert_eq!(world.files(), before);
        assert!(!fs::exists(world.register()).unwrap());
        assert!(plan.starts_with("Would create the register"), "{plan}");
        assert!(
            plan.ends_with("This was a plan. Nothing was changed.\n"),
            "{plan}"
        );
        let deed = world.ok(args);
        let places = |out: &str| -> Vec<String> {
            let steps = out.lines().filter(|line| {
                line.starts_with("  ") && line.contains(" /") && !line.contains("  path  ")
            });
            let place = |line: &str| line[line.find(" /").unwrap()..].to_string();
            steps
                .map(place)
                .filter(|place| place != " /hooks.")
                .collect()
        };
        assert_eq!(places(&plan), places(&deed));
        // Four hooks of Git and four agents.
        assert_eq!(places(&deed).len(), 8);
        assert!(!deed.contains("would"), "{deed}");
        // The second time there is nothing to do, and the plan says so.
        let after = world.files();
        let plan = world.ok(&[args, &["--dry-run"]].concat());
        assert!(!plan.contains("would "), "{plan}");
        assert_eq!(world.files(), after);
    }
}

// REQ-INST-001: the file of a new hook can be run, one that lost that gets it back, and a moved program is written in.
#[test]
fn init_puts_right_what_is_no_longer_so() {
    let world = World::new();
    world.ok(&["init"]);
    let hook = world.hook("post-commit");
    let mode = |path: &str| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode(&hook), 0o755);
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o644)).unwrap();
    fs::remove_file(world.hook("pre-push")).unwrap();
    let out = world.ok(&["init"]);
    assert_eq!(lines(&out, "updated"), [hook.as_str()]);
    assert_eq!(lines(&out, "created"), [world.hook("pre-push")]);
    assert_eq!(mode(&hook), 0o755);

    for args in [&["init"][..], &["init", "--hooks", "config"]] {
        world.ok(args);
        let before = world.installed();
        let moved = world.dir.at("it's moved/gitregister");
        fs::create_dir(world.dir.at("it's moved")).unwrap();
        fs::rename(world.program(), &moved).unwrap();
        let ran = world.ran(world.command(&moved, args));
        assert_eq!(ran.status, 0, "{}", ran.out);
        assert_eq!(lines(&ran.out, "updated").len(), 6, "{}", ran.out);
        assert_ne!(world.installed(), before);
        let queue = world.hold_queue();
        world.git(&["commit", "-q", "--allow-empty", "-m", "moved"]);
        assert_eq!(world.take().kinds, ["commit"]);
        drop(queue);
        fs::rename(&moved, world.program()).unwrap();
        fs::remove_dir(world.dir.at("it's moved")).unwrap();
        world.ok(args);
        assert_eq!(world.installed(), before);
    }
}

// REQ-INST-001: an event without a command stops every commit, and `init` puts that right too.
#[test]
fn a_damaged_section_is_written_anew() {
    let world = World::new();
    world.ok(&["init", "--hooks", "config"]);
    let whole = world.installed();
    let config = world.dir.at("code/.git/config");
    let section = "hook.gitregister-post-commit";
    let settle = |args: &[&str]| git(world.code(), &[&["config", "--local"], args].concat());
    let damages: [&dyn Fn(); 5] = [
        &|| drop(settle(&["--unset", &format!("{section}.command")])),
        &|| drop(settle(&["--add", &format!("{section}.command"), "false"])),
        &|| {
            drop(settle(&[
                "--add",
                &format!("{section}.event"),
                "pre-commit",
            ]))
        },
        &|| drop(settle(&[&format!("{section}.event"), "pre-commit"])),
        &|| drop(settle(&[&format!("{section}.enabled"), "false"])),
    ];
    for damage in damages {
        damage();
        let out = world.ok(&["init", "--hooks", "config"]);
        assert_eq!(lines(&out, "updated"), [format!("{config} [{section}]")]);
        let sorted = |text: &str| {
            let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
            lines.sort();
            lines
        };
        let (_, (before, _)) = whole
            .iter()
            .find(|(path, _)| path.ends_with("config"))
            .unwrap();
        assert_eq!(
            sorted(&read(&config)),
            sorted(std::str::from_utf8(before).unwrap())
        );
        let _queue = world.hold_queue();
        world.git(&["commit", "-q", "--allow-empty", "-m", "again"]);
        assert_eq!(world.take().kinds, ["commit"]);
    }
}

// REQ-INST-001, REQ-STORE-003: a linked worktree has the hooks of the common directory.
#[test]
fn worktrees_share_the_hooks() {
    let world = World::new();
    let tree = world.dir.at("tree");
    world.git(&["worktree", "add", "-q", &tree]);
    let out = world.ok(&["-C", "../tree", "init"]);
    assert_eq!(lines(&out, "created")[0], world.hook("prepare-commit-msg"));
    let _queue = world.hold_queue();
    world.git(&["-C", &tree, "commit", "-q", "--allow-empty", "-m", "there"]);
    world.git(&["commit", "-q", "--allow-empty", "-m", "here"]);
    assert_eq!(world.take().kinds, ["commit", "commit"]);
}

// REQ-INST-001, REQ-STORE-003, ARCHITECTURE section 7.3: a bare repository gets everything except hooks. A worktree of it
// is where somebody works, and gets them.
#[test]
fn a_bare_repository_gets_no_hooks_and_its_worktree_does() {
    let world = World::new();
    let bare = world.dir.at("bare");
    let in_bare = |args: &[&str]| world.run(&[&["-C", &bare], args].concat());
    let before = world.files();
    let ran = in_bare(&["init"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert!(ran.out.starts_with("Created the register"), "{}", ran.out);
    let none = "Hooks: none. Nobody commits in a bare repository; run 'gitregister init' in a worktree of it to record what happens there.\n";
    assert!(ran.out.contains(none), "{}", ran.out);
    let mut after = world.files();
    after.retain(|path, _| !path.starts_with(format!("{bare}/register")));
    assert_eq!(after, before);
    let json = in_bare(&["init", "--json"]).json();
    let Json::Object(members) = json else {
        panic!()
    };
    let names: Vec<&str> = members.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["dryRun", "store"], "what does not apply is absent");
    for args in [
        &["init", "--hooks", "files"][..],
        &["init", "--shared-hooks"],
    ] {
        assert_eq!(in_bare(args).status, 1, "it was asked for");
    }
    assert_eq!(
        in_bare(&["init", "--agent", "codex", "--dry-run"]).status,
        0
    );
    let doctor = in_bare(&["doctor"]);
    assert_eq!(doctor.status, 0);
    for name in ["git hooks", "claude-code", "codex"] {
        let why = "a bare repository records no work";
        expect(&doctor, name, "skip", why, None);
    }

    world.git(&["push", "-q", "origin", "main"]);
    let tree = world.dir.at("tree");
    world.git(&["-C", &bare, "worktree", "add", "-q", &tree, "main"]);
    let out = world.ok(&["-C", &tree, "init"]);
    let hook = format!("{bare}/hooks/prepare-commit-msg");
    assert_eq!(lines(&out, "created")[0], hook);
    world.git(&["-C", &tree, "commit", "-q", "--allow-empty", "-m", "x"]);
    expect(&in_bare(&["doctor"]), "git hooks", "ok", "all 4 in", None);
    assert_eq!(lines(&in_bare(&["init"]).out, "deleted"), [""; 0]);
    let out = world.ok(&["-C", &bare, "uninstall", "--delete-data"]);
    assert_eq!(lines(&out, "deleted").len(), 4, "{out}");
    assert!(out.contains(&format!("Deleted {bare}/register: ")), "{out}");
}
