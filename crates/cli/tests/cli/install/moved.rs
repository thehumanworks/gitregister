//! The move of the Git hooks from files to the configuration: as after `uninstall`, Git passes the files by for a while before
//! they are deleted, because a commit of this moment can have found them already (ARCHITECTURE section 5.9).

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

use register_core::json::Json;

use super::drained::wait_until;
use super::passed_by::{
    Found, add_line, found, hooks, init, machine, passed_by, run_and_in_each, set_mode, with_hooks,
};
use super::{HOOKS, World, lines};
use crate::disturbed::{Disturbed, Fault};
use crate::doctor::expect;
use crate::drain::CLAUDE_ID;
use crate::running::Running;
use crate::{Fixture, git, run_on};

/// Moves the hooks from files to the configuration.
const MOVE: [&str; 4] = ["init", "--no-agents", "--hooks", "config"];

/// The files in the first pause of a move: only the hooks that can stop Git have lost their bits.
fn passed_by_first(files: &[Found; 4]) -> [Found; 4] {
    let mut after = passed_by(files);
    for at in [1, 2] {
        after[at] = files[at].clone();
    }
    after
}

/// Whether each hook is in the configuration.
fn configured(code: &str) -> [bool; 4] {
    HOOKS.map(|name| {
        let key = |key| format!("hook.gitregister-{name}.{key}");
        let settings = git(code, &["config", "--list", "--local", "--name-only"]);
        [key("command"), key("event")]
            .iter()
            .all(|key| settings.lines().any(|line| line == key))
    })
}

// REQ-INST-001, REQ-CAPTURE-008: a move to the configuration is as careful as `uninstall`: the files are there and whole
// in the last wait, and by then all four hooks are in the configuration. In the wait before, those of the hooks whose event
// would be lost still run.
#[test]
fn a_move_to_the_configuration_leaves_the_files_for_a_while() {
    let fixture = with_hooks(&[]);
    let directory = format!("{}/.git/hooks", fixture.code);
    let before = hooks(&directory);
    let (place, code) = (directory.clone(), fixture.code.clone());
    let ran = run_and_in_each(&mut machine(&fixture), &MOVE, 2, move |pause| {
        let expected = match pause {
            1 => passed_by_first(&before),
            _ => passed_by(&before),
        };
        assert_eq!(hooks(&place), expected);
        assert_eq!(configured(&code), [true; 4]);
    });
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    assert_eq!(hooks(&directory), [const { None }; 4]);
    // Each hook has its two steps one after the other.
    let steps = ran
        .out
        .lines()
        .filter_map(|line| line.split_whitespace().next());
    let steps: Vec<&str> = steps
        .filter(|word| ["added", "deleted"].contains(word))
        .collect();
    assert_eq!(steps, ["added", "deleted"].repeat(4), "{}", ran.out);

    // The same out of a directory that `core.hooksPath` names, with the permission for it.
    let fixture = Fixture::new("sha1");
    let shared = fixture.dir.at("shared");
    git(&fixture.code, &["config", "core.hooksPath", &shared]);
    init(&fixture, &["--hooks", "files", "--shared-hooks"]);
    let before = hooks(&shared);
    let mut without = machine(&fixture);
    let ran = run_on(&MOVE, &mut without);
    assert_eq!((ran.status, without.pauses), (0, 0), "{ran:?}");
    assert_eq!(hooks(&shared), before);
    let place = shared.clone();
    let arguments = [&MOVE[..], &["--shared-hooks"]].concat();
    let ran = run_and_in_each(&mut machine(&fixture), &arguments, 2, move |pause| {
        let expected = match pause {
            1 => passed_by_first(&before),
            _ => passed_by(&before),
        };
        assert_eq!(hooks(&place), expected);
    });
    assert_eq!(ran.status, 0, "{ran:?}");
    assert_eq!(hooks(&shared), [const { None }; 4]);

    // One that changes in the last wait stays, and the message has every option that the same hooks need.
    init(&fixture, &["--hooks", "files", "--shared-hooks"]);
    let place = format!("{shared}/pre-push");
    let ran = run_and_in_each(&mut machine(&fixture), &arguments, 2, move |pause| {
        if pause == 2 {
            add_line(&place);
        }
    });
    let said = "run 'gitregister init --hooks config --shared-hooks' again; init took";
    assert!(ran.status == 1 && ran.out.contains(said), "{ran:?}");
}

