//! The hook files that `uninstall` deletes: Git passes them by for a while first, because a commit of this moment can have
//! found them already (ARCHITECTURE section 5.9).

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::rc::Rc;

use super::{HOOKS, World, lines, read};
use crate::disturbed::{Disturbed, Fault};
use crate::doctor::expect;
use crate::{Fixture, Ran, git, run_on};

/// What `uninstall` says of a file that it made not executable and that stays.
const TAKEN: &str = "; uninstall took its executable bits before, so Git does not run it";

/// A machine whose commands may change hooks.
pub fn machine(fixture: &Fixture) -> Disturbed {
    let mut machine = Disturbed::new(&fixture.code);
    machine.installs = true;
    machine
}

pub fn init(fixture: &Fixture, options: &[&str]) -> Ran {
    let arguments = [&["init", "--no-agents"], options].concat();
    let ran = run_on(&arguments, &mut machine(fixture));
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    ran
}

pub fn with_hooks(options: &[&str]) -> Fixture {
    let fixture = Fixture::new("sha1");
    init(&fixture, options);
    fixture
}

/// What is at a path, and whether it can be run.
pub type Found = Option<(Vec<u8>, bool)>;

pub fn found(path: &str) -> Found {
    let bytes = fs::read(path).ok()?;
    let mode = fs::metadata(path).unwrap().permissions().mode();
    Some((bytes, mode & 0o111 != 0))
}

pub fn hooks(directory: &str) -> [Found; 4] {
    HOOKS.map(|name| found(&format!("{directory}/{name}")))
}

