//! Hooks of somebody else: they keep working, and `uninstall` leaves them as they were or as they are now.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

use super::{HOOKS, World, lines, read};
use crate::doctor::expect;
use crate::git;

/// The shells that `init` adds lines to scripts of, as far as they are here: all of them in the dev shell.
fn shells() -> Vec<(&'static str, PathBuf)> {
    let path = std::env::var_os("PATH").unwrap();
    let find = |name: &str| {
        let mut files = std::env::split_paths(&path).map(|dir| dir.join(name));
        files.find(|file| file.is_file())
    };
    let shells = ["sh", "bash", "dash", "zsh", "ksh"].map(|name| Some((name, find(name)?)));
    let shells: Vec<_> = shells.into_iter().flatten().collect();
    let is_dev_shell = std::env::var_os("GITREGISTER_DEVSHELL").is_some();
    assert!(!is_dev_shell || shells.len() == 5, "{shells:?}");
    shells
}

/// Puts a hook at each name that notes its arguments and its input in `seen/<name>` and ends with `status`.
fn write_hooks(world: &World, first: &str, second: &str, status: u8) {
    for name in HOOKS {
        let seen = world.dir.at(&format!("seen/{name}"));
        let text = format!(
            "{first}\n{second}\nfor one in \"$@\"; do printf '%s|' \"$one\"; done >>'{seen}'\necho >>'{seen}'\ncat >>'{seen}'\nexit {status}\n"
        );
        world.put(&world.hook(name), text.as_bytes(), 0o755);
    }
}

/// What the hooks noted since the last look.
fn seen(world: &World) -> [String; 4] {
    HOOKS.map(|name| {
        let path = world.dir.at(&format!("seen/{name}"));
        let text = fs::read_to_string(&path).unwrap_or_default();
        let _ = fs::remove_file(path);
        text
    })
}

/// What the hooks have to note when `World::work` gave these pairs, for a repository that pushes to `../bare`.
fn expected(pairs: &[Vec<(String, String)>], pushed: &str) -> [String; 4] {
    let message = ".git/COMMIT_EDITMSG|message|\n";
    // The rebase gives no message on its command line. What Git calls the hook with there is seen without us.
    let rewrite = |how: &str, pairs: &[(String, String)]| {
        let pairs = pairs.iter().map(|(old, new)| format!("{old} {new}\n"));
        format!("{how}|\n{}", pairs.collect::<String>())
    };
    let zeros = "0".repeat(40);
    [
        message.repeat(6),
        "\n".repeat(9),
        rewrite("amend", &pairs[0]) + &rewrite("rebase", &pairs[1]),
        format!(
            "origin|../bare|\nrefs/heads/side {pushed} refs/heads/side {zeros}\norigin|../bare|\n(delete) {zeros} refs/heads/side {pushed}\n"
        ),
    ]
}

/// Works, and compares what somebody's hooks and ours were given with what Git gave.
fn check(world: &World, what: &str) {
    let _queue = world.hold_queue();
    fs::create_dir_all(world.dir.at("seen")).unwrap();
    let events = world.work();
    assert_eq!(world.take(), events, "{what}");
    let pushed = events.pairs[1][2].1.clone();
    let mut seen = seen(world);
    // The three commits of the rebase are prepared too, by the message of the commit that is picked.
    let expected = expected(&events.pairs, &pushed);
    let own = expected[0].clone();
    assert!(
        seen[0].starts_with(&own[..own.len() / 6 * 5]),
        "{what}: {}",
        seen[0]
    );
    seen[0] = own;
    assert_eq!(seen, expected, "{what}");
}

// REQ-INST-001: with ours beside it, in it, and in whatever shell it is, a hook gets what Git gives it.
#[test]
fn a_hook_keeps_its_arguments_and_its_input() {
    let mut cases: Vec<(String, &[&str])> = vec![("#!/bin/sh".to_string(), &["init"])];
    for (_, shell) in shells() {
        cases.push((
            format!("#!{}", shell.display()),
            &["init", "--hooks", "files"],
        ));
    }
    cases.push((
        "#!/usr/bin/env bash".to_string(),
        &["init", "--hooks", "files"],
    ));
    std::thread::scope(|scope| {
        for (first, args) in &cases {
            scope.spawn(move || {
                for second in [":", "set -eu"] {
                    let world = World::new();
                    write_hooks(&world, first, second, 0);
                    let before = world.installed();
                    world.ok(args);
                    check(&world, &format!("{first} {second} {args:?}"));
                    world.ok(&["uninstall"]);
                    assert_eq!(world.installed(), before);
                }
            });
        }
    });
}