// REQ-INST-001, REQ-CAPTURE-008: the wait before the bits go is only for files that a Git can still start then and that go.
#[test]
fn a_move_waits_twice_only_when_that_helps() {
    // After an interrupted move no Git starts them any more.
    let fixture = with_hooks(&[]);
    let directory = format!("{}/.git/hooks", fixture.code);
    for name in HOOKS {
        set_mode(&format!("{directory}/{name}"), 0o644);
    }
    let ran = run_and_in_each(&mut machine(&fixture), &MOVE, 1, |_| ());
    assert_eq!(ran.status, 0, "{ran:?}");

    // Lines that stay, because others use the directory, and that run a program that is gone.
    let fixture = Fixture::new("sha1");
    let shared = fixture.dir.at("shared");
    git(&fixture.code, &["config", "core.hooksPath", &shared]);
    init(&fixture, &["--hooks", "files", "--shared-hooks"]);
    let own = crate::real(&fixture.code).own_path().unwrap();
    let files = HOOKS.map(|name| fs::read_to_string(format!("{shared}/{name}")).unwrap());
    init(&fixture, &["--hooks", "config", "--shared-hooks"]);
    for (name, file) in HOOKS.iter().zip(files) {
        // The first line names a shell, which can be the same program here.
        let (first, rest) = file.split_once('\n').unwrap();
        assert!(rest.contains(&own));
        let rest = rest.replace(&own, "/nowhere/gitregister");
        let path = format!("{shared}/{name}");
        fs::write(&path, format!("{first}\n{rest}")).unwrap();
        set_mode(&path, 0o755);
    }
    let before = hooks(&shared);
    let mut without = machine(&fixture);
    without.lacks = Some("gitregister");
    run_on(&MOVE, &mut without);
    assert_eq!((without.pauses, hooks(&shared)), (0, before));
}

// REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-INST-001: a commit began before the move, so its Git does not know that the hook is in
// the configuration. It comes to its `post-commit` a moment after that is written, and its event is noted all the same.
// So it is too when somebody else has a line in every hook, so that no file is deleted.
#[test]
fn a_commit_that_began_before_a_move_is_noted() {
    for (is_theirs_too, pauses) in [(false, 2), (true, 1)] {
        begins_before_a_move(is_theirs_too, pauses);
    }
}

fn begins_before_a_move(is_theirs_too: bool, pauses: usize) {
    let world = World::new();
    for name in HOOKS.iter().filter(|_| is_theirs_too) {
        world.put(&world.hook(name), THEIRS, 0o755);
    }
    world.ok(&["init", "--no-agents", "--hooks", "files"]);
    let (began, may_go) = (world.dir.at("began"), world.dir.at("may-go"));
    // After five minutes it gives up, so it does not stay when the test ended early.
    let script = format!(
        "#!/bin/sh\ntouch '{began}'\nn=0; while ! test -e '{may_go}'; do n=$((n + 1)); [ $n -gt 15000 ] && exit 1; sleep 0.02; done\n"
    );
    world.put(&world.hook("pre-commit"), script.as_bytes(), 0o755);
    let mut commit = world.command("git", &["commit", "-q", "--allow-empty", "-m", "x"]);
    let mut commit = Running::start(&mut commit);
    wait_until("the commit", || fs::exists(&began).unwrap());

    let mut machine = Disturbed::new(world.code());
    machine.installs = true;
    let register = world.register();
    let ran = run_and_in_each(&mut machine, &MOVE, pauses, move |pause| {
        // The move has the lock, so no drain takes the event out of the queue.
        let count = || {
            let events = fs::read_dir(format!("{register}/events"));
            events.into_iter().flatten().count()
        };
        if pause == 1 {
            assert_eq!(count(), 0);
            fs::write(&may_go, "").unwrap();
            assert!(commit.wait().unwrap().success());
        }
        assert_eq!(count(), 1, "the event of the commit");
    });
    assert_eq!(ran.status, 0, "{ran:?}");
    assert_eq!(configured(&world.code()), [true; 4]);
}

/// What another program or a person has in a hook.
const THEIRS: &[u8] = b"#!/bin/sh\necho mine\n";

/// A repository in which somebody has a line in these hooks and `init` its own in all four.
fn with_theirs(names: &[&str]) -> Fixture {
    let fixture = Fixture::new("sha1");
    let directory = format!("{}/.git/hooks", fixture.code);
    fs::create_dir_all(&directory).unwrap();
    for name in names {
        let path = format!("{directory}/{name}");
        fs::write(&path, THEIRS).unwrap();
        set_mode(&path, 0o755);
    }
    init(&fixture, &["--hooks", "files"]);
    fixture
}

