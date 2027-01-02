//! The text as a hook of real Git, in each of the three ways, and what Git does with hooks of its configuration.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Output;

use register_core::install::Program;
use register_core::install::git::{Hook, Way};

use crate::support::TempDir;
use crate::{Given, Record, bare, output, path_with, program_at, with_lines, write_script};

/// A repository with a bare one beside it, and records of what our program and somebody's hooks were given.
struct World {
    dir: TempDir,
    ours: Record,
    /// By the order of `Hook::ALL`.
    theirs: [Record; 4],
    path: OsString,
    /// What is tested, for the message when Git does not end.
    case: String,
}

impl World {
    fn new(case: &str) -> World {
        let dir = TempDir::new();
        let ours = Record::new(&dir, "ours");
        let theirs = Hook::ALL.map(|hook| Record::new(&dir, hook.name()));
        fs::create_dir(dir.path().join("tmp")).unwrap();
        let world = World {
            dir,
            ours,
            theirs,
            path: path_with(None),
            case: case.to_string(),
        };
        fs::create_dir(world.dir.path().join("code")).unwrap();
        world.git(&["init", "-q", "--initial-branch=main", "--template="]);
        world.git(&["init", "-q", "--bare", "../bare"]);
        world.git(&["commit", "-q", "--allow-empty", "-m", "first"]);
        world
    }

    fn try_git(&self, arguments: &[&str]) -> Output {
        let mut command = bare("git", &self.path, &self.dir.path().join("tmp"));
        command
            .current_dir(self.dir.path().join("code"))
            .args(arguments);
        for (name, value) in [
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_AUTHOR_NAME", "A U Thor"),
            ("GIT_AUTHOR_EMAIL", "author@example.com"),
            ("GIT_COMMITTER_NAME", "C O Mitter"),
            ("GIT_COMMITTER_EMAIL", "committer@example.com"),
        ] {
            command.env(name, value);
        }
        let what = format!("git {arguments:?}, {}", self.case);
        output(&mut command, b"", &what)
    }

    /// Runs Git, which has to succeed and to say nothing on its standard error, and gives what it prints.
    fn git(&self, arguments: &[&str]) -> String {
        let output = self.try_git(arguments);
        let is_silent = output.status.success() && output.stderr.is_empty();
        assert!(is_silent, "{arguments:?}: {output:?}");
        String::from_utf8(output.stdout)
            .unwrap()
            .trim_end()
            .to_string()
    }

    /// Runs Git, which one of the hooks has to stop.
    fn git_fails(&self, arguments: &[&str]) {
        let output = self.try_git(arguments);
        assert!(!output.status.success(), "{arguments:?}: {output:?}");
    }

    fn hook_file(&self, hook: Hook) -> std::path::PathBuf {
        self.dir.path().join("code/.git/hooks").join(hook.name())
    }

    /// Puts a hook of somebody at each name, which records and ends with `status`.
    fn write_their_hooks(&self, status: u8) {
        for (hook, record) in Hook::ALL.into_iter().zip(&self.theirs) {
            let script = format!("#!/bin/sh\nset -eu\n{}exit {status}\n", record.lines(true));
            write_script(&self.hook_file(hook), script.as_bytes());
        }
    }

    fn install(&self, way: Way, program: &Program) {
        for hook in Hook::ALL {
            let path = self.hook_file(hook);
            match way {
                Way::Configuration => {
                    for (key, value) in hook.configuration(program) {
                        self.git(&["config", "--local", &key, &value]);
                        assert_eq!(self.git(&["config", "--local", "--get", &key]), value);
                    }
                }
                Way::OwnFiles => write_script(&path, &with_lines(None, hook, program)),
                Way::Lines => {
                    let file = fs::read(&path).unwrap();
                    write_script(&path, &with_lines(Some(&file), hook, program));
                }
            }
        }
    }

    /// The program at a path that a shell would take apart.
    fn program(&self) -> Program {
        let file = self.dir.path().join("it's $HOME \"x\"/gitregister");
        write_script(&file, self.ours.program(true).as_bytes());
        program_at(&file)
    }

    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    fn take_theirs(&self) -> [Vec<Given>; 4] {
        self.theirs.each_ref().map(Record::take)
    }

