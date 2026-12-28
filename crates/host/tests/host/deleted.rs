//! What a deletion of the register leaves, and what a write to it does then: only `ensure_store` creates the register.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use register_host::{Host, HostError, Locked, RealHost, Removal};

use crate::{host, wait_until, with_repository};

// REQ-INST-004: the last step takes a directory with nothing in it. What comes just before it goes too, and a directory
// that somebody else has taken by then is gone as asked.
#[test]
fn the_directory_of_the_register_goes_last() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let mut host = host(&code);
    for somebody in ["nobody", "writes", "deletes"] {
        assert_eq!(host.ensure_store(), Ok(true));
        host.write_unsynced(&format!("{register}/state/tried"), b"x")
            .unwrap();
        assert_eq!(host.try_lock(&format!("{register}/lock")), Ok(Locked::Held));
        let mut steps = 0;
        let removed = host.remove_register_in_steps(&mut |step| {
            if step != Removal::Emptied {
                return;
            }
            assert_eq!(fs::read_dir(&register).unwrap().count(), 0, "{somebody}");
            steps += 1;
            match (somebody, steps) {
                ("writes", 1) => {
                    fs::create_dir(format!("{register}/events")).unwrap();
                    fs::write(format!("{register}/events/1"), "x").unwrap();
                }
                ("deletes", _) => fs::remove_dir(&register).unwrap(),
                _ => {}
            }
        });
        assert_eq!(removed, Ok(()), "{somebody}");
        assert_eq!(steps, if somebody == "writes" { 2 } else { 1 });
        assert!(!Path::new(&register).exists(), "{somebody}");
        host.unlock(&format!("{register}/lock")).unwrap();
    }
}

// REQ-INST-004: what is gone when its turn comes, such as a log that a hook has just given its other name, stops no
// deletion. The directory is read many names at a time, so once the first file is gone, the hundred after it are the next
// ones that the deletion takes, whether they are there or not. Who is faster is chance, so it is tried until the other
// thread was, once.
#[test]
fn files_that_go_meanwhile_stop_no_deletion() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let mut host = host(&code);
    wait_until("a file to go before its turn", || {
        assert_eq!(host.ensure_store(), Ok(true));
        for name in 0..4000 {
            fs::write(format!("{register}/{name}"), "").unwrap();
        }
        let names = fs::read_dir(&register).unwrap();
        let files = names.map(|entry| entry.unwrap().path());
        let files = files.filter(|path| path.is_file());
        let files: Vec<_> = files.take(100).collect();
        let is_over = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let others = scope.spawn(|| {
                while files[0].exists() && !is_over.load(Ordering::SeqCst) {
                    std::thread::yield_now();
                }
                let gone = files.iter().rev().filter(|at| fs::remove_file(at).is_ok());
                gone.count()
            });
            let removed = host.remove_register();
            is_over.store(true, Ordering::SeqCst);
            assert_eq!(removed, Ok(()));
            assert!(!Path::new(&register).exists());
            others.join().unwrap() > 0
        })
    });
}

// REQ-INST-004, REQ-STORE-007: a deletion that waited while another one finished. The register that it was asked to delete
// is gone, and what `init` made in the meantime is another.
#[test]
fn a_deletion_that_waited_leaves_a_new_register_alone() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    for is_new in [false, true] {
        assert_eq!(host(&code).ensure_store(), Ok(true));
        let mut steps = Vec::new();
        let removed = host(&code).remove_register_in_steps(&mut |step| {
            steps.push(step);
            if step != Removal::Waits {
                return;
            }
            assert_eq!(host(&code).remove_register(), Ok(()));
            if is_new {
                let mut other = host(&code);
                assert_eq!(other.ensure_store(), Ok(true));
                other
                    .write_unsynced(&format!("{register}/events/1"), b"x")
                    .unwrap();
            }
        });
        assert_eq!((removed, steps), (Ok(()), vec![Removal::Waits]));
        assert_eq!(Path::new(&register).exists(), is_new);
        if is_new {
            assert_eq!(fs::read(format!("{register}/events/1")).unwrap(), b"x");
            assert_eq!(host(&code).ensure_store(), Ok(false));
        }
    }
}