// REQ-INST-001, REQ-CAPTURE-008 (ARCHITECTURE section 5.9): a move that only takes lines out of the hooks of a person waits before
// it does, because a Git that began before knows of the hook only by them. It does not wait again, because no file goes and
// none loses its bits.
#[test]
fn a_move_that_only_takes_lines_out_waits_once() {
    let theirs = || Some((THEIRS.to_vec(), true));
    let fixture = with_theirs(&HOOKS);
    let directory = format!("{}/.git/hooks", fixture.code);
    let before = hooks(&directory);
    let (place, code) = (directory.clone(), fixture.code.clone());
    let ran = run_and_in_each(&mut machine(&fixture), &MOVE, 1, move |_| {
        assert_eq!(hooks(&place), before);
        assert_eq!(configured(&code), [true; 4]);
    });
    assert_eq!(ran.status, 0, "{ran:?}");
    assert_eq!(lines(&ran.out, "removed from").len(), 4, "{}", ran.out);
    assert_eq!(hooks(&directory), HOOKS.map(|_| theirs()));
    // Now it changes nothing.
    let mut again = machine(&fixture);
    let ran = run_on(&MOVE, &mut again);
    assert_eq!((ran.status, again.pauses), (0, 0), "{ran:?}");

    // One hook with lines of a person is enough for the first wait, and one file of ours alone for the second.
    let fixture = with_theirs(&HOOKS[1..3]);
    let directory = format!("{}/.git/hooks", fixture.code);
    let before = hooks(&directory);
    let place = directory.clone();
    let ran = run_and_in_each(&mut machine(&fixture), &MOVE, 2, move |_| {
        let mut expected = passed_by(&before);
        for at in [1, 2] {
            expected[at] = before[at].clone();
        }
        assert_eq!(hooks(&place), expected);
    });
    assert_eq!(ran.status, 0, "{ran:?}");
    assert_eq!(hooks(&directory), [None, theirs(), theirs(), None]);

    // The hooks that can stop Git have no wait of the first kind: a commit without a trailer loses no link.
    let fixture = with_theirs(&[HOOKS[0], HOOKS[3]]);
    for name in &HOOKS[1..3] {
        fs::remove_file(format!("{}/.git/hooks/{name}", fixture.code)).unwrap();
    }
    let mut without = machine(&fixture);
    let ran = run_on(&MOVE, &mut without);
    assert_eq!((ran.status, without.pauses), (0, 0), "{ran:?}");
}

// REQ-INST-001: nobody waits for lines that Git does not run, for those that cannot be taken out, or where a call that was added
// by hand stays in the file, because Git finds that one afterwards too.
#[test]
fn a_move_does_not_wait_for_lines_that_do_not_matter() {
    let change = |changed: &dyn Fn(&str, Vec<u8>)| {
        let fixture = with_theirs(&HOOKS);
        for name in HOOKS {
            let path = format!("{}/.git/hooks/{name}", fixture.code);
            changed(&path, fs::read(&path).unwrap());
        }
        let mut machine = machine(&fixture);
        run_on(&MOVE, &mut machine);
        machine.pauses
    };
    assert_eq!(change(&|_, _| ()), 1);
    assert_eq!(change(&|path, _| set_mode(path, 0o644)), 0);
    let add = |path: &str, bytes: Vec<u8>, line: &str| {
        fs::write(path, [bytes, line.into()].concat()).unwrap();
    };
    let by_hand = |path: &str, bytes| {
        let name = path.rsplit('/').next().unwrap();
        add(
            path,
            bytes,
            &format!("gitregister hook {name} </dev/null\n"),
        );
    };
    assert_eq!(change(&by_hand), 0);
    // The second beginning has no end.
    let damaged = |path: &str, bytes: Vec<u8>| {
        let text = String::from_utf8(bytes.clone()).unwrap();
        let first = text.lines().find(|line| line.contains(">>>")).unwrap();
        add(path, bytes, &format!("{first}\n"));
    };
    assert_eq!(change(&damaged), 0);
}