pub fn set_mode(path: &str, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Adds a line that a person could have in a hook.
pub fn add_line(path: &str) {
    let text = [&fs::read(path).unwrap()[..], b"echo mine\n"].concat();
    fs::write(path, text).unwrap();
}

/// The same hooks when Git passes them by.
pub fn passed_by(hooks: &[Found; 4]) -> [Found; 4] {
    hooks
        .clone()
        .map(|hook| hook.map(|(bytes, _)| (bytes, false)))
}

/// Runs a command, and does something in its only pause.
pub fn run_and_meanwhile(
    machine: &mut Disturbed,
    arguments: &[&str],
    mut meanwhile: impl FnMut() + 'static,
) -> Ran {
    run_and_in_each(machine, arguments, 1, move |_| meanwhile())
}

/// Runs a command that waits so many times, and does something in each pause, given its number from 1 on.
pub fn run_and_in_each(
    machine: &mut Disturbed,
    arguments: &[&str],
    pauses: usize,
    mut meanwhile: impl FnMut(usize) + 'static,
) -> Ran {
    let count = Rc::new(Cell::new(0));
    let seen = Rc::clone(&count);
    machine.instead_of_pause = Some(Box::new(move || {
        seen.set(seen.get() + 1);
        meanwhile(seen.get());
    }));
    let ran = run_on(arguments, machine);
    assert_eq!(count.get(), pauses, "so often it waits: {ran:?}");
    ran
}

// REQ-CAPTURE-008, REQ-INST-004: a commit that found a hook before `uninstall` came would fail, because its file is gone
// when Git starts it or when the shell opens it. In the wait all four are there and whole, and no Git finds one any more.
#[test]
fn uninstall_leaves_the_files_to_a_git_that_found_them() {
    for arguments in [
        &["uninstall"][..],
        &["uninstall", "--agents"],
        &["uninstall", "--delete-data"],
    ] {
        let fixture = with_hooks(&[]);
        let directory = format!("{}/.git/hooks", fixture.code);
        let before = hooks(&directory);
        assert!(before.iter().flatten().all(|(_, is_run)| *is_run));
        let mut machine = machine(&fixture);
        machine.while_removing = Some(Box::new(|| ()));
        let (place, register) = (directory.clone(), fixture.register());
        let ran = run_and_meanwhile(&mut machine, arguments, move || {
            assert_eq!(hooks(&place), passed_by(&before));
            assert!(fs::exists(&register).unwrap());
            for name in HOOKS {
                // What the shell does that the system started for a hook.
                let shell = Command::new("/bin/sh")
                    .arg(format!("{place}/{name}"))
                    .env_clear()
                    .envs([crate::support::ceiling()])
                    .stdin(std::process::Stdio::null())
                    .output();
                assert!(shell.unwrap().status.success(), "{name}");
            }
        });
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        assert_eq!(lines(&ran.out, "deleted").len(), 4, "{}", ran.out);
        assert_eq!(hooks(&directory), [const { None }; 4]);
        // The examples of Git are there from the start.
        let left = crate::everything(&directory);
        let left = left
            .keys()
            .filter(|path| path.extension().is_none_or(|end| end != "sample"));
        assert_eq!(left.count(), 0, "nothing is left behind");
    }
}

// REQ-INST-004: nobody waits for files that are not deleted. A hook with lines of a person loses only ours, in one step, and
// stays executable all the time.
#[test]
fn only_a_deletion_waits() {
    let fixture = with_hooks(&["--hooks", "config"]);
    let mut without = machine(&fixture);
    let ran = run_on(&["uninstall"], &mut without);
    assert_eq!((ran.status, without.pauses), (0, 0), "{ran:?}");
    let mut without = machine(&fixture);
    let ran = run_on(&["uninstall"], &mut without);
    assert_eq!((ran.status, without.pauses), (0, 0), "{ran:?}");

    let fixture = Fixture::new("sha1");
    let directory = format!("{}/.git/hooks", fixture.code);
    fs::create_dir_all(&directory).unwrap();
    let theirs = b"#!/bin/sh\necho mine\n".to_vec();
    for name in HOOKS {
        fs::write(format!("{directory}/{name}"), &theirs).unwrap();
        set_mode(&format!("{directory}/{name}"), 0o755);
    }
    init(&fixture, &["--hooks", "files"]);
    let mut without = machine(&fixture);
    let ran = run_on(&["uninstall"], &mut without);
    assert_eq!((ran.status, without.pauses), (0, 0), "{ran:?}");
    assert_eq!(
        hooks(&directory),
        HOOKS.map(|_| Some((theirs.clone(), true)))
    );

    // Three of ours beside one of a person.
    fs::remove_file(format!("{directory}/post-commit")).unwrap();
    fs::remove_file(format!("{directory}/pre-push")).unwrap();
    fs::remove_file(format!("{directory}/post-rewrite")).unwrap();
    init(&fixture, &["--hooks", "files"]);
    let before = hooks(&directory);
    let place = directory.clone();
    let ran = run_and_meanwhile(&mut machine(&fixture), &["uninstall"], move || {
        let mut expected = passed_by(&before);
        expected[0] = before[0].clone();
        assert_eq!(hooks(&place), expected);
    });
    assert_eq!(ran.status, 0, "{ran:?}");
    assert_eq!(hooks(&directory), [Some((theirs, true)), None, None, None]);
}

// REQ-INST-004, REQ-CAPTURE-008: the same in a directory that `core.hooksPath` names, and only when the user allowed that it
// is changed: another repository would do without its hooks for a while.
#[test]
fn files_of_ours_in_a_shared_directory_are_passed_by_too() {
    let fixture = Fixture::new("sha1");
    let shared = fixture.dir.at("shared");
    git(&fixture.code, &["config", "core.hooksPath", &shared]);
    init(&fixture, &["--hooks", "files", "--shared-hooks"]);
    let before = hooks(&shared);
    assert!(before.iter().flatten().count() == 4);
    let mut without = machine(&fixture);
    let ran = run_on(&["uninstall"], &mut without);
    assert_eq!((ran.status, without.pauses), (0, 0), "{ran:?}");
    assert_eq!(hooks(&shared), before);

    let place = shared.clone();
    let ran = run_and_meanwhile(
        &mut machine(&fixture),
        &["uninstall", "--shared-hooks"],
        move || assert_eq!(hooks(&place), passed_by(&before)),
    );
    assert_eq!(ran.status, 0, "{ran:?}");
    assert_eq!(hooks(&shared), [const { None }; 4]);
}

// REQ-INST-004: what somebody makes of a file during the wait stays: a line of their own, and the hook that an `init` put
// back where no register gives a lock.
#[test]
fn a_file_that_changes_during_the_wait_is_left() {
    type Change = fn(&str);
    let changes: [(Change, bool); 3] = [
        (add_line, false),
        // As long as before, so that only the content tells.
        (
            |path| fs::write(path, read(path).replace("gitregister", "mycapturers")).unwrap(),
            false,
        ),
        (|path| set_mode(path, 0o755), true),
    ];
    for (change, is_run) in changes {
        let fixture = with_hooks(&[]);
        fs::remove_dir_all(fixture.register()).unwrap();
        let directory = format!("{}/.git/hooks", fixture.code);
        let path = format!("{directory}/post-commit");
        let place = path.clone();
        let ran = run_and_meanwhile(&mut machine(&fixture), &["uninstall"], move || {
            change(&place)
        });
        assert_eq!(ran.status, 1, "{ran:?}");
        assert_eq!(lines(&ran.out, "deleted").len(), 3, "{}", ran.out);
        let failed = lines(&ran.out, "not possible");
        assert!(
            failed.len() == 1
                && failed[0].starts_with(&path)
                && failed[0].contains("run 'gitregister uninstall' again"),
            "{}",
            ran.out
        );
        assert_eq!(found(&path).map(|(_, is_run)| is_run), Some(is_run));
        // Git does not run their line any more, and it was us who did that.
        assert_eq!(failed[0].contains(TAKEN), !is_run, "{}", ran.out);
    }
}

// REQ-INST-004: a file that an interrupted `uninstall` left has no bits when the next one comes, and one that cannot be
// deleted in the end has none either. The person hears why Git does not run it.
#[test]
fn whoever_keeps_a_file_without_its_bits_is_told() {
    let fixture = with_hooks(&[]);
    let path = format!("{}/.git/hooks/post-commit", fixture.code);
    set_mode(&path, 0o644);
    let place = path.clone();
    let ran = run_and_meanwhile(&mut machine(&fixture), &["uninstall"], move || {
        add_line(&place);
    });
    let failed = lines(&ran.out, "not possible");
    assert!(failed.len() == 1 && failed[0].contains(TAKEN), "{ran:?}");

    let fixture = with_hooks(&[]);
    let mut machine = machine(&fixture);
    machine.keeps = Some("/hooks/post-commit");
    let ran = run_and_meanwhile(&mut machine, &["uninstall"], || ());
    let failed = lines(&ran.out, "not possible");
    assert!(
        failed.len() == 1 && failed[0].contains(&format!("(os error 13){TAKEN}")),
        "{ran:?}"
    );
}

// REQ-INST-004, REQ-CAPTURE-008: a file that cannot be replaced is not deleted under a Git that finds it, and the others go.
#[test]
fn a_file_that_git_goes_on_to_find_is_not_deleted() {
    let fixture = with_hooks(&[]);
    let directory = format!("{}/.git/hooks", fixture.code);
    let before = hooks(&directory);
    let mut machine = machine(&fixture);
    machine.unwritten = Some("/hooks/post-commit");
    let ran = run_and_meanwhile(&mut machine, &["uninstall"], || ());
    assert_eq!(ran.status, 1, "{ran:?}");
    let failed = lines(&ran.out, "not possible");
    assert!(
        failed.len() == 1 && failed[0].contains("permission denied"),
        "{}",
        ran.out
    );
    let [_, post_commit, ..] = before;
    assert_eq!(hooks(&directory), [None, post_commit, None, None]);

    // Where none can be replaced nobody waits.
    let mut machine = self::machine(&fixture);
    machine.unwritten = Some("/hooks/");
    let ran = run_on(&["uninstall"], &mut machine);
    assert_eq!((ran.status, machine.pauses), (1, 0), "{ran:?}");
}

// REQ-INST-004, REQ-CAPTURE-008: the copy without the bits needs room, and a deletion needs none. Where there is no room
// the files lose the bits where they are, and everything else is as always.
#[test]
fn a_full_disk_is_no_reason_to_keep_the_hooks() {
    for arguments in [&["uninstall"][..], &["uninstall", "--delete-data"]] {
        let fixture = with_hooks(&[]);
        let directory = format!("{}/.git/hooks", fixture.code);
        let before = hooks(&directory);
        let mut machine = machine(&fixture);
        machine.is_full = true;
        machine.while_removing = Some(Box::new(|| ()));
        let place = directory.clone();
        let ran = run_and_meanwhile(&mut machine, arguments, move || {
            assert_eq!(hooks(&place), passed_by(&before));
        });
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        assert_eq!(hooks(&directory), [const { None }; 4]);
    }

    // One that another repository has too stays as it is there, and the step says what was in the way.
    let fixture = with_hooks(&[]);
    let directory = format!("{}/.git/hooks", fixture.code);
    let (path, other) = (format!("{directory}/post-commit"), fixture.dir.at("other"));
    let before = found(&path);
    fs::hard_link(&path, &other).unwrap();
    let mut machine = machine(&fixture);
    machine.is_full = true;
    let ran = run_and_meanwhile(&mut machine, &["uninstall"], || ());
    let failed = lines(&ran.out, "not possible");
    assert_eq!((ran.status, failed.len()), (1, 1), "{}", ran.out);
    assert!(failed[0].contains("storage space") && !failed[0].contains("executable"));
    assert_eq!(hooks(&directory), [None, before.clone(), None, None]);
    assert_eq!(found(&other), before);
}

// REQ-INST-004: the same with the built program, which may write no byte into any file.
#[test]
fn an_uninstall_that_can_write_nothing_deletes_the_hooks() {
    for arguments in ["uninstall", "uninstall --delete-data"] {
        let world = World::new();
        world.ok(&["init", "--hooks", "files", "--no-agents"]);
        assert!(HOOKS.iter().all(|name| found(&world.hook(name)).is_some()));
        let script = format!("trap '' XFSZ; ulimit -f 0; exec \"$0\" {arguments}");
        let ran = world.command("/bin/sh", &["-c", &script, &world.program()]);
        let ran = { ran }.output().unwrap();
        let said = String::from_utf8_lossy(&[ran.stdout, ran.stderr].concat()).into_owned();
        assert_eq!(ran.status.code(), Some(0), "{said}");
        for name in HOOKS {
            assert!(found(&world.hook(name)).is_none(), "{name}: {said}");
        }
        let is_kept = arguments == "uninstall";
        assert_eq!(fs::exists(world.register()).unwrap(), is_kept, "{said}");
    }
}

// REQ-INST-004: on a file system without such permission bits (exFAT, some network drives) the hooks go all the same.
#[test]
fn a_file_system_without_modes_is_no_reason_to_keep_the_hooks() {
    let fixture = with_hooks(&[]);
    let mut machine = machine(&fixture);
    machine.without_modes = true;
    let ran = run_and_meanwhile(&mut machine, &["uninstall"], || ());
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
    let directory = format!("{}/.git/hooks", fixture.code);
    assert_eq!(hooks(&directory), [const { None }; 4]);
}

// REQ-INST-001, REQ-INST-003, REQ-INST-004: an `uninstall` that ends after any of its calls, so also in the wait, when Git
// passes all four by. `doctor` names each hook that is not in effect and the command, and `init` puts them back.
#[test]
fn an_uninstall_that_is_interrupted_is_named_and_mended() {
    let mut in_the_wait = 0;
    for at in 1.. {
        let fixture = with_hooks(&[]);
        let directory = format!("{}/.git/hooks", fixture.code);
        let before = hooks(&directory);
        let mut machine = machine(&fixture);
        machine.fault = Some((at, Fault::EndsAfter));
        let ran = run_on(&["uninstall"], &mut machine);
        if machine.calls < at {
            assert_eq!(ran.status, 0, "{ran:?}");
            break;
        }
        // The system gives the lock of a program back that ended.
        drop(machine);
        let after = hooks(&directory);
        let doctor = fixture.run(&["doctor"]);
        let without = after.iter().filter(|hook| hook.is_none()).count();
        in_the_wait += usize::from(after == passed_by(&before));
        for (name, hook) in HOOKS.iter().zip(&after) {
            let said = match hook {
                _ if without == 4 => "none is installed".to_string(),
                None => format!("{name} is not installed"),
                Some((_, false)) => format!("{name} is not executable, so Git does not run it"),
                Some((_, true)) => continue,
            };
            let result = if without == 4 { "warn" } else { "fail" };
            expect(
                &doctor,
                "git hooks",
                result,
                &said,
                Some("gitregister init"),
            );
        }
        let ran = init(&fixture, &[]);
        let passed = after.iter().flatten().filter(|(_, is_run)| !is_run).count();
        assert_eq!(
            lines(&ran.out, "updated").len(),
            passed,
            "{at}: {}",
            ran.out
        );
        assert_eq!(
            lines(&ran.out, "created").len(),
            without,
            "{at}: {}",
            ran.out
        );
        assert_eq!(hooks(&directory), before, "{at}");
        let doctor = fixture.run(&["doctor"]);
        expect(&doctor, "git hooks", "ok", "all 4 in ", None);
    }
    assert!(in_the_wait > 0);
}

// REQ-INST-004: a person adds a line to a file that an interrupted `uninstall` left without its bits. The next one leaves
// their line, which Git does not run, and says so and what to do.
#[test]
fn whoever_adds_a_line_after_an_interruption_is_told() {
    for (is_run, bits) in [(false, 0o644), (true, 0o755)] {
        let fixture = with_hooks(&[]);
        let path = format!("{}/.git/hooks/post-commit", fixture.code);
        add_line(&path);
        set_mode(&path, bits);
        let ran = run_and_meanwhile(&mut machine(&fixture), &["uninstall"], || ());
        assert_eq!(ran.status, 0, "{ran:?}");
        assert_eq!(lines(&ran.out, "removed from"), [path.as_str()], "{ran:?}");
        let said = format!("    chmod +x '{path}'\n");
        assert_eq!(ran.out.contains(&said), !is_run, "{}", ran.out);
    }
}