// REQ-INST-001: what a hook decides is what happens.
#[test]
fn the_status_of_a_hook_still_decides() {
    for args in [&["init"][..], &["init", "--hooks", "files"]] {
        let world = World::new();
        write_hooks(&world, "#!/bin/sh", "set -eu", 1);
        world.ok(args);
        let _queue = world.hold_queue();
        fs::create_dir(world.dir.at("seen")).unwrap();
        let commit = ["commit", "-q", "--allow-empty", "-m", "stopped"];
        let push = ["push", "-q", "origin", "main"];
        let before = world.id("HEAD");
        assert!(!world.try_git(&commit).status.success(), "{args:?}");
        assert_eq!(world.id("HEAD"), before);
        assert!(!world.try_git(&push).status.success(), "{args:?}");
        assert_eq!(git(world.dir.at("bare"), &["for-each-ref"]), "");

        for name in HOOKS {
            let hook = world.hook(name);
            let text = read(&hook).replace("exit 1", "exit 0");
            world.put(&hook, text.as_bytes(), 0o755);
        }
        world.git(&commit);
        world.git(&push);
        assert_ne!(git(world.dir.at("bare"), &["for-each-ref"]), "");
    }
}

// REQ-INST-004: what somebody wrote around our lines since then stays.
#[test]
fn uninstall_leaves_what_was_added_since() {
    let world = World::new();
    world.put(
        &world.hook("pre-push"),
        b"#!/bin/bash\necho theirs\n",
        0o700,
    );
    world.ok(&["init", "--hooks", "files"]);
    for name in ["pre-push", "post-commit"] {
        let text = read(&world.hook(name));
        let text = text.replacen("\n# >>> ", "\necho before\n# >>> ", 1) + "echo after";
        world.put(&world.hook(name), text.as_bytes(), 0o700);
    }
    let out = world.ok(&["uninstall"]);
    assert_eq!(lines(&out, "deleted").len(), 2, "{out}");
    let changed = [world.hook("post-commit"), world.hook("pre-push")];
    assert_eq!(lines(&out, "removed from"), changed);
    assert_eq!(read(&changed[0]), "#!/bin/sh\necho before\necho after");
    assert_eq!(
        read(&changed[1]),
        "#!/bin/bash\necho before\necho theirs\necho after"
    );
    let mode = fs::metadata(&changed[1]).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o700);
}

// REQ-INST-001: a hook that cannot be changed is named with the line to add, and the others are installed.
#[test]
fn a_hook_that_cannot_be_changed_is_left_alone() {
    let world = World::new();
    let hook = world.hook("post-commit");
    let program = world.program();
    let real = world.dir.at("elsewhere");
    let cases: [(&str, &dyn Fn()); 5] = [
        ("it is not a script of sh", &|| {
            world.put(&hook, b"#!/usr/bin/env python3\nprint()\n", 0o755);
        }),
        ("it is not executable", &|| {
            world.put(&hook, b"#!/bin/sh\n", 0o644);
        }),
        ("it is a symbolic link", &|| {
            world.put(&real, b"#!/bin/sh\n", 0o755);
            symlink(&real, &hook).unwrap();
        }),
        ("it is not a file", &|| fs::create_dir(&hook).unwrap()),
        ("its first line has no line end", &|| {
            world.put(&hook, b"#!/bin/sh", 0o755);
        }),
    ];
    for (why, make) in cases {
        make();
        let before = world.files();
        let ran = world.run(&["init", "--hooks", "files", "--no-agents"]);
        assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{}", ran.out);
        let [line] = lines(&ran.out, "not possible")[..] else {
            panic!("{}", ran.out);
        };
        assert!(line.starts_with(&format!("{hook}: {why}")), "{line}");
        let by_hand = ran
            .out
            .lines()
            .find(|line| line.contains("gitregister_bin="));
        if why != "its first line has no line end" {
            let line = by_hand.unwrap().trim_start();
            assert!(line.contains(&program) && line.contains("hook post-commit \"$@\""));
        }
        assert_eq!(lines(&ran.out, "created").len(), 3, "{}", ran.out);
        for name in HOOKS.iter().filter(|name| **name != "post-commit") {
            assert!(read(&world.hook(name)).contains("# >>> gitregister >>>"));
            fs::remove_file(world.hook(name)).unwrap();
        }
        assert_eq!(world.files(), before, "{why}");
        let _ = fs::remove_file(&hook).or_else(|_| fs::remove_dir(&hook));
    }
}