// REQ-INST-001: `init` does not wait when it takes nothing from Git: not when nothing changes, not for a plan, and not when it
// puts its lines into files, also those of a person.
#[test]
fn an_init_that_takes_nothing_away_does_not_wait() {
    let runs = |fixture: &Fixture, arguments: &[&str], expected: &str| {
        let mut without = machine(fixture);
        let ran = run_on(
            &[&["init", "--no-agents"], arguments].concat(),
            &mut without,
        );
        assert_eq!((ran.status, without.pauses), (0, 0), "{ran:?}");
        assert_eq!(lines(&ran.out, expected).len(), 4, "{}", ran.out);
    };
    let (files, config) = (["--hooks", "files"], ["--hooks", "config"]);
    let fixture = Fixture::new("sha1");
    runs(&fixture, &files, "created");
    runs(&fixture, &files, "in place");
    runs(&fixture, &[], "in place");
    let before = crate::everything(&format!("{}/.git", fixture.code));
    runs(
        &fixture,
        &["--hooks", "config", "--dry-run"],
        "would delete",
    );
    assert_eq!(crate::everything(&format!("{}/.git", fixture.code)), before);
    init(&fixture, &config);
    runs(&fixture, &config, "in place");
    runs(&fixture, &files, "created");

    let fixture = Fixture::new("sha1");
    for name in HOOKS {
        let path = format!("{}/.git/hooks/{name}", fixture.code);
        fs::create_dir_all(format!("{}/.git/hooks", fixture.code)).unwrap();
        fs::write(&path, THEIRS).unwrap();
        set_mode(&path, 0o755);
    }
    runs(&fixture, &files, "added to");
    let plan = [&config[..], &["--dry-run"]].concat();
    runs(&fixture, &plan, "would remove from");
}

// REQ-INST-001, REQ-CAPTURE-008: a hook that does not get into the configuration keeps its file as it is, and one whose file
// changes in the wait keeps what the person made of it. The others move.
#[test]
fn a_move_leaves_the_files_that_it_may_not_delete() {
    let fixture = with_hooks(&[]);
    let directory = format!("{}/.git/hooks", fixture.code);
    let before = hooks(&directory);
    let mut without = machine(&fixture);
    without.refuses = Some("hook.gitregister-post-commit.command");
    let place = directory.clone();
    let expected = before.clone();
    let ran = run_and_in_each(&mut without, &MOVE, 2, move |pause| {
        let mut passed = match pause {
            1 => passed_by_first(&expected),
            _ => passed_by(&expected),
        };
        passed[1] = expected[1].clone();
        assert_eq!(hooks(&place), passed);
    });
    assert_eq!(ran.status, 1, "{ran:?}");
    let [_, post_commit, ..] = before;
    assert_eq!(hooks(&directory), [None, post_commit, None, None]);

    let fixture = with_hooks(&[]);
    let path = format!("{}/.git/hooks/pre-push", fixture.code);
    let place = path.clone();
    let ran = run_and_in_each(&mut machine(&fixture), &MOVE, 2, move |pause| {
        if pause == 2 {
            add_line(&place);
        }
    });
    let failed = lines(&ran.out, "not possible");
    assert_eq!((ran.status, failed.len()), (1, 1), "{ran:?}");
    let expected = "run 'gitregister init --hooks config' again; init took its executable bits before, so Git does not run it";
    assert!(
        failed[0].starts_with(&path) && failed[0].ends_with(expected),
        "{ran:?}"
    );
    assert!(found(&path).unwrap().0.ends_with(b"echo mine\n"));
    // What it says is done, and helps.
    let mut again = machine(&fixture);
    let ran = run_on(&["init", "--hooks", "config", "--no-agents"], &mut again);
    assert_eq!((ran.status, again.pauses), (0, 0), "{ran:?}");
    assert_eq!(
        found(&path),
        Some((b"#!/bin/sh\necho mine\n".to_vec(), false))
    );
    assert_eq!(configured(&fixture.code), [true; 4]);
    assert!(
        ran.out
            .contains(&format!("; to have it run:\n    chmod +x '{path}'\n")),
        "{}",
        ran.out
    );
}

// REQ-CAPTURE-008, REQ-INST-001: Git looks for the file of a hook, then runs the one of the configuration, and then starts the
// file. So a hook that can stop Git is never in both, and its file loses the bits first. For the others an event would be lost
// with that, so they are never in neither.
#[test]
fn a_hook_that_can_stop_git_is_never_there_twice() {
    let fixture = with_hooks(&[]);
    let states = Rc::new(RefCell::new(Vec::new()));
    let mut watched = machine(&fixture);
    let (directory, code) = (format!("{}/.git/hooks", fixture.code), fixture.code.clone());
    let seen = Rc::clone(&states);
    watched.before_each = Some(Box::new(move || {
        let files = hooks(&directory).map(|file| matches!(file, Some((_, true))));
        seen.borrow_mut().push((files, configured(&code)));
    }));
    assert_eq!(run_on(&MOVE, &mut watched).status, 0);
    let mut states = states.take();
    states.dedup();
    for (files, settings) in &states {
        let hooks = HOOKS.iter().zip(files).zip(settings);
        for ((name, by_file), by_setting) in hooks {
            match ["prepare-commit-msg", "pre-push"].contains(name) {
                true => assert!(!(*by_file && *by_setting), "{name}"),
                false => assert!(*by_file || *by_setting, "{name}"),
            }
        }
        // At most one of them is in neither, and only for a moment.
        let nowhere = files.iter().zip(settings);
        let nowhere = nowhere.filter(|(file, setting)| !**file && !**setting);
        assert!(nowhere.count() <= 1);
    }
    // Two steps for each hook, one after the other.
    assert_eq!(states.len(), 9, "{states:?}");
}

