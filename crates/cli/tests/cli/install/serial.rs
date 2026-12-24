//! Two programs that change the hooks at the same time (DECISIONS D44).

use std::fs;
use std::process::{Child, Stdio};
use std::time::Duration;

use super::drained::wait_until;
use super::machine::before_git;
use super::{HOOKS, World};
use crate::disturbed::Disturbed;
use crate::{Fixture, git, run_on};

/// Starts the program and does not wait for it.
fn start(world: &World, args: &[&str]) -> Child {
    let mut command = world.command(&world.program(), args);
    let command = command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command.spawn().unwrap()
}

/// Whether a program ends within a while in which it does when nothing holds it up.
fn ends(child: &mut Child) -> bool {
    (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(20));
        child.try_wait().unwrap().is_some()
    })
}

/// For each hook, whether the configuration has its command and its event.
fn keys(world: &World) -> [[bool; 2]; 4] {
    let settings = git(
        world.code(),
        &["config", "--local", "--list", "--name-only"],
    );
    HOOKS.map(|name| {
        ["command", "event"].map(|key| {
            let key = format!("hook.gitregister-{name}.{key}");
            settings.lines().any(|line| line == key)
        })
    })
}

// REQ-INST-001, REQ-INST-004, REQ-CAPTURE-008: `init` has written the command of a hook and not its event when `uninstall`
// comes. An event that is left without its command would stop every commit from then on.
#[test]
fn uninstall_between_the_two_keys_of_a_hook_waits_for_init() {
    let mut world = World::new();
    // With a register and no hooks, as after an earlier `uninstall`.
    world.ok(&["init", "--no-agents"]);
    world.ok(&["uninstall"]);
    let (started, go) = (world.dir.at("started"), world.dir.at("go"));
    before_git(
        &mut world,
        &format!(
            "case \"$*\" in *'hook.gitregister-post-commit.event post-commit'*) : >'{started}'; while [ ! -e '{go}' ]; do sleep 0.05; done;; esac"
        ),
    );
    let init = start(&world, &["init", "--hooks", "config", "--no-agents"]);
    wait_until("the command is written", || fs::exists(&started).unwrap());
    let mut uninstall = start(&world, &["uninstall"]);
    let was_early = ends(&mut uninstall);
    fs::write(&go, "").unwrap();
    let init = init.wait_with_output().unwrap();
    let uninstall = uninstall.wait_with_output().unwrap();
    for [command, event] in keys(&world) {
        assert_eq!(
            command, event,
            "both keys are there or neither: {uninstall:?}"
        );
    }
    world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
    assert!(!was_early, "it waited");
    assert!(init.status.success(), "{init:?}");
    assert!(uninstall.status.success(), "{uninstall:?}");
    assert_eq!(keys(&world), [[false; 2]; 4], "the last one decides");
}

// REQ-INST-001, REQ-INST-004: each way of installing, and removing, waits while somebody has the lock, and changes nothing
// before. A plan changes nothing and needs none.
#[test]
fn hooks_are_changed_only_under_the_lock() {
    let cases: [(&[&str], &[&str]); 5] = [
        (
            &["init", "--hooks", "config"],
            &["init", "--hooks", "files"],
        ),
        (
            &["init", "--hooks", "files"],
            &["init", "--hooks", "config"],
        ),
        (&["init", "--hooks", "config"], &["uninstall"]),
        (&["init"], &["uninstall"]),
        (&["init"], &["uninstall", "--agents"]),
    ];
    std::thread::scope(|scope| {
        for (first, second) in cases {
            scope.spawn(move || {
                let world = World::new();
                world.put(&world.hook("pre-push"), b"#!/bin/sh\n", 0o755);
                world.ok(first);
                let before = world.files();
                let queue = world.hold_queue();
                if second[0] == "init" {
                    world.ok(&[second, &["--dry-run"]].concat());
                }
                let mut running = start(&world, second);
                assert!(!ends(&mut running), "{second:?} waits");
                assert_eq!(world.files(), before);
                drop(queue);
                let output = running.wait_with_output().unwrap();
                assert!(output.status.success(), "{output:?}");
                assert_ne!(world.files(), before);
            });
        }
    });
}