// REQ-INST-001: a person followed the advice, and `init` and `doctor` see it.
#[test]
fn a_call_that_was_added_by_hand_counts() {
    let world = World::new();
    let hook = world.hook("post-commit");
    world.put(&hook, b"#!/usr/bin/env python3\n", 0o755);
    let ran = world.run(&["init", "--hooks", "files"]);
    let line = ran
        .out
        .lines()
        .find(|line| line.contains("gitregister_bin="));
    let line = line.unwrap().trim_start();
    let script = format!("#!/usr/bin/env -S sh -eu -c '. \"$0\"'\n# another language\n{line}\n");
    world.put(&hook, script.as_bytes(), 0o755);
    let ran = world.run(&["init", "--hooks", "files"]);
    assert_eq!(ran.status, 0, "{}", ran.out);
    assert!(lines(&ran.out, "left")[0].starts_with(&hook), "{}", ran.out);
    assert_eq!(read(&hook), script);
    let doctor = world.run(&["doctor"]).out;
    assert!(doctor.contains("ok    git hooks    all 4 in "), "{doctor}");
}

// REQ-INST-001: markers that do not pair are refused both ways, and the message says what to do.
#[test]
fn damaged_markers_are_not_guessed_about() {
    let world = World::new();
    world.ok(&["init"]);
    let hook = world.hook("post-commit");
    let text = read(&hook).replace("# <<< gitregister <<<\n", "");
    world.put(&hook, text.as_bytes(), 0o755);
    for args in [&["init", "--hooks", "files"][..], &["uninstall"]] {
        let ran = world.run(args);
        assert_eq!((ran.status, ran.err.as_str()), (1, ""));
        assert!(
            lines(&ran.out, "not possible")[0].contains("once each"),
            "{}",
            ran.out
        );
        assert_eq!(read(&hook), text);
    }
}

/// A directory with one hook of somebody, which `core.hooksPath` names in `scope`.
fn shared(world: &World, scope: &str, value: &str) {
    let hook = world.dir.at("shared/post-commit");
    world.put(&hook, b"#!/bin/sh\n", 0o755);
    world.git(&["config", scope, "core.hooksPath", value]);
}

// REQ-INST-001: a directory that others may use is changed only when somebody says so.
#[test]
fn a_shared_directory_is_refused_until_it_is_allowed() {
    for (scope, value) in [("--local", "../shared"), ("--global", "/absolute")] {
        let world = World::new();
        let directory = world.dir.at("shared");
        let value = value.replace("/absolute", &directory);
        shared(&world, scope, &value);
        let before = world.files();
        let ran = world.run(&["init", "--hooks", "files"]);
        assert_eq!(ran.status, 2);
        assert!(ran.out.starts_with("Created the register"), "{}", ran.out);
        assert_eq!(ran.err.lines().count(), 1);
        for part in ["no hook was installed", "--shared-hooks", value.as_str()] {
            assert!(ran.err.contains(part), "{}", ran.err);
        }
        assert_eq!(world.files(), before, "also no hook of an agent");
        let json = world.run(&["init", "--hooks", "files", "--json"]).json();
        assert!(json.get("error").is_some() && json.get("gitHooks").is_none());

        // The configuration needs nobody's directory.
        let out = world.ok(&["init"]);
        assert_eq!(lines(&out, "added to").len(), 4, "{out}");
        let queue = world.hold_queue();
        world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
        assert_eq!(world.take().kinds, ["commit"]);
        drop(queue);

        let out = world.ok(&["init", "--hooks", "files", "--shared-hooks"]);
        assert_eq!(
            lines(&out, "added to"),
            [format!("{directory}/post-commit")]
        );
        assert_eq!(lines(&out, "removed from").len(), 4, "{out}");
        assert!(!fs::exists(world.hook("post-commit")).unwrap());
        let queue = world.hold_queue();
        world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
        assert_eq!(world.take().kinds, ["commit"]);

        drop(queue);

        // Back to the configuration. The lines stay, whoever made the setting, until somebody says so.
        let ran = world.run(&["init", "--hooks", "config"]);
        assert_eq!(ran.status, 0);
        // The four, and Antigravity, which is not there.
        assert_eq!(lines(&ran.out, "left").len(), 5, "{}", ran.out);
        world.ok(&["init", "--hooks", "config", "--shared-hooks"]);
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        world.ok(&["init", "--hooks", "files", "--shared-hooks"]);
        world.ok(&["uninstall", "--shared-hooks"]);
        world.ok(&["uninstall", "--agents", "--delete-data"]);
        let mut after = world.files();
        let mut before = before;
        for files in [&mut after, &mut before] {
            files.retain(|path, _| path.starts_with(&directory) || path.ends_with("config"));
        }
        assert_eq!(after, before);
    }
}