// REQ-INST-001: a hook that does not get into the configuration has its file as before, whichever of its two keys fails, and
// the others move. Where nothing is left to be deleted nobody waits.
#[test]
fn a_hook_that_cannot_be_moved_gets_its_bits_back() {
    for (index, name) in HOOKS.iter().enumerate() {
        for key in ["command", "event"] {
            let fixture = with_hooks(&[]);
            let directory = format!("{}/.git/hooks", fixture.code);
            let mut expected = hooks(&directory);
            let word: &'static str = format!("--local hook.gitregister-{name}.{key} ").leak();
            let mut machine = machine(&fixture);
            machine.refuses = Some(word);
            let ran = run_and_in_each(&mut machine, &MOVE, 2, |_| ());
            assert_eq!(ran.status, 1, "{ran:?}");
            assert_eq!(lines(&ran.out, "not possible").len(), 1, "{}", ran.out);
            assert_eq!(lines(&ran.out, "deleted").len(), 3, "{}", ran.out);
            for (at, file) in expected.iter_mut().enumerate() {
                if at != index {
                    *file = None;
                }
            }
            assert_eq!(hooks(&directory), expected, "{name} {key}");
        }
    }
    let fixture = with_hooks(&[]);
    let directory = format!("{}/.git/hooks", fixture.code);
    let before = hooks(&directory);
    let mut without = machine(&fixture);
    without.refuses = Some("--local hook.gitregister-");
    let ran = run_on(&MOVE, &mut without);
    assert_eq!((ran.status, without.pauses), (1, 0), "{ran:?}");
    assert_eq!(hooks(&directory), before);

    // The bits cannot be given back, because somebody changed the file at that moment. They hear of it.
    let path = format!("{directory}/prepare-commit-msg");
    let mut without = machine(&fixture);
    without.refuses = Some("--local hook.gitregister-");
    let place = path.clone();
    without.before_refusal = Some(Box::new(move || add_line(&place)));
    let ran = run_on(&MOVE, &mut without);
    let failed = lines(&ran.out, "not possible");
    assert_eq!((ran.status, failed.len()), (1, 5), "{ran:?}");
    let expected = "; init took its executable bits before, so Git does not run it";
    assert!(failed[1].starts_with(&path) && failed[1].ends_with(expected));
}

// REQ-INST-001: the same for the files in a directory that `core.hooksPath` names.
#[test]
fn a_shared_hook_that_cannot_be_moved_gets_its_bits_back() {
    let fixture = Fixture::new("sha1");
    let shared = fixture.dir.at("shared");
    git(&fixture.code, &["config", "core.hooksPath", &shared]);
    init(&fixture, &["--hooks", "files", "--shared-hooks"]);
    let before = hooks(&shared);
    let mut without = machine(&fixture);
    without.refuses = Some("--local hook.gitregister-");
    let arguments = [&MOVE[..], &["--shared-hooks"]].concat();
    let ran = run_on(&arguments, &mut without);
    assert_eq!((ran.status, without.pauses), (1, 0), "{ran:?}");
    assert_eq!(hooks(&shared), before);
}

