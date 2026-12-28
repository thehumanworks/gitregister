//! The lock of the store is one of the operating system (DECISIONS D26).

use std::os::unix::fs::PermissionsExt;

use register_host::{Host, HostError, Locked, Repo, STORE_WRITERS};

use crate::support::TempDir;
use crate::{child, fake_git, host, host_with, real_git, take, wait_until, with_repository};

// REQ-STORE-007
#[test]
fn a_second_host_waits_for_the_first() {
    let dir = TempDir::new();
    let path = dir.at("lock");
    let (mut one, mut two) = (host("/"), host("/"));
    assert_eq!(one.try_lock(&path), Ok(Locked::Held));
    assert_eq!(two.try_lock(&path), Ok(Locked::Busy));
    assert_eq!(two.unlock(&path), Ok(()), "not its lock");
    assert_eq!(two.try_lock(&path), Ok(Locked::Busy));
    one.unlock(&path).unwrap();
    take(&mut two, &path);
    assert_eq!(one.try_lock(&path), Ok(Locked::Busy));
    drop(two);
    take(&mut one, &path);
}

// REQ-STORE-007: the reason for D26. Nothing is left to find, to take over or to wait for.
#[test]
fn the_lock_of_a_killed_process_is_free_at_once() {
    let dir = TempDir::new();
    let path = dir.at("lock");
    let holder = child::start("lock", &path);
    let mut host = host("/");
    assert_eq!(host.try_lock(&path), Ok(Locked::Busy));
    child::kill(holder);
    assert!(std::fs::exists(&path).unwrap(), "the file stays");
    assert_eq!(host.try_lock(&path), Ok(Locked::Held));
}

// REQ-STORE-007: a program that this one starts must not keep the lock after this one ends.
#[test]
fn a_child_does_not_inherit_the_lock() {
    let dir = TempDir::new();
    let path = dir.at("lock");
    let mut one = host("/");
    assert_eq!(one.try_lock(&path), Ok(Locked::Held));
    // It ends when the test takes the file away, and after five minutes or more when no test is there to do that.
    let script = "echo x > \"$0\"; n=0; while [ -e \"$0\" ]; do n=$((n + 1)); [ $n -gt 6000 ] && exit 99; sleep 0.05; done; echo x > \"$0.end\"";
    let started = dir.at("started");
    one.spawn_detached(&["-c", script, &started]).unwrap();
    wait_until("the child", || std::fs::exists(&started).unwrap());
    drop(one);
    take(&mut host("/"), &path);
    let end = format!("{started}.end");
    assert!(!std::fs::exists(&end).unwrap(), "the child still runs");
    std::fs::remove_file(&started).unwrap();
    wait_until("the end of the child", || std::fs::exists(&end).unwrap());
}