// REQ-INST-001, REQ-INST-004: somebody who never lets go of the lock is no reason to change hooks without it.
#[test]
fn a_lock_that_cannot_be_had_ends_the_command() {
    let fixture = Fixture::with_store("sha1");
    let before = fixture.everything();
    for args in [&["init", "--no-agents"][..], &["uninstall"]] {
        let mut machine = Disturbed::new(&fixture.code);
        machine.busy = 10_000;
        let ran = run_on(args, &mut machine);
        assert_eq!(ran.status, 2, "{}", ran.out);
        assert!(
            ran.err.contains("another gitregister command is running"),
            "{}",
            ran.err
        );
        assert!(machine.pauses > 100);
    }
    assert_eq!(fixture.everything(), before);
}

// REQ-INST-004: without a register there is nobody to wait for, and nothing is created to wait with.
#[test]
fn uninstall_creates_nothing_for_a_lock() {
    let world = World::new();
    world.ok(&["init", "--hooks", "config"]);
    fs::remove_dir_all(world.register()).unwrap();
    world.ok(&["uninstall"]);
    assert!(!fs::exists(world.register()).unwrap());
    assert_eq!(keys(&world), [[false; 2]; 4]);
}

// REQ-INST-001, REQ-INST-004: `init` creates the register and starts on the hooks after `uninstall` found none. It is
// waited for all the same.
#[test]
fn a_register_that_appears_meanwhile_is_waited_for() {
    let mut world = World::new();
    let (started, go) = (world.dir.at("started"), world.dir.at("go"));
    // `uninstall` is stopped at its first look at the settings, which is after it looked for the register.
    before_git(
        &mut world,
        &format!(
            "case \"$GATE $*\" in 'held '*get-regexp*) : >'{started}'; while [ ! -e '{go}' ]; do sleep 0.05; done;; esac"
        ),
    );
    let mut command = world.command(&world.program(), &["uninstall"]);
    let mut uninstall = command
        .env("GATE", "held")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    wait_until("uninstall looks", || fs::exists(&started).unwrap());
    world.ok(&["init", "--hooks", "config", "--no-agents"]);
    let queue = world.hold_queue();
    fs::write(&go, "").unwrap();
    let before = keys(&world);
    assert!(!ends(&mut uninstall), "it waits for the lock");
    assert_eq!(keys(&world), before);
    drop(queue);
    assert!(uninstall.wait().unwrap().success());
    assert_eq!(keys(&world), [[false; 2]; 4]);
}

// REQ-INST-004: whoever has the lock of a register whose store is gone is waited for too.
#[test]
fn a_register_without_a_store_has_a_lock_too() {
    let world = World::new();
    world.ok(&["init", "--hooks", "config", "--no-agents"]);
    fs::remove_dir_all(format!("{}/store.git", world.register())).unwrap();
    let queue = world.hold_queue();
    let mut uninstall = start(&world, &["uninstall"]);
    assert!(!ends(&mut uninstall), "it waits for the lock");
    assert_eq!(keys(&world), [[true; 2]; 4]);
    drop(queue);
    assert!(uninstall.wait().unwrap().success());
    assert_eq!(keys(&world), [[false; 2]; 4]);
}

// REQ-INST-001, REQ-INST-004: somebody deletes the register while a command waits for its lock. `uninstall` goes on, `init`
// says it, and neither makes the directory again.
#[test]
fn a_register_that_is_deleted_meanwhile_stays_away() {
    for (args, status) in [
        (&["uninstall"][..], 0),
        (&["init", "--hooks", "files", "--no-agents"], 2),
    ] {
        let world = World::new();
        world.ok(&["init", "--hooks", "config", "--no-agents"]);
        let queue = world.hold_queue();
        let mut running = start(&world, args);
        assert!(!ends(&mut running), "it waits for the lock");
        fs::rename(world.register(), world.dir.at("away")).unwrap();
        let output = running.wait_with_output().unwrap();
        drop(queue);
        assert_eq!(output.status.code(), Some(status), "{output:?}");
        assert!(!fs::exists(world.register()).unwrap());
        assert_eq!(keys(&world), [[status != 0; 2]; 4]);
        let said = String::from_utf8(output.stderr).unwrap();
        assert_eq!(said.contains("deleted the register"), status != 0, "{said}");
    }
}