// REQ-INST-004, REQ-STORE-007: the same when the deletion has only its lock by then, on the file of the register that went.
// It opens the new register, and has no lock of that one.
#[test]
fn a_deletion_with_the_lock_of_another_register_deletes_nothing() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let lock = format!("{register}/lock");
    for new_has_lock in [false, true] {
        let mut deletes = host(&code);
        assert_eq!(deletes.ensure_store(), Ok(true));
        assert_eq!(deletes.try_lock(&lock), Ok(Locked::Held));
        assert_eq!(host(&code).remove_register(), Ok(()));
        assert_eq!(host(&code).ensure_store(), Ok(true));
        if new_has_lock {
            assert_eq!(host(&code).try_lock(&lock), Ok(Locked::Held));
        }
        assert_eq!(deletes.remove_register(), Ok(()));
        assert_eq!(host(&code).ensure_store(), Ok(false), "{new_has_lock}");
        // Its own is deleted as ever.
        deletes.unlock(&lock).unwrap();
        assert_eq!(deletes.try_lock(&lock), Ok(Locked::Held));
        assert_eq!(deletes.remove_register(), Ok(()));
        assert!(!Path::new(&register).exists());
    }
}

/// Each way to write a file, given the directory of the register and where in it.
type Write = fn(&mut RealHost, &str, &str) -> Result<(), HostError>;

const WRITES: [(&str, Write); 6] = [
    ("write_file_atomic", |host, register, name| {
        host.write_file_atomic(&format!("{register}/{name}"), b"x")
    }),
    ("write_unsynced", |host, register, name| {
        host.write_unsynced(&format!("{register}/{name}"), b"x")
    }),
    ("create_unsynced", |host, register, name| {
        let created = host.create_unsynced(&format!("{register}/{name}"), b"x");
        created.map(|created| assert!(created, "{name}"))
    }),
    ("create_all_unsynced", |host, register, name| {
        let paths = [name, &format!("{name}-2")].map(|name| format!("{register}/{name}"));
        let files = paths.clone().map(|path| (path, &b"x"[..]));
        let created = host.create_all_unsynced(&files)?;
        assert_eq!(created, [true; 2], "{name}");
        // The tests look at the first. A deletion can have been quicker.
        let _ = fs::remove_file(&paths[1]);
        Ok(())
    }),
    ("exchange", |host, register, name| {
        let made = host.exchange(&format!("{register}/{name}"), None, b"x", 0o600);
        made.map(|made| assert!(made, "{name}"))
    }),
    ("rename", |host, register, name| {
        let from = format!("{register}s-file");
        fs::write(&from, "x").unwrap();
        host.rename(&from, &format!("{register}/{name}"))
    }),
];

// REQ-STORE-007: a write creates every directory that is missing below the register, for its owner only.
#[test]
fn a_write_creates_what_is_missing_below_the_register() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let mut host = host(&code);
    assert_eq!(host.ensure_store(), Ok(true));
    for (way, write) in WRITES {
        for name in [
            "one",
            "events/one",
            "events/failed/one",
            "state/sharing/a/one",
        ] {
            assert_eq!(write(&mut host, &register, name), Ok(()), "{way} {name}");
            let path = format!("{register}/{name}");
            assert_eq!(fs::read(&path).unwrap(), b"x", "{way} {name}");
            for directory in Path::new(&path).ancestors().skip(1) {
                let mode = fs::metadata(directory).unwrap().permissions().mode();
                assert_eq!(mode & 0o777, 0o700, "{way} {name}");
                if directory == Path::new(&register) {
                    break;
                }
            }
            fs::remove_file(&path).unwrap();
        }
        for directory in ["events", "state"] {
            fs::remove_dir_all(format!("{register}/{directory}")).unwrap();
        }
    }
    // Elsewhere as ever, also where the name begins like that of the register.
    for name in ["hooks/more/one", "registers/one"] {
        let path = format!("{code}/.git/{name}");
        fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap_or_default();
        assert_eq!(host.write_file_atomic(&path, b"x"), Ok(()));
        assert_eq!(host.exchange(&path, Some(b"x"), b"y", 0o600), Ok(true));
    }
}