// REQ-INST-001: when somebody adds a line to a hook that lost its bits, the line stays, and they hear why Git does not run
// it. That holds until the last look at the file, right before it is deleted.
#[test]
fn whoever_adds_a_line_during_a_move_is_told() {
    let fixture = with_hooks(&[]);
    let path = format!("{}/.git/hooks/prepare-commit-msg", fixture.code);
    let states = Rc::new(RefCell::new(Vec::new()));
    let mut watched = machine(&fixture);
    let (seen, place) = (Rc::clone(&states), path);
    watched.before_each = Some(Box::new(move || {
        let is_without = matches!(found(&place), Some((_, false)));
        seen.borrow_mut().push(is_without);
    }));
    assert_eq!(run_on(&MOVE, &mut watched).status, 0);
    let calls = (1..).zip(states.take());
    let calls: Vec<usize> = calls.filter(|(_, is)| *is).map(|(at, _)| at).collect();
    // Nothing can delete a file on the condition that nobody has changed it, so the call that deletes is too late.
    let [first @ .., _deletion] = &calls[..] else {
        panic!("{calls:?}");
    };
    // The first ones are before the hook is in the configuration, and the last ones after the wait.
    let edges = first.iter().take(6).chain(first.iter().rev().take(4));
    assert!(first.len() > 10);
    for at in edges {
        let fixture = with_hooks(&[]);
        let path = format!("{}/.git/hooks/prepare-commit-msg", fixture.code);
        let mut machine = machine(&fixture);
        let place = path.clone();
        machine.before_call = Some((*at, Box::new(move || add_line(&place))));
        let ran = run_on(&MOVE, &mut machine);
        let (bytes, is_run) = found(&path).unwrap();
        assert!(bytes.ends_with(b"echo mine\n") && !is_run, "{at}");
        let failed = lines(&ran.out, "not possible");
        let expected = "; init took its executable bits before, so Git does not run it";
        assert!(
            failed.len() == 1 && failed[0].ends_with(expected),
            "{at}: {}",
            ran.out
        );
    }
}

// REQ-INST-001, REQ-INST-003, REQ-CAPTURE-008: a move that ends after any of its calls. `doctor` says what is not as it is to
// be. A move that is begun again ends in the configuration, and a plain `init` in files, each with nothing left of the other.
#[test]
fn a_move_that_is_interrupted_is_named_and_finished() {
    let (mut in_the_wait, mut nowhere) = (0, Vec::new());
    let mut last = None;
    for at in 1.. {
        let mut is_over = false;
        for is_back in [false, true] {
            let fixture = with_hooks(&[]);
            let directory = format!("{}/.git/hooks", fixture.code);
            let before = hooks(&directory);
            let mut machine = machine(&fixture);
            machine.fault = Some((at, Fault::EndsAfter));
            let ran = run_on(&MOVE, &mut machine);
            if machine.calls < at {
                assert_eq!(ran.status, 0, "{ran:?}");
                is_over = true;
                break;
            }
            drop(machine);
            let after = hooks(&directory);
            let settings = git(&fixture.code, &["config", "--list", "--local"]);
            let state = (
                after
                    .each_ref()
                    .map(|file| file.as_ref().map(|(_, is_run)| *is_run)),
                settings,
            );
            // Most of the calls only look.
            if !is_back && last.as_ref() == Some(&state) {
                break;
            }
            last = Some(state);
            let in_configuration = configured(&fixture.code);
            let doctor = fixture.run(&["doctor"]);
            let is_run = |file: &Found| matches!(file, Some((_, true)));
            let hooks_now = HOOKS.iter().zip(&after).zip(in_configuration);
            let missing = hooks_now.filter(|((_, file), is_set)| !is_run(file) && !is_set);
            let missing: Vec<&str> = missing.map(|((name, _), _)| *name).collect();
            let left = HOOKS.iter().zip(&after);
            let left = left.filter(|(_, file)| matches!(file, Some((_, false))));
            let left: Vec<String> = left
                .map(|(name, _)| format!("{directory}/{name}"))
                .collect();
            if let [name] = missing[..] {
                nowhere.push(name);
                let found =
                    format!("not in effect: {name} is not executable, so Git does not run it");
                expect(
                    &doctor,
                    "git hooks",
                    "fail",
                    &found,
                    Some("gitregister init"),
                );
            } else if !left.is_empty() && !after.iter().any(is_run) {
                in_the_wait += 1;
                let found = format!(
                    "the hooks are in effect in {}/.git/config, and files that a move to there left are not deleted yet: {}; Git prints a hint",
                    fixture.code,
                    left.join(", ")
                );
                let fix = "gitregister init --hooks config";
                expect(&doctor, "git hooks", "warn", &found, Some(fix));
            }
            assert!(missing.len() < 2, "{missing:?}");
            let ran = match is_back {
                true => init(&fixture, &[]),
                false => init(&fixture, &["--hooks", "config"]),
            };
            assert!(!ran.out.contains("not possible"), "{at}: {}", ran.out);
            let doctor = fixture.run(&["doctor"]);
            expect(&doctor, "git hooks", "ok", "all 4 in ", None);
            let gone = [const { None }; 4];
            let expected = match is_back {
                true => (before, [false; 4]),
                false => (gone, [true; 4]),
            };
            assert_eq!((hooks(&directory), configured(&fixture.code)), expected);
            let settings = git(&fixture.code, &["config", "--list", "--local"]);
            assert_eq!(
                settings.contains("hook.gitregister-"),
                !is_back,
                "{settings}"
            );
        }
        if is_over {
            break;
        }
    }
    assert!(in_the_wait > 0);
    nowhere.dedup();
    assert_eq!(nowhere, ["prepare-commit-msg", "pre-push"]);
}

