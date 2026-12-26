//! What a script in the place of `git` can show and a machine in good order does not: an older Git, a configuration that
//! cannot be written, and somebody who changes a file at the wrong moment.

use std::fs;

use super::{World, lines, read};
use crate::doctor::expect;
use crate::held::Held;

/// Puts a script before the real Git, which is asked when the script did not end.
pub fn before_git(world: &mut World, script: &str) {
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path).map(|dir| dir.join("git"));
    let real = real.into_iter().find(|git| git.is_file()).unwrap();
    let text = format!("#!/bin/sh\n{script}\nexec '{}' \"$@\"\n", real.display());
    world.put(&world.dir.at("wrapped/git"), text.as_bytes(), 0o755);
    let path = format!("{}:{path}", world.dir.at("wrapped"));
    world.env.retain(|(name, _)| name != "PATH");
    world.env.push(("PATH".to_string(), path));
}

/// Holds Git at the calls for which the words `words` of a shell are like `pattern`. Without a release they fail.
pub fn hold_git(world: &mut World, words: &str, pattern: &str) -> Held {
    let held = Held::new(&world.dir, "go");
    let script = format!("case \"{words}\" in {pattern}) {};; esac", held.lines());
    before_git(world, &script);
    held
}

/// What a Git before 2.54 does: it knows `git hook run` and no `git hook list`.
const OLD: &str = "case \"$*\" in *'hook list'*) echo 'usage: git hook run' >&2; exit 129;; esac";

// REQ-INST-001: an older Git gets lines in the hooks that are there, and settings only when it runs them.
#[test]
fn an_older_git_gets_lines() {
    let mut world = World::new();
    before_git(&mut world, OLD);
    world.put(&world.hook("pre-push"), b"#!/bin/sh\n", 0o755);
    let ran = world.run(&["init", "--hooks", "config"]);
    assert_eq!(ran.status, 2);
    assert!(
        ran.err
            .contains("does not run hooks from its configuration"),
        "{}",
        ran.err
    );
    assert!(ran.err.contains("use --hooks files"), "{}", ran.err);
    let out = world.ok(&["init", "--no-agents"]);
    assert_eq!(lines(&out, "added to"), [world.hook("pre-push")]);
    assert_eq!(lines(&out, "created").len(), 3, "{out}");
    world.ok(&["uninstall"]);

    world.git(&["config", "core.hooksPath", "/nowhere"]);
    let ran = world.run(&["init"]);
    assert_eq!(ran.status, 2);
    assert!(ran.err.contains("--shared-hooks"), "{}", ran.err);

    // Whatever another Git says to the question, it has to name the hook.
    before_git(&mut world, "case \"$*\" in *'hook list'*) exit 0;; esac");
    assert_eq!(world.run(&["init", "--hooks", "config"]).status, 2);

    // Settings of a newer Git that was here before do nothing now, and `doctor` says so.
    before_git(&mut world, "");
    world.ok(&["init"]);
    before_git(&mut world, OLD);
    let doctor = world.run(&["doctor"]);
    assert_eq!(doctor.status, 1);
    let said = "post-commit is in the configuration, and this Git does not run hooks from there";
    assert!(doctor.out.contains(said), "{}", doctor.out);
}

// REQ-INST-001: the question whether Git runs such hooks is one call.
#[test]
fn git_is_asked_once_about_configured_hooks() {
    let mut world = World::new();
    let calls = world.dir.at("calls");
    before_git(&mut world, &format!("echo \"$*\" >>'{calls}'"));
    world.ok(&["init"]);
    let calls = read(&calls);
    assert_eq!(calls.matches("hook list").count(), 1, "{calls}");
    assert!(!calls.contains("config --local"), "nothing is set: {calls}");
}