// REQ-INST-004, REQ-STORE-007: a write never creates the register, however deep the file is that it is about.
#[test]
fn no_write_creates_the_register() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let mut host = host(&code);
    assert_eq!(host.discover().unwrap().register(), register);
    for (way, write) in WRITES {
        for name in [
            "one",
            "events/one",
            "events/failed/one",
            "state/sharing/a/one",
        ] {
            let written = write(&mut host, &register, name);
            assert_eq!(written, Err(HostError::NoStore), "{way} {name}");
            assert!(!Path::new(&register).exists(), "{way} {name}");
        }
    }
    // What is missing is not the register here, and it is said as ever.
    assert_eq!(host.ensure_store(), Ok(true));
    let missing = host.rename(&format!("{register}/one"), &format!("{register}/two"));
    assert!(missing.unwrap_err().is_not_found());
    let missing = host.rename(&format!("{code}/one"), &format!("{code}/two"));
    assert!(missing.unwrap_err().is_not_found());
    // Where the store went and the directory is about to go, what is missing is the register.
    fs::remove_dir_all(format!("{register}/store.git")).unwrap();
    let missing = host.rename(&format!("{register}/one"), &format!("{register}/two"));
    assert_eq!(missing, Err(HostError::NoStore));
    let missing = host.rename(&format!("{code}/one"), &format!("{code}/two"));
    assert!(missing.unwrap_err().is_not_found());
}

// REQ-STORE-007: only a store that is known to be gone means that there is no register. Here nobody can look, because a
// file has the name of the register, and the write says what is wrong.
#[test]
fn a_register_that_cannot_be_looked_at_is_not_called_deleted() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let mut host = host(&code);
    assert_eq!(host.discover().unwrap().register(), register);
    fs::write(&register, "x").unwrap();
    for (way, write) in WRITES {
        let written = write(&mut host, &register, "events/one").unwrap_err();
        assert!(matches!(written, HostError::Io { .. }), "{way} {written:?}");
    }
    assert_eq!(fs::read(&register).unwrap(), b"x");
}

// REQ-INST-004, REQ-STORE-007: a Git that a drain had started makes the directories of its files again, those of the store
// and the register too. That is no register, and no file of ours comes into it.
#[test]
fn what_git_makes_again_is_no_register() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let mut host = host(&code);
    let own = ["state", "events", "log", "one"].map(|name| format!("{register}/{name}"));
    let has_own = || own.iter().any(|path| Path::new(path).exists());
    for is_deleted in [true, false] {
        assert_eq!(host.ensure_store(), Ok(true));
        assert_eq!(host.append(&format!("{register}/log"), b"x\n"), Ok(()));
        if is_deleted {
            assert_eq!(host.remove_register(), Ok(()));
            fs::create_dir_all(format!("{register}/store.git/objects/pack")).unwrap();
            for (way, write) in WRITES {
                for name in ["one", "events/one", "state/sessions/one"] {
                    let written = write(&mut host, &register, name);
                    assert_eq!(written, Err(HostError::NoStore), "{way} {name}");
                    assert!(!has_own(), "{way} {name}");
                }
            }
            let written = host.append(&format!("{register}/log"), b"x\n");
            assert_eq!(written, Err(HostError::NoStore));
            let moved = host.move_unnamed(&code, &format!("{register}/events/failed"));
            assert_eq!(moved, Err(HostError::NoStore));
            assert!(!has_own());
            fs::remove_dir_all(&register).unwrap();
            continue;
        }
        // A store that lost one of its files is damaged and not deleted, so there is still somebody to tell.
        for name in ["HEAD", "config"] {
            let (file, aside) = (format!("{register}/store.git/{name}"), format!("{code}/x"));
            fs::rename(&file, &aside).unwrap();
            assert_eq!(host.append(&format!("{register}/log"), b"x\n"), Ok(()));
            assert_eq!(host.write_unsynced(&own[3], b"x"), Ok(()), "{name}");
            fs::rename(&aside, &file).unwrap();
        }
    }
}