    /// Commits, amends and pushes, and gives what each hook has to be given: its arguments and input.
    fn work(&self) -> Vec<(Hook, Vec<&'static str>, String)> {
        let message = ".git/COMMIT_EDITMSG";
        self.git(&["commit", "-q", "--allow-empty", "-m", "second"]);
        let second = self.head();
        self.git(&["commit", "-q", "--allow-empty", "--amend", "-m", "amended"]);
        let amended = self.head();
        self.git(&["push", "-q", "../bare", "main"]);
        let zeros = "0".repeat(40);
        vec![
            (
                Hook::PrepareCommitMsg,
                vec![message, "message"],
                String::new(),
            ),
            (Hook::PostCommit, vec![], String::new()),
            (
                Hook::PrepareCommitMsg,
                vec![message, "message"],
                String::new(),
            ),
            (Hook::PostCommit, vec![], String::new()),
            (
                Hook::PostRewrite,
                vec!["amend"],
                format!("{second} {amended}\n"),
            ),
            (
                Hook::PrePush,
                vec!["../bare", "../bare"],
                format!("refs/heads/main {amended} refs/heads/main {zeros}\n"),
            ),
        ]
    }

    /// Checks that our program and, if there are any, the hooks of somebody were given what they should be.
    fn check(&self, way: Way, expected: &[(Hook, Vec<&'static str>, String)], is_ours_there: bool) {
        let lines = |arguments: &[&str]| {
            arguments
                .iter()
                .map(|one| format!("{one}\n"))
                .collect::<String>()
        };
        let ours = expected.iter().map(|(hook, arguments, input)| Given {
            arguments: format!("hook\n{}\n{}", hook.name(), lines(arguments)),
            input: match hook {
                Hook::PostRewrite | Hook::PrePush => input.clone().into_bytes(),
                _ => Vec::new(),
            },
        });
        let ours: Vec<Given> = ours.filter(|_| is_ours_there).collect();
        assert_eq!(self.ours.take(), ours, "{way:?}");
        for (hook, runs) in Hook::ALL.into_iter().zip(self.take_theirs()) {
            let mine = expected.iter().filter(|(of, _, _)| *of == hook);
            let mine = mine.map(|(_, arguments, input)| Given {
                arguments: lines(arguments),
                input: input.clone().into_bytes(),
            });
            let mine: Vec<Given> = mine.filter(|_| way != Way::OwnFiles).collect();
            assert_eq!(runs, mine, "{way:?} {hook:?}");
        }
        assert_eq!(
            fs::read_dir(self.dir.path().join("tmp")).unwrap().count(),
            0
        );
    }
}

const WAYS: [Way; 3] = [Way::OwnFiles, Way::Configuration, Way::Lines];

// REQ-INST-001
#[test]
fn each_way_runs_the_program_and_the_hook_that_is_there() {
    for way in WAYS {
        let world = World::new(&format!("{way:?}"));
        if way != Way::OwnFiles {
            world.write_their_hooks(0);
        }
        world.install(way, &world.program());
        let expected = world.work();
        world.check(way, &expected, true);
    }
}

// REQ-INST-001
#[test]
fn a_rebase_gives_every_pair_to_the_program_and_to_the_hook_that_is_there() {
    for way in WAYS {
        let world = World::new(&format!("{way:?}"));
        let mut old = Vec::new();
        for text in ["base", "a", "b", "c"] {
            fs::write(world.dir.path().join("code").join(text), text).unwrap();
            world.git(&["add", text]);
            world.git(&["commit", "-q", "-m", text]);
            old.push(world.head());
        }
        if way != Way::OwnFiles {
            world.write_their_hooks(0);
        }
        world.install(way, &world.program());
        // The three commits after `base` go to its parent.
        world.git(&["rebase", "-q", "--onto", "HEAD~4", "HEAD~3"]);
        let new = world.git(&["rev-list", "--reverse", "HEAD~3..HEAD"]);
        let pairs = old.iter().skip(1).zip(new.lines());
        let input: String = pairs.map(|(old, new)| format!("{old} {new}\n")).collect();
        assert_eq!(input.lines().count(), 3);
        // The rebase runs other hooks too, for each commit.
        let mut ours = world.ours.take();
        ours.retain(|run| run.arguments.starts_with("hook\npost-rewrite\n"));
        let given = |arguments: &str| Given {
            arguments: arguments.to_string(),
            input: input.clone().into_bytes(),
        };
        assert_eq!(ours, [given("hook\npost-rewrite\nrebase\n")], "{way:?}");
        if way != Way::OwnFiles {
            let [_, _, theirs, _] = world.take_theirs();
            assert_eq!(theirs, [given("rebase\n")], "{way:?}");
        }
    }
}

// REQ-INST-001: the binary is gone from its path and from `PATH`.
#[test]
fn without_the_program_every_operation_succeeds_in_silence() {
    for way in WAYS {
        let world = World::new(&format!("with no program, {way:?}"));
        if way != Way::OwnFiles {
            world.write_their_hooks(0);
        }
        world.install(way, &program_at(Path::new("/nowhere/gitregister")));
        let expected = world.work();
        world.check(way, &expected, false);
    }
}

// REQ-INST-001
#[test]
fn the_status_of_the_hook_that_is_there_still_decides() {
    for way in [Way::Configuration, Way::Lines] {
        let world = World::new(&format!("{way:?}"));
        world.write_their_hooks(1);
        world.install(way, &world.program());
        let first = world.head();
        world.git_fails(&["commit", "-q", "--allow-empty", "-m", "stopped"]);
        assert_eq!(world.head(), first);
        world.git_fails(&["push", "-q", "../bare", "main"]);
        assert_eq!(world.git(&["ls-remote", "../bare"]), "");
        let runs = world.ours.take();
        let names: Vec<&str> = runs
            .iter()
            .filter_map(|run| run.arguments.lines().nth(1))
            .collect();
        assert_eq!(names, ["prepare-commit-msg", "pre-push"], "{way:?}");
    }
}

// REQ-INST-001: the program does not read what Git writes for `pre-push`, here more than a pipe holds. A dry run gives the
// hook all of it and lets it decide, and Git does not write a thousand files.
#[test]
fn a_push_of_many_refs_goes_through() {
    for way in WAYS {
        let world = World::new(&format!("{way:?}"));
        if way == Way::Lines {
            world.write_their_hooks(0);
        }
        world.install(way, &world.program());
        let head = world.head();
        let refs: String = (0..1000)
            .map(|number| format!("{head} refs/tags/t{number}\n"))
            .collect();
        fs::write(world.dir.path().join("code/.git/packed-refs"), refs).unwrap();
        world.git(&["push", "-q", "--dry-run", "../bare", "--tags"]);
        assert_eq!(world.ours.take().len(), 1, "{way:?}");
        if way == Way::Lines {
            let [_, _, _, theirs] = world.take_theirs();
            assert!(theirs[0].input.len() > 100_000);
        }
    }
}

// REQ-INST-001: what ARCHITECTURE section 5.9 and DECISIONS D34 say about Git and hooks of the configuration.
#[test]
fn git_runs_a_configured_hook_first_with_its_own_input_and_stops_when_it_is_missing() {
    let world = World::new("a hook of the configuration");
    let order = world.dir.path().join("order");
    let order = order.to_str().unwrap();
    let hook = world.hook_file(Hook::PrePush);
    write_script(
        &hook,
        format!("#!/bin/sh\necho file \"$@\" >>{order}\ncat >>{order}\n").as_bytes(),
    );
    let command = format!("f() {{ echo configured \"$@\" >>{order}; cat >>{order}; }}; f");
    world.git(&["config", "hook.probe.command", &command]);
    world.git(&["config", "hook.probe.event", "pre-push"]);
    let listed = world.git(&["hook", "list", "pre-push"]);
    assert_eq!(listed.lines().next(), Some("probe"));
    world.git(&["push", "-q", "../bare", "main"]);
    let line = format!(
        "refs/heads/main {} refs/heads/main {}",
        world.head(),
        "0".repeat(40)
    );
    let expected = format!("configured ../bare ../bare\n{line}\nfile ../bare ../bare\n{line}\n");
    assert_eq!(fs::read_to_string(order).unwrap(), expected);

    // A program that is missing stops the commit, which is why our text never fails.
    let first = world.head();
    world.git(&["config", "hook.probe.command", "/nowhere/gitregister hook"]);
    world.git(&["config", "hook.probe.event", "prepare-commit-msg"]);
    world.git_fails(&["commit", "-q", "--allow-empty", "-m", "stopped"]);
    assert_eq!(world.head(), first);
    // So does an event without a command, which is why the command is set first.
    world.git(&["config", "--unset", "hook.probe.command"]);
    world.git_fails(&["commit", "-q", "--allow-empty", "-m", "stopped"]);
    // A command without an event does nothing.
    world.git(&["config", "--remove-section", "hook.probe"]);
    world.git(&["config", "hook.probe.command", "false"]);
    world.git(&["commit", "-q", "--allow-empty", "-m", "goes on"]);
}
