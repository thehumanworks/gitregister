//! The place of a test is no part of a repository that the temporary directory lies in.

use std::fs;

use crate::binary::{PROGRAM, shell};
use crate::hook::{call, command, input};
use crate::install::World;
use crate::processes::gits;
use crate::scope::with;
use crate::{git, outer, real, run_on};

// REQ-CAPTURE-008: on 2026-12-23 the tests made a register and hooks in the repository of this project.
#[test]
fn a_repository_around_the_tests_stays_as_it_is() {
    outer::stays_as_it_is("apart::inner");
}

/// Not a test of its own: the body of the second process. Otherwise it does nothing.
#[test]
fn inner() {
    if !outer::is_inner() {
        return;
    }
    let mut found = Vec::new();
    for program in gits() {
        let world = World::with_git(&program);
        let below = world.dir.at("below");
        fs::create_dir(&below).unwrap();
        let bin = program.parent().unwrap().display();
        let path = format!("{bin}:{}", std::env::var("PATH").unwrap());
        let env = [("PATH", path.as_str())];
        // The directory of the test itself is such a place too.
        for place in [below.as_str(), world.dir.path().to_str().unwrap()] {
            let mut see = |what: &str, args: &[&str], is_apart: bool| {
                if !is_apart {
                    let program = program.display();
                    found.push(format!("{what} {args:?} in {place} with {program}"));
                }
            };
            for (args, status) in [
                (&["init"][..], 2),
                (&["show", "HEAD"], 2),
                (&["status"], 2),
                // It has nothing to say to anybody.
                (&["drain"], 0),
            ] {
                let mut built = world.command(PROGRAM, args);
                let built = built.current_dir(place).output().unwrap();
                see("built", args, built.status.code() == Some(status));
                let ran = command(PROGRAM, place, args, &env).output().unwrap();
                see("hook", args, ran.status.code() == Some(status));
                let script = format!("\"$1\" {}", args.join(" "));
                let ran = shell(&script, place, &path);
                see("shell", args, ran.status.code() == Some(status));
                let ran = run_on(args, real(place));
                see("real", args, i32::from(ran.status) == status);
                let ran = run_on(args, with(place, &env));
                see("with", args, i32::from(ran.status) == status);
            }
            // What these find is seen in the repository outside.
            call(place, &["post-commit"], &env, b"");
            call(place, &["pre-push", "origin", "x"], &env, b"");
            let stop = input("claude-code-stop.json", place);
            call("/", &["agent", "claude-code"], &env, &stop);

            let set = ["config", "register.inner", "x"];
            let ran = world.command("git", &set).current_dir(place).output();
            see("built", &set, !ran.unwrap().status.success());
            let ran = std::panic::catch_unwind(|| git(place, &set));
            see("git", &set, ran.is_err());
        }
    }
    assert!(found.is_empty(), "found a repository: {found:#?}");
}