// REQ-INST-004, REQ-CAPTURE-008: a hook that is about several repositories goes from one to the other. The register of one
// went meanwhile and stays away, and the files of the other are written.
#[test]
fn a_hook_of_two_repositories_brings_neither_register_back() {
    let repositories = [with_repository(), with_repository()];
    let codes = [&repositories[0].1, &repositories[1].1];
    for gone in [0, 1] {
        let mut hook = host("/");
        for code in codes {
            assert_eq!(host(code).ensure_store(), Ok(true));
            hook.discover_for_hook(Some(code), false).unwrap();
        }
        assert_eq!(host(codes[gone]).remove_register(), Ok(()));
        for (at, code) in codes.into_iter().enumerate() {
            assert!(hook.return_to(code));
            let register = format!("{code}/.git/register");
            let files = [1, 2].map(|name| (format!("{register}/events/{gone}-{name}"), &b"x"[..]));
            let created = hook.create_all_unsynced(&files);
            if at == gone {
                assert_eq!(created, Err(HostError::NoStore));
                assert!(!Path::new(&register).exists());
            } else {
                assert_eq!(created, Ok(vec![true; 2]));
                assert_eq!(
                    fs::read_dir(format!("{register}/events")).unwrap().count(),
                    2
                );
            }
        }
        for code in codes {
            host(code).remove_register().unwrap();
        }
    }
}

// REQ-INST-004: a lock that cannot be taken because the register went is no failure of the disk.
#[test]
fn a_lock_of_a_deleted_register_says_that_there_is_none() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let lock = format!("{register}/lock");
    let mut host = host(&code);
    host.discover().unwrap();
    assert_eq!(host.try_lock(&lock), Err(HostError::NoStore));
    assert!(!Path::new(&register).exists());
    // One that may not be opened is said, whatever is there beside it.
    fs::create_dir(&register).unwrap();
    fs::write(&lock, "").unwrap();
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o000)).unwrap();
    let refused = host.try_lock(&lock);
    assert!(matches!(refused, Err(HostError::Io { .. })), "{refused:?}");
}

// REQ-INST-004, REQ-CAPTURE-008: the same for files whose names are not UTF-8. Only Linux has such names on every disk.
#[cfg(target_os = "linux")]
#[test]
fn moving_unnamed_files_creates_no_register() {
    use std::os::unix::ffi::OsStrExt;
    let (dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    let aside = format!("{register}/events/failed");
    let from = dir.at("events");
    fs::create_dir(&from).unwrap();
    let name = std::ffi::OsStr::from_bytes(b"\xff");
    fs::write(Path::new(&from).join(name), "x").unwrap();
    let mut host = host(&code);
    assert_eq!(host.discover().unwrap().register(), register);
    assert_eq!(host.move_unnamed(&from, &aside), Err(HostError::NoStore));
    assert!(!Path::new(&register).exists());
    assert_eq!(host.ensure_store(), Ok(true));
    assert_eq!(host.move_unnamed(&from, &aside), Ok(1));
    assert_eq!(fs::read(Path::new(&aside).join(name)).unwrap(), b"x");
}

// REQ-INST-004, REQ-STORE-007: writers that are at work when a deletion comes, at whatever step of theirs. Each write is
// whole or says that there is no register, and once the deletion has ended nobody makes anything again.
#[test]
fn a_deletion_is_final_while_others_write() {
    let (_dir, code) = with_repository();
    let register = format!("{code}/.git/register");
    for round in 0..20 {
        assert_eq!(host(&code).ensure_store(), Ok(true));
        let is_removed = AtomicBool::new(false);
        let work = |writer: usize| {
            let mut host = host(&code);
            host.discover().unwrap();
            let (way, write) = WRITES[writer];
            let mut write = |number: usize| {
                let name = format!("state/{number}/of/{writer}");
                let written = write(&mut host, &register, &name);
                let is_said = matches!(written, Ok(()) | Err(HostError::NoStore));
                assert!(is_said, "{way} {round} {written:?}");
                written
            };
            // They stop some time, as every command does, and a deletion waits for no longer than ten seconds.
            let (begin, mut number) = (Instant::now(), 0);
            while begin.elapsed() < Duration::from_millis(100) {
                let _ = write(number);
                number += 1;
            }
            wait_until("the deletion", || is_removed.load(Ordering::SeqCst));
            for more in 0..20 {
                assert_eq!(write(number + more), Err(HostError::NoStore));
            }
        };
        std::thread::scope(|scope| {
            for writer in 0..4 {
                let work = &work;
                scope.spawn(move || work(writer));
            }
            std::thread::sleep(Duration::from_millis(3 * round));
            let removed = host(&code).remove_register();
            is_removed.store(true, Ordering::SeqCst);
            assert_eq!(removed, Ok(()), "{round}");
        });
        assert!(!Path::new(&register).exists(), "{round}");
    }
}