// REQ-INST-004: in a repository without a register nothing says that the lines are its own.
#[test]
fn uninstall_leaves_the_lines_that_another_repository_uses() {
    let world = World::new();
    shared(&world, "--global", &world.dir.at("shared"));
    world.ok(&["init", "--hooks", "files", "--shared-hooks", "--no-agents"]);
    let before = world.files();
    let bare = world.dir.at("bare");
    let out = world.ok(&["-C", &bare, "uninstall"]);
    assert_eq!(lines(&out, "left").len(), 4, "{out}");
    assert!(out.ends_with("There is no recorded data here.\n"), "{out}");
    assert_eq!(world.files(), before);
}

// REQ-INST-001: settings that lead nowhere, and one that leads to the repository's own directory.
#[test]
fn a_hooks_path_can_lead_anywhere() {
    let world = World::new();
    let set = |value: &str| world.git(&["config", "core.hooksPath", value]);
    for value in ["/dev/null", ""] {
        set(value);
        let out = world.ok(&["init", "--no-agents"]);
        assert_eq!(
            lines(&out, "in place").len() + lines(&out, "added to").len(),
            4
        );
        let ran = world.run(&["init", "--hooks", "files", "--shared-hooks", "--no-agents"]);
        // An empty value names no directory; in a file nothing can be created.
        assert_eq!(
            ran.status,
            if value.is_empty() { 2 } else { 1 },
            "{}",
            ran.out
        );
        let _queue = world.hold_queue();
        let expected = world.work();
        assert_eq!(world.take(), expected, "the old way is still there");
    }
    let own = world.dir.at("code/.git/hooks");
    set(&own);
    fs::rename(&own, world.dir.at("kept")).unwrap();
    let plan = world.ok(&["init", "--no-agents", "--dry-run"]);
    assert!(
        plan.contains(&format!("  would create      {own}/post-commit\n")),
        "{plan}"
    );
    fs::rename(world.dir.at("kept"), &own).unwrap();
    let out = world.ok(&["init", "--no-agents"]);
    assert_eq!(lines(&out, "created").len(), 4, "{out}");
}

// REQ-INST-001, ARCHITECTURE section 7.2: nothing is written through a link in the place of the hooks directory.
#[test]
fn a_linked_directory_is_not_written_through() {
    let world = World::new();
    let hooks = world.dir.at("code/.git/hooks");
    fs::rename(&hooks, world.dir.at("elsewhere")).unwrap();
    symlink(world.dir.at("elsewhere"), &hooks).unwrap();
    let before = world.files();
    let ran = world.run(&["init", "--hooks", "files", "--no-agents"]);
    assert_eq!(ran.status, 1);
    assert_eq!(lines(&ran.out, "not possible").len(), 4, "{}", ran.out);
    assert_eq!(world.files(), before);
    let out = world.ok(&["init", "--no-agents"]);
    assert_eq!(lines(&out, "added to").len(), 4, "{out}");
}

// REQ-INST-001: a hook that only mentions us does not call us, and a long one is a hook like any other.
#[test]
fn a_hook_that_mentions_the_program_or_is_long_gets_the_lines() {
    let long = format!("#!/bin/sh\n{}", "# a long story\n".repeat(5000));
    for text in [
        "#!/bin/sh\n# gitregister would be nice here\n",
        "#!/bin/sh\n# the hook post-commit of the team\n",
        &long,
    ] {
        let world = World::new();
        let hook = world.hook("post-commit");
        world.put(&hook, text.as_bytes(), 0o755);
        let before = world.installed();
        expect(
            &world.run(&["doctor"]),
            "git hooks",
            "warn",
            "none is",
            Some("gitregister init"),
        );
        let out = world.ok(&["init", "--hooks", "files", "--no-agents"]);
        assert_eq!(lines(&out, "added to"), [hook.as_str()]);
        let queue = world.hold_queue();
        world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
        assert_eq!(world.take().kinds, ["commit"]);
        drop(queue);
        world.ok(&["uninstall"]);
        assert_eq!(world.installed(), before);
    }
}