// REQ-INST-003: a file without bits that is not ours alone is the business of its owner, and so is one that nothing replaces.
#[test]
fn doctor_names_only_what_a_move_left() {
    let fixture = with_hooks(&["--hooks", "config"]);
    let path = format!("{}/.git/hooks/post-commit", fixture.code);
    fs::create_dir_all(format!("{}/.git/hooks", fixture.code)).unwrap();
    fs::write(&path, "#!/bin/sh\necho mine\n").unwrap();
    set_mode(&path, 0o644);
    expect(
        &fixture.run(&["doctor"]),
        "git hooks",
        "ok",
        "all 4 in ",
        None,
    );

    // In a directory that others use the command needs the permission for it.
    let fixture = Fixture::new("sha1");
    let shared = fixture.dir.at("shared");
    git(&fixture.code, &["config", "core.hooksPath", &shared]);
    init(&fixture, &["--hooks", "files", "--shared-hooks"]);
    for name in HOOKS {
        set_mode(&format!("{shared}/{name}"), 0o644);
    }
    init(&fixture, &["--hooks", "config"]);
    let doctor = fixture.run(&["doctor"]);
    assert_eq!(doctor.status, 0, "{}", doctor.out);
    let fix = "gitregister init --hooks config --shared-hooks";
    let found = format!("not deleted yet: {shared}/prepare-commit-msg, {shared}/post-commit, ");
    expect(&doctor, "git hooks", "warn", &found, Some(fix));
    init(&fixture, &["--hooks", "config", "--shared-hooks"]);
    expect(
        &fixture.run(&["doctor"]),
        "git hooks",
        "ok",
        "all 4 in ",
        None,
    );
}

