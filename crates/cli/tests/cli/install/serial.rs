//! Two programs that change the hooks at the same time (DECISIONS D44).

use std::fs;
use std::process::Child;
use std::time::{Duration, Instant};

use super::machine::hold_git;
use super::passed_by::machine;
use super::{HOOKS, World};
use crate::disturbed::Disturbed;
use crate::{Fixture, Ran, TEN_SECONDS, git, in_the_end, real, run_on, write};

/// Whether a program ends within a while in which it does when nothing holds it up.
fn ends(child: &mut Child) -> bool {
    (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(20));
        child.try_wait().unwrap().is_some()
    })
}

/// For each hook, whether the configuration has its command and its event.
fn keys(world: &World) -> [[bool; 2]; 4] {
    keys_of(&world.code())
}

fn keys_of(code: &str) -> [[bool; 2]; 4] {
    let settings = git(code, &["config", "--local", "--list", "--name-only"]);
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
    let event = "*'hook.gitregister-post-commit.event post-commit'*";
    let held = hold_git(&mut world, "$*", event);
    let init = world.start(&["init", "--hooks", "config", "--no-agents"]);
    held.wait("the command is written");
    let mut uninstall = world.start(&["uninstall"]);
    let was_early = ends(&mut uninstall.running);
    held.release();
    let (init, uninstall) = (init.end(), uninstall.end());
    for [command, event] in keys(&world) {
        assert_eq!(
            command, event,
            "both keys are there or neither: {uninstall:?}"
        );
    }
    world.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
    assert!(!was_early, "it waited");
    assert_eq!(init.status, 0, "{init:?}");
    assert_eq!(uninstall.status, 0, "{uninstall:?}");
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
                let mut second = world.start(second);
                assert!(!ends(&mut second.running), "it waits");
                assert_eq!(world.files(), before);
                drop(queue);
                let ran = second.end();
                assert_eq!(ran.status, 0, "{ran:?}");
                assert_ne!(world.files(), before);
            });
        }
    });
}

// REQ-INST-001, REQ-INST-004: somebody who never lets go of the lock is no reason to change hooks without it.
#[test]
fn a_lock_that_cannot_be_had_ends_the_command() {
    let fixture = Fixture::with_store("sha1");
    // As `init` leaves it, which notes its time before it waits.
    let since = format!("{}/state/since", fixture.register());
    write(&since, br#"{"at":1790000000,"t":"since","v":1}"#);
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
        // The other tests run a command again to which this happened on a busy machine.
        let done = Ran {
            status: 0,
            out: "done".to_string(),
            err: String::new(),
        };
        let since = Instant::now() - TEN_SECONDS;
        assert_eq!(in_the_end(since, ran, || done.clone()), done);
    }
    assert_eq!(fixture.everything(), fixture.and_the_sign(&before));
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
    // `uninstall` is stopped at its first look at the settings, which is after it looked for the register.
    let held = hold_git(&mut world, "$GATE $*", "'held '*get-regexp*");
    world.env.push(("GATE".to_string(), "held".to_string()));
    let mut uninstall = world.start(&["uninstall"]);
    world.env.pop();
    held.wait("uninstall looks");
    world.ok(&["init", "--hooks", "config", "--no-agents"]);
    let queue = world.hold_queue();
    held.release();
    let before = keys(&world);
    assert!(!ends(&mut uninstall.running), "it waits for the lock");
    assert_eq!(keys(&world), before);
    drop(queue);
    assert_eq!(uninstall.end().status, 0);
    assert_eq!(keys(&world), [[false; 2]; 4]);
}

// REQ-INST-004: whoever has the lock of a register whose store is gone is waited for too.
#[test]
fn a_register_without_a_store_has_a_lock_too() {
    let world = World::new();
    world.ok(&["init", "--hooks", "config", "--no-agents"]);
    fs::remove_dir_all(format!("{}/store.git", world.register())).unwrap();
    let queue = world.hold_queue();
    let mut uninstall = world.start(&["uninstall"]);
    assert!(!ends(&mut uninstall.running), "it waits for the lock");
    assert_eq!(keys(&world), [[true; 2]; 4]);
    drop(queue);
    assert_eq!(uninstall.end().status, 0);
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
        let mut started = world.start(args);
        assert!(!ends(&mut started.running), "it waits for the lock");
        fs::rename(world.register(), world.dir.at("away")).unwrap();
        let ran = started.end();
        drop(queue);
        assert_eq!(ran.status, status, "{ran:?}");
        assert!(!fs::exists(world.register()).unwrap());
        assert_eq!(keys(&world), [[status != 0; 2]; 4]);
        assert_eq!(ran.err.contains("deleted the register"), status != 0);
    }
}

// REQ-INST-001, REQ-CAPTURE-008: where no lock keeps an `uninstall` away, it can come between any two steps of `init`, and
// `init` reads the section of a hook back after it has set it. No event is left without its command, at which Git would
// refuse every commit. Whoever knows of no lock can come where there are some.
// model: Store.AnEventKeyIsNotLeftAlone
#[test]
fn no_step_of_init_leaves_an_event_alone_beside_an_uninstall() {
    for without_locks in [true, false] {
        // What `init` does when nobody comes, and one more.
        let (mut at, mut last, mut set_again) = (1, 1, 0);
        while at <= last {
            let fixture = Fixture::new("sha1");
            git(&fixture.code, &["config", "core.hooksPath", "/nowhere"]);
            let mut machine = machine(&fixture);
            machine.without_locks = without_locks;
            let code = fixture.code.clone();
            machine.before_call = Some((
                at,
                Box::new(move || {
                    if without_locks {
                        assert_eq!(run_on(&["uninstall"], real(&code)).status, 0);
                        return;
                    }
                    for (name, [command, event]) in HOOKS.iter().zip(keys_of(&code)) {
                        let section = format!("hook.gitregister-{name}");
                        if command || event {
                            git(&code, &["config", "--remove-section", &section]);
                        }
                    }
                }),
            ));
            let ran = run_on(&["init", "--hooks", "config", "--no-agents"], &mut machine);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{at}: {ran:?}");
            last = last.max(machine.calls);
            let is_command =
                |call: &&String| call.contains("--local hook.") && call.contains(".command ");
            let commands = machine.git.iter().filter(is_command).count();
            set_again += commands - HOOKS.len();
            for [command, event] in keys_of(&fixture.code) {
                assert!(command || !event, "{at} of {last}: an event is alone");
            }
            git(&fixture.code, &["commit", "-q", "--allow-empty", "-m", "x"]);
            at += 1;
        }
        // Once for each hook, when somebody came between its two keys.
        assert_eq!(set_again, HOOKS.len());
    }
}