// REQ-INST-001: when the new way cannot be put in place, the old one stays, and the message says why.
#[test]
fn a_configuration_that_cannot_be_written_changes_nothing() {
    let world = World::new();
    world.ok(&["init"]);
    let before = world.installed();
    let lock = world.dir.at("code/.git/config.lock");
    fs::write(&lock, "").unwrap();
    let ran = world.run(&["init", "--hooks", "config"]);
    assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{}", ran.out);
    let failed = lines(&ran.out, "not possible");
    assert_eq!(failed.len(), 4, "{}", ran.out);
    assert!(
        failed[0].contains("no other program has it locked"),
        "{}",
        failed[0]
    );
    assert_eq!(world.installed(), before);

    fs::remove_file(&lock).unwrap();
    world.ok(&["init", "--hooks", "config"]);
    let before = world.installed();
    fs::write(&lock, "").unwrap();
    assert_eq!(world.run(&["uninstall"]).status, 1);
    assert_eq!(world.installed(), before);
}

// REQ-INST-001, REQ-INST-004: a file that somebody changes after it was read is left as they made it.
#[test]
fn a_file_that_changes_meanwhile_is_left_alone() {
    let mut world = World::new();
    let hook = world.hook("pre-push");
    world.put(&hook, b"#!/bin/sh\n", 0o755);
    before_git(
        &mut world,
        &format!("case \"$*\" in *'hook list'*) echo 'echo new' >>'{hook}';; esac"),
    );
    let ran = world.run(&["init", "--hooks", "files", "--no-agents"]);
    assert_eq!(ran.status, 1);
    let failed = lines(&ran.out, "not possible");
    assert!(
        failed.len() == 1 && failed[0].contains("run 'gitregister init --hooks files' again"),
        "{}",
        ran.out
    );
    assert_eq!(read(&hook), "#!/bin/sh\necho new\n");

    // The same for a file that `uninstall` would delete.
    let own = world.hook("post-commit");
    before_git(
        &mut world,
        &format!("case \"$*\" in *'hook list'*) echo 'echo new' >>'{own}';; esac"),
    );
    let ran = world.run(&["uninstall", "--agents"]);
    assert_eq!(ran.status, 1);
    let failed = lines(&ran.out, "not possible");
    assert!(
        failed.len() == 1 && failed[0].contains("run 'gitregister uninstall --agents' again"),
        "{}",
        ran.out
    );
    assert!(read(&own).ends_with("# <<< gitregister <<<\necho new\n"));
}

// REQ-INST-001: a file system that takes nothing. The superuser can write there, and then there is nothing to see.
#[test]
fn a_directory_that_cannot_be_written_is_said() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new();
    let hooks = world.dir.at("code/.git/hooks");
    let mode = |mode| fs::set_permissions(&hooks, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    let is_root = fs::write(format!("{hooks}/probe"), "").is_ok();
    let ran = world.run(&["init", "--no-agents"]);
    mode(0o700);
    if is_root {
        return;
    }
    assert_eq!(ran.status, 1);
    assert_eq!(lines(&ran.out, "not possible").len(), 4, "{}", ran.out);
    assert!(ran.out.contains("permission denied"), "{}", ran.out);
}

// REQ-INST-002, REQ-INST-003: a directory that cannot be looked into is not one without a file.
#[test]
fn what_cannot_be_looked_at_is_not_taken_for_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new();
    let directory = world.dir.at("home/.claude");
    let path = format!("{directory}/settings.json");
    let mode = |mode| fs::set_permissions(&directory, fs::Permissions::from_mode(mode)).unwrap();
    mode(0);
    if fs::read_dir(&directory).is_ok() {
        // The superuser sees everything.
        return mode(0o700);
    }
    let ran = world.run(&["init"]);
    let doctor = world.run(&["doctor"]);
    mode(0o700);
    assert_eq!(ran.status, 1);
    let failed = lines(&ran.out, "not possible");
    assert!(
        failed.len() == 1 && failed[0].starts_with(&path),
        "{failed:?}"
    );
    assert!(failed[0].contains("permission denied"), "{failed:?}");
    assert!(ran.out.contains("    {\"hooks\""), "{}", ran.out);
    let found = format!("{path} has not all of the hooks, and ");
    expect(
        &doctor,
        "claude-code",
        "warn",
        &found,
        Some("gitregister init"),
    );
}