// REQ-INST-001, REQ-INST-003: the hooks are in the configuration, and a file with lines of `init` and of somebody else has no
// bits, so Git does not run those of somebody else. `doctor` says so and what helps, and the `init` that it names says how to
// get the file back. A shell takes the command as it is meant, whatever is in the path.
#[test]
fn the_lines_of_somebody_that_git_does_not_run_are_named() {
    let dir = crate::TempDir::new();
    let code = dir.at("it's $(touch gone) here");
    crate::make_repository(&code, "sha1");
    let run = |arguments: &[&str]| {
        let mut machine = Disturbed::new(&code);
        machine.installs = true;
        let ran = run_on(arguments, &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        ran
    };
    let path = format!("{code}/.git/hooks/post-commit");
    let theirs = "#!/bin/sh\necho theirs\n";
    fs::create_dir_all(format!("{code}/.git/hooks")).unwrap();
    fs::write(&path, theirs).unwrap();
    set_mode(&path, 0o755);
    run(&["init", "--no-agents", "--hooks", "files"]);
    let both = fs::read(&path).unwrap();
    run(&MOVE);
    let doctor = |result, found: &str, fix| {
        let doctor = run_on(&["doctor"], crate::real(&code));
        expect(&doctor, "git hooks", result, found, fix);
    };
    doctor("ok", "all 4 in ", None);
    // Lines of another version that Git runs are not what this is about.
    let both = String::from_utf8(both).unwrap();
    let other = both.replace(">>>\n# ", ">>>\n# x");
    assert_ne!(both, other);
    fs::write(&path, other).unwrap();
    set_mode(&path, 0o755);
    doctor("ok", "all 4 in ", None);

    fs::write(&path, both).unwrap();
    set_mode(&path, 0o644);
    let command = format!("chmod +x '{}'", path.replace("it's", "it'\\''s"));
    let found = format!(
        "the hooks are in effect in {code}/.git/config; Git does not run the lines that are not of gitregister in {path}, because the file is not executable"
    );
    let fix = format!("gitregister init --hooks config && {command}");
    doctor("warn", &found, Some(&fix));

    let ran = run(&[&MOVE[..], &["--json"]].concat());
    let json = ran.json();
    let steps = json.get("gitHooks").and_then(|hooks| hooks.get("hooks"));
    let steps = steps.and_then(Json::as_array).unwrap();
    let step = steps.iter().find(|step| step.get("command").is_some());
    let of = |key| step.unwrap().get(key).and_then(Json::as_str);
    assert_eq!(of("path"), Some(path.as_str()));
    assert_eq!((of("result"), of("byHand")), (Some("removed"), None));
    assert!(of("reason").unwrap().starts_with("it stays because"));
    assert_eq!(of("command"), Some(command.as_str()));
    assert_eq!(found_at(&path), (theirs.to_string(), false));

    let shell = std::process::Command::new("/bin/sh")
        .envs([crate::support::ceiling()])
        .args(["-c", &command])
        .current_dir(dir.path())
        .status();
    assert!(shell.unwrap().success());
    assert_eq!(found_at(&path), (theirs.to_string(), true));
    assert!(!fs::exists(dir.at("gone")).unwrap());
    doctor("ok", "all 4 in ", None);
}

fn found_at(path: &str) -> (String, bool) {
    let (bytes, is_run) = found(path).unwrap();
    (String::from_utf8(bytes).unwrap(), is_run)
}

// REQ-INST-003: the hooks are in the configuration only in part. The words say which.
#[test]
fn doctor_says_which_hooks_have_moved() {
    let fixture = with_hooks(&[]);
    let directory = format!("{}/.git/hooks", fixture.code);
    let mut without = machine(&fixture);
    // The two hooks of the middle stay in their files, and the last call that deletes is not made.
    without.refuses = Some("hook.gitregister-post-");
    without.keeps = Some("/hooks/");
    assert_eq!(run_on(&MOVE, &mut without).status, 1);
    // Git passes the two that move by already.
    assert_eq!(without.pauses, 1);
    let found = format!(
        "prepare-commit-msg and pre-push are in effect in {}/.git/config, and the others in {directory}, and files that a move to there left are not deleted yet: {directory}/prepare-commit-msg, {directory}/pre-push; Git prints a hint",
        fixture.code
    );
    let fix = "gitregister init --hooks config";
    expect(
        &fixture.run(&["doctor"]),
        "git hooks",
        "warn",
        &found,
        Some(fix),
    );

    let key = |key| format!("hook.gitregister-post-commit.{key}");
    let done = with_hooks(&["--hooks", "config"]);
    let fixture = with_hooks(&[]);
    for key in ["command", "event"].map(key) {
        let value = git(&done.code, &["config", "--local", &key]);
        git(
            &fixture.code,
            &["config", "--local", &key, value.trim_end()],
        );
    }
    let directory = format!("{}/.git/hooks", fixture.code);
    set_mode(&format!("{directory}/post-commit"), 0o644);
    let found = format!(
        "post-commit is in effect in {}/.git/config, and the others in {directory}, and files",
        fixture.code
    );
    expect(
        &fixture.run(&["doctor"]),
        "git hooks",
        "warn",
        &found,
        Some(fix),
    );
}

// REQ-INST-001, REQ-CAPTURE-001, REQ-LINK-008: in the middle of a move Git runs a hook from the configuration and from its
// file. The commit is noted twice, and what is made of that is what one event makes.
#[test]
fn a_commit_in_the_middle_of_a_move_is_recorded_once() {
    let mut recorded = Vec::new();
    for is_twice in [false, true] {
        let mut world = World::new();
        world.ok(&["init", "--no-agents", "--hooks", "files"]);
        let files = HOOKS.map(|name| fs::read(world.hook(name)).unwrap());
        world.ok(&MOVE);
        if is_twice {
            for (name, bytes) in HOOKS.iter().zip(&files) {
                world.put(&world.hook(name), bytes, 0o755);
            }
        }
        let queue = world.hold_queue();
        for (name, value) in [("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", CLAUDE_ID)] {
            world.env.push((name.to_string(), value.to_string()));
        }
        world.git(&["commit", "-q", "--allow-empty", "-m", "in the middle"]);
        world.env.clear();
        assert_eq!(world.waiting(), if is_twice { 2 } else { 1 });
        drop(queue);
        world.write_transcript(1);
        world.ok(&["import", &world.transcript()]);
        world.ok(&["drain"]);
        // The drain that the hook started can have been quicker, and is at work then.
        wait_until("the end of the events", || world.waiting() == 0);
        let status = world.ok(&["status"]);
        let of = |word: &str| {
            let line = status.lines().find(|line| line.contains(word));
            line.unwrap_or_else(|| panic!("{status}")).to_string()
        };
        assert!(of(" link").contains("1 link"), "{status}");
        recorded.push((of("session"), of(" link"), of(" failed")));
        let message = git(world.code(), &["log", "-1", "--format=%B"]);
        assert_eq!(message.trim_end(), "in the middle");
    }
    assert_eq!(recorded[0], recorded[1]);
}