/// A `git` that for `command` prints an error, leaves a program behind that runs until there is a file `go`, and ends.
/// Everything else is the real one. The program gives up after a minute, so that a call that waits for it fails the test. It has
/// the standard error of that `git`, or for `index-pack`, whose errors are read, its standard input. That goes by another number, because
/// a shell can give a program in the background `/dev/null` as its standard input before it looks at what is written there.
fn git_with_a_child(dir: &TempDir, command: &str) -> String {
    let body = format!(
        "for arg; do [ \"$arg\" = {command} ] && found=yes; done
        [ -z \"$found\" ] && exec '{}' \"$@\"
        echo complaint >&2
        exec 3<&0
        (n=0; while [ ! -e '{go}' ] && [ $n -lt 3000 ]; do sleep 0.02; n=$((n + 1)); done; echo > '{go}ne') {keeps} > /dev/null &
        exit 0",
        real_git(),
        go = dir.at("go"),
        keeps = match command {
            "index-pack" => "<&3 2> /dev/null",
            _ => "< /dev/null 3<&-",
        },
    );
    fake_git(dir, &body)
}

// REQ-STORE-007, DECISIONS D31: whatever a writing Git started has the lock as well, and giving the lock up here does
// not take it from there. Nothing that Git prints gets into the lock file. Why `index-pack` ended is heard (DECISIONS D96).
#[test]
fn a_git_that_writes_has_the_lock_until_its_last_program_ends() {
    let expected = [
        "fast-import",
        "gc",
        "hash-object",
        "index-pack",
        "update-ref",
    ];
    assert_eq!(STORE_WRITERS, expected);
    for command in STORE_WRITERS {
        let (dir, code) = with_repository();
        let path = git_with_a_child(&dir, command);
        let mut one = host_with(&code, &[("PATH", &format!("{path}:/bin:/usr/bin"))]);
        one.ensure_store().unwrap();
        let lock = one.discover().unwrap().lock();
        assert_eq!(one.try_lock(&lock), Ok(Locked::Held));
        let output = one.git(Repo::Store, &["-c", "a.b=c", command], b"");
        let heard = if command == "index-pack" {
            &b"complaint\n"[..]
        } else {
            b""
        };
        assert_eq!(output.unwrap().stderr, heard, "{command}");
        one.unlock(&lock).unwrap();
        let mut two = host(&code);
        for _ in 0..3 {
            assert_eq!(two.try_lock(&lock), Ok(Locked::Busy), "{command}");
        }
        drop(one);
        assert_eq!(two.try_lock(&lock), Ok(Locked::Busy), "{command}");
        std::fs::write(dir.at("go"), "").unwrap();
        take(&mut two, &lock);
        assert!(std::fs::exists(dir.at("gone")).unwrap(), "{command}");
        assert_eq!(std::fs::read(&lock).unwrap(), b"", "{command}");
    }
}

// REQ-STORE-007: only a writer gets the lock, only the lock of the store, and only from the host that has it. All others
// keep their standard error.
#[test]
fn other_commands_keep_their_errors_and_get_no_lock() {
    for (command, repo, held) in [
        ("cat-file", Repo::Store, "register/lock"),
        ("for-each-ref", Repo::Store, "register/lock"),
        ("fast-import", Repo::Store, "register/other"),
        ("fast-import", Repo::Store, ""),
        ("cat-file", Repo::Code, "register/lock"),
    ] {
        let (dir, code) = with_repository();
        let path = git_with_a_child(&dir, command);
        let mut one = host_with(&code, &[("PATH", &format!("{path}:/bin:/usr/bin"))]);
        one.ensure_store().unwrap();
        let lock = format!("{code}/.git/{held}");
        if !held.is_empty() {
            assert_eq!(one.try_lock(&lock), Ok(Locked::Held));
        }
        // The program that is left behind has the standard error, so it has to end before the answer comes.
        std::fs::write(dir.at("go"), "").unwrap();
        let output = one.git(repo, &[command], b"").unwrap();
        assert_eq!(output.stderr, b"complaint\n", "{command} {held}");
    }
}

// REQ-STORE-007: macOS refuses to lock a pipe, with the error that a filesystem without locks gives.
// Linux locks a pipe like a file; there the unit tests of `files` show how the refusal is read.
#[cfg(target_os = "macos")]
#[test]
fn a_file_that_cannot_be_locked_is_unsupported() {
    use std::os::fd::AsRawFd;
    let (reader, _writer) = std::io::pipe().unwrap();
    let path = format!("/dev/fd/{}", reader.as_raw_fd());
    assert_eq!(host("/").try_lock(&path), Ok(Locked::Unsupported));
}

// REQ-INST-003, REQ-STORE-007: a lock file that may not be looked at is not one that is not there.
#[test]
fn a_lock_in_a_directory_that_may_not_be_read_is_an_error() {
    let dir = TempDir::new();
    let path = dir.at("closed/lock");
    let closed = std::path::Path::new(&path).parent().unwrap();
    std::fs::create_dir(closed).unwrap();
    std::fs::write(&path, "").unwrap();
    let allow = |mode| std::fs::set_permissions(closed, std::fs::Permissions::from_mode(mode));
    allow(0o000).unwrap();
    // Nothing keeps an administrator out, and then there is nothing to test.
    let is_closed = std::fs::symlink_metadata(&path).is_err();
    let probed = host("/").probe_lock(&path);
    allow(0o700).unwrap();
    if !is_closed {
        return;
    }
    let Err(HostError::Io {
        operation, kind, ..
    }) = probed
    else {
        panic!("{probed:?}")
    };
    let expected = ("look at the lock", std::io::ErrorKind::PermissionDenied);
    assert_eq!((operation, kind), expected);
}