// REQ-INST-001: a relative directory begins at the top of the worktree, wherever the command is run.
#[test]
fn a_relative_directory_is_found_from_a_subdirectory() {
    let world = World::new();
    shared(&world, "--local", "../shared");
    fs::create_dir(world.dir.at("code/sub")).unwrap();
    let args = ["-C", "sub", "init", "--hooks", "files", "--shared-hooks"];
    let out = world.ok(&args);
    let hook = world.dir.at("shared/post-commit");
    assert_eq!(lines(&out, "added to"), [hook]);
    let _queue = world.hold_queue();
    world.git(&["-C", "sub", "commit", "-q", "--allow-empty", "-m", "x"]);
    assert_eq!(world.take().kinds, ["commit"]);
}

/// The most that is read of a hook file.
const MOST_READ: usize = 1024 * 1024;

// REQ-INST-001, REQ-INST-004: a script that can take the lines and still be read is changed and given back. One byte more,
// and it is left alone with the line to add by hand, because nobody could take the lines out again.
#[test]
fn a_hook_stays_as_small_as_what_is_read() {
    let world = World::new();
    let hook = world.hook("post-commit");
    let script = |size: usize| {
        let start = "#!/bin/sh\nexit 0\n";
        format!("{start}{}", "#".repeat(size - start.len()))
    };
    let init = ["init", "--hooks", "files", "--no-agents"];
    world.put(&hook, script(100).as_bytes(), 0o755);
    world.ok(&init);
    let lines_of_ours = fs::read(&hook).unwrap().len() - 100;
    world.ok(&["uninstall"]);

    let largest = script(MOST_READ - lines_of_ours);
    world.put(&hook, largest.as_bytes(), 0o755);
    let before = world.installed();
    let out = world.ok(&init);
    assert_eq!(lines(&out, "added to"), [hook.as_str()]);
    assert_eq!(fs::read(&hook).unwrap().len(), MOST_READ);
    assert_eq!(lines(&world.ok(&init), "in place").len(), 4);
    expect(&world.run(&["doctor"]), "git hooks", "ok", "all 4 in", None);
    // A program with a longer path does not fit. The lines that are there stay, and can be taken out.
    let longer = world.dir.at("a longer name/gitregister");
    world.put(&longer, &fs::read(world.program()).unwrap(), 0o755);
    let ran = world.ran(world.command(&longer, &init));
    assert_eq!(ran.status, 1, "{}", ran.out);
    let failed = lines(&ran.out, "not possible");
    assert!(
        failed.len() == 1 && failed[0].starts_with(&hook),
        "{}",
        ran.out
    );
    assert!(!ran.out.contains("let it run this line"), "{}", ran.out);
    world.ok(&["uninstall"]);
    assert_eq!(world.installed(), before);

    // The same at a size that is over the limit before anything is added.
    for size in [largest.len() + 1, MOST_READ - 1, MOST_READ, MOST_READ + 1] {
        world.put(&hook, script(size).as_bytes(), 0o755);
        let before = world.installed();
        let ran = world.run(&init);
        assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{size}");
        let failed = lines(&ran.out, "not possible");
        assert!(
            failed.len() == 1 && failed[0].starts_with(&hook),
            "{}",
            ran.out
        );
        let mut said = ran.out.lines().map(str::trim_start);
        let by_hand = said.find(|line| line.contains("gitregister_bin="));
        assert!(by_hand.unwrap().contains("hook post-commit \"$@\""));
        assert_eq!(lines(&ran.out, "created").len(), 3, "{}", ran.out);
        world.ok(&["uninstall"]);
        assert_eq!(world.installed(), before, "{size}");
    }
}

// REQ-INST-001, REQ-INST-003: a comment with the words of a call is none, for `init` and for `doctor`.
#[test]
fn a_comment_is_no_call() {
    for text in [
        "#!/bin/sh\n# TODO: gitregister hook post-commit\nexit 0\n",
        "#!/bin/sh\nexit 0 # gitregister hook post-commit \"$@\"\n",
    ] {
        let world = World::new();
        let hook = world.hook("post-commit");
        world.put(&hook, text.as_bytes(), 0o755);
        let before = world.installed();
        let (warned, init) = ("none is installed", Some("gitregister init"));
        expect(&world.run(&["doctor"]), "git hooks", "warn", warned, init);
        let out = world.ok(&["init", "--hooks", "files", "--no-agents"]);
        assert_eq!(lines(&out, "added to"), [hook.as_str()]);
        let queue = world.hold_queue();
        world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
        assert_eq!(world.take().kinds, ["commit"]);
        drop(queue);
        world.ok(&["uninstall"]);
        assert_eq!(world.installed(), before);
    }
}
