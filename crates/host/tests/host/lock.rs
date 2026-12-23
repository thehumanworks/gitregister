//! The lock of the store is one of the operating system (DECISIONS D26).

use register_host::{Host, Locked};

use crate::support::TempDir;
use crate::{child, host};

// REQ-STORE-007
#[test]
fn a_second_host_waits_for_the_first() {
    let dir = TempDir::new();
    let path = dir.at("register/lock");
    let (mut one, mut two) = (host("/"), host("/"));
    assert_eq!(one.try_lock(&path), Ok(Locked::Held));
    assert_eq!(two.try_lock(&path), Ok(Locked::Busy));
    assert_eq!(two.unlock(&path), Ok(()), "not its lock");
    assert_eq!(two.try_lock(&path), Ok(Locked::Busy));
    one.unlock(&path).unwrap();
    assert_eq!(two.try_lock(&path), Ok(Locked::Held));
    assert_eq!(one.try_lock(&path), Ok(Locked::Busy));
    drop(two);
    assert_eq!(one.try_lock(&path), Ok(Locked::Held));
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
    one.spawn_detached(&["-c", "echo x > \"$0\"; sleep 5", &dir.at("started")])
        .unwrap();
    while !std::fs::exists(dir.at("started")).unwrap() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    drop(one);
    assert_eq!(host("/").try_lock(&path), Ok(Locked::Held));
}

// REQ-STORE-007: macOS refuses to lock a pipe, with the error that a filesystem without locks gives.
// Linux locks a pipe like a file; there the unit tests of `files` show how the refusal is read.
#[cfg(target_os = "macos")]
#[test]
fn a_file_that_cannot_be_locked_is_unsupported() {
    use std::os::fd::AsRawFd;
    let (_reader, writer) = std::io::pipe().unwrap();
    let path = format!("/dev/fd/{}", writer.as_raw_fd());
    assert_eq!(host("/").try_lock(&path), Ok(Locked::Unsupported));
}
