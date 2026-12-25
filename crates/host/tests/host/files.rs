//! What only real files show: interruption, concurrency, modes, and things that are not files.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::time::Duration;

use register_host::{EntryKind, Host, HostError};

use crate::support::TempDir;
use crate::{child, host};

const TEMPORARY: &str = ".gitregister.tmp";

/// Every name in the directory, also those that a listing leaves out.
fn names(dir: &TempDir) -> Vec<String> {
    let entries = fs::read_dir(dir.path()).unwrap();
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

// REQ-STORE-007: a real process that is killed while it replaces a file.
#[test]
fn a_writer_that_is_killed_leaves_the_old_content_or_the_new() {
    let dir = TempDir::new();
    let path = dir.at("state");
    let old = vec![b'o'; child::WRITTEN];
    let mut left = 0;
    let mut round = 0;
    // On a busy machine many kills can come between two writes. Then there are more of them.
    while round < 25 || (left == 0 && round < 1000) {
        // Not written by the code under test. What an earlier round left stays, for this writer to deal with.
        fs::write(&path, &old).unwrap();
        // The writer of this round says itself when it begins.
        let writer = child::start("write", &path);
        std::thread::sleep(Duration::from_millis(round % 25));
        child::kill(writer);
        round += 1;
        let bytes = fs::read(&path).expect("the file is there at every moment");
        assert_eq!(bytes.len(), child::WRITTEN);
        assert!(b"oab".contains(&bytes[0]));
        assert!(bytes.iter().all(|byte| *byte == bytes[0]));
        left += usize::from(names(&dir).contains(&TEMPORARY.to_string()));
        assert!(names(&dir).len() <= 2, "leftovers pile up");
    }
    assert!(left > 0, "no writer was killed while it wrote");
    host("/").write_file_atomic(&path, b"after").unwrap();
    assert_eq!(names(&dir), ["state"]);
    assert_eq!(fs::read(&path).unwrap(), b"after");
}

// REQ-STORE-007: killed between the two names of a finished file. The leftover must not be emptied.
#[test]
fn a_leftover_that_is_a_finished_file_is_not_damaged() {
    let dir = TempDir::new();
    fs::write(dir.at("event"), "finished").unwrap();
    fs::hard_link(dir.at("event"), dir.at(TEMPORARY)).unwrap();
    assert_eq!(
        host("/").create_unsynced(&dir.at("next"), b"next"),
        Ok(true)
    );
    assert_eq!(fs::read(dir.at("event")).unwrap(), b"finished");
    assert_eq!(fs::read(dir.at("next")).unwrap(), b"next");
    assert_eq!(names(&dir), ["event", "next"]);
}

// REQ-STORE-007
#[test]
fn a_failed_write_leaves_the_old_content_and_no_temporary_file() {
    let dir = TempDir::new();
    let mut host = host("/");
    fs::create_dir_all(dir.at("taken/x")).unwrap();
    let error = host.write_file_atomic(&dir.at("taken"), b"x").unwrap_err();
    assert!(error.to_string().contains("taken"), "{error}");
    assert_eq!(names(&dir), ["taken"]);

    // A directory that cannot be written to. The superuser can, so there this shows nothing.
    fs::write(dir.at("taken/file"), "old").unwrap();
    fs::set_permissions(dir.at("taken"), fs::Permissions::from_mode(0o500)).unwrap();
    if host
        .write_file_atomic(&dir.at("taken/file"), b"new")
        .is_err()
    {
        assert_eq!(fs::read(dir.at("taken/file")).unwrap(), b"old");
    }
    fs::set_permissions(dir.at("taken"), fs::Permissions::from_mode(0o700)).unwrap();
}

// REQ-NFR-003, REQ-STORE-007: files that are created together leave no other file, and none waits for the lock of another.
#[test]
fn files_that_are_created_together_wait_for_nobody() {
    let dir = TempDir::new();
    let paths: Vec<String> = (0..8).map(|number| dir.at(&format!("{number}"))).collect();
    let files: Vec<(String, &[u8])> = paths.iter().map(|path| (path.clone(), &b"x"[..])).collect();
    let start = std::time::Instant::now();
    assert_eq!(host("/").create_all_unsynced(&files), Ok(vec![true; 8]));
    // One file that waits for another does so for 250 ms.
    assert!(start.elapsed().as_millis() < 7 * 250);
    assert_eq!(names(&dir).len(), 8);

    let refused = [
        (dir.at("8"), &b"x"[..]),
        (dir.at("9"), b"x"),
        (dir.at("0/x"), b"x"),
    ];
    assert!(host("/").create_all_unsynced(&refused).is_err());
    assert_eq!(names(&dir).len(), 8);
}

// REQ-STORE-007: two hooks can choose one name. Exactly one of them has it.
#[test]
fn one_of_many_exclusive_writers_wins_and_its_content_is_whole() {
    let dir = TempDir::new();
    for round in 0..10 {
        let path = dir.at(&format!("event-{round}"));
        let won: Vec<u8> = std::thread::scope(|scope| {
            let write = |byte: u8| {
                let path = &path;
                scope.spawn(move || {
                    let created = host("/").create_unsynced(path, &[byte; 5000]);
                    created.unwrap().then_some(byte)
                })
            };
            let threads: Vec<_> = (0..8).map(write).collect();
            threads
                .into_iter()
                .filter_map(|t| t.join().unwrap())
                .collect()
        });
        assert_eq!(won.len(), 1);
        assert_eq!(fs::read(&path).unwrap(), [won[0]; 5000]);
    }
    assert_eq!(names(&dir).len(), 10);
}

// REQ-STORE-007
#[test]
fn writers_of_one_file_do_not_mix_their_contents() {
    let dir = TempDir::new();
    let path = dir.at("state");
    std::thread::scope(|scope| {
        for byte in 0..8u8 {
            let path = &path;
            scope.spawn(move || {
                for _ in 0..5 {
                    let bytes = vec![byte; 50_000 + usize::from(byte)];
                    host("/").write_file_atomic(path, &bytes).unwrap();
                    let read = host("/").read_file(path, u64::MAX).unwrap();
                    assert_eq!(read, vec![read[0]; 50_000 + usize::from(read[0])]);
                }
            });
        }
    });
    assert_eq!(names(&dir), ["state"]);
}

// REQ-NFR-006: what is written may come from a transcript.
#[test]
fn new_files_and_directories_are_for_their_owner_only() {
    let dir = TempDir::new();
    let mut host = host(dir.path());
    host.write_file_atomic("a/b/state", b"").unwrap();
    host.create_unsynced("a/event", b"").unwrap();
    host.append("a/log", b"").unwrap();
    host.try_lock("a/lock").unwrap();
    for (path, expected) in [
        ("a", 0o700),
        ("a/b", 0o700),
        ("a/b/state", 0o600),
        ("a/event", 0o600),
        ("a/log", 0o600),
        ("a/lock", 0o600),
    ] {
        let mode = fs::metadata(dir.at(path)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, expected, "{path}");
    }
}

// REQ-INST-004: when the register was deleted a moment ago, neither the lock nor a line in the log makes it again.
#[test]
fn a_lock_and_a_line_need_a_directory_that_is_there() {
    let dir = TempDir::new();
    let mut host = host(dir.path());
    assert!(host.try_lock("gone/lock").unwrap_err().is_not_found());
    assert!(host.append("gone/log", b"x\n").unwrap_err().is_not_found());
    assert_eq!(names(&dir), [""; 0]);
}

// REQ-NFR-008: a path from outside can name something that never ends or never answers.
#[test]
fn only_regular_files_are_read() {
    let dir = TempDir::new();
    let pipe = dir.at("pipe");
    let made = host("/").run("mkfifo", &[&pipe], b"").unwrap();
    assert_eq!(made.status, 0);
    for path in [pipe, "/dev/zero".to_string()] {
        let not_a_file = || HostError::NotAFile { path: path.clone() };
        let read = host("/").read_file(&path, 10);
        assert_eq!(read.unwrap_err(), not_a_file());
        assert_eq!(host("/").probe_lock(&path), Err(not_a_file()));
    }
    assert!(host("/").read_file("a\0b", 10).is_err());
}

// REQ-NFR-008
#[test]
fn a_listing_does_not_follow_links_and_leaves_out_the_temporary_file() {
    let dir = TempDir::new();
    symlink("/", dir.at("link")).unwrap();
    symlink("/nowhere", dir.at("broken")).unwrap();
    fs::write(dir.at(TEMPORARY), "x").unwrap();
    fs::write(dir.at(".gitregister.tmp.7.1"), "x").unwrap();
    let listing = host(dir.path()).list_dir(".").unwrap();
    let kinds: Vec<_> = listing
        .entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.kind, entry.size))
        .collect();
    let link = EntryKind::Link;
    assert_eq!(kinds, [("broken", link, 0), ("link", link, 0)]);
}

// REQ-NFR-008: a register can come with somebody else's repository, with a link where the next writer writes first.
#[test]
fn a_link_with_the_name_of_the_temporary_file_is_not_written_through() {
    let dir = TempDir::new();
    fs::create_dir(dir.at("inside")).unwrap();
    fs::write(dir.at("target"), "theirs").unwrap();
    for target in ["target", "none"] {
        for name in ["written", "created"] {
            symlink(dir.at(target), dir.at("inside/.gitregister.tmp")).unwrap();
            let path = dir.at(&format!("inside/{name}"));
            match name {
                "written" => host("/").write_file_atomic(&path, b"ours").unwrap(),
                _ => assert!(host("/").create_unsynced(&path, b"ours").unwrap()),
            }
            assert_eq!(fs::read(&path).unwrap(), b"ours");
            fs::remove_file(&path).unwrap();
        }
    }
    assert_eq!(fs::read(dir.at("target")).unwrap(), b"theirs");
    assert_eq!(names(&dir), ["inside", "target"]);
    assert_eq!(fs::read_dir(dir.at("inside")).unwrap().count(), 0);
}

// REQ-NFR-008: the name is made on Linux only; the filesystem of macOS refuses it.
#[cfg(target_os = "linux")]
#[test]
fn names_that_are_not_utf8_are_counted() {
    use std::os::unix::ffi::OsStrExt;
    let dir = TempDir::new();
    let name = std::ffi::OsStr::from_bytes(b"\xff");
    fs::write(dir.path().join(name), "x").unwrap();
    fs::write(dir.at("a"), "x").unwrap();
    let listing = host("/").list_dir(dir.path().to_str().unwrap()).unwrap();
    assert_eq!((listing.entries.len(), listing.not_utf8), (1, 1));
}

// REQ-CAPTURE-008: such a file can be moved away all the same, and keeps its name.
#[cfg(target_os = "linux")]
#[test]
fn names_that_are_not_utf8_can_be_moved() {
    use std::os::unix::ffi::OsStrExt;
    let dir = TempDir::new();
    let name = std::ffi::OsStr::from_bytes(b"\xff");
    fs::write(dir.path().join(name), "x").unwrap();
    fs::write(dir.at("a"), "x").unwrap();
    let mut host = host("/");
    let aside = dir.at("failed");
    assert_eq!(host.move_unnamed(&dir.at(""), &aside), Ok(1));
    assert_eq!(host.move_unnamed(&dir.at(""), &aside), Ok(0));
    assert_eq!(
        fs::read(dir.path().join("failed").join(name)).unwrap(),
        b"x"
    );
    assert!(dir.path().join("a").exists());
}

// REQ-NFR-006: an error is shown to people and must not carry what was in a file, nor raw control bytes.
#[test]
fn an_error_names_the_path_and_never_the_content() {
    let dir = TempDir::new();
    let mut host = host("/");
    let path = dir.at("se\x1b[2Jcret");
    host.write_file_atomic(&path, b"PRIVATE CONTENT").unwrap();
    let errors = [
        host.read_file(&path, 3).unwrap_err(),
        host.append(&format!("{path}/x"), b"PRIVATE").unwrap_err(),
        host.write_file_atomic(&format!("{path}/x"), b"PRIVATE")
            .unwrap_err(),
        host.create_unsynced(&format!("{path}/x"), b"PRIVATE")
            .unwrap_err(),
    ];
    for error in errors {
        let (shown, all) = (error.to_string(), format!("{error:?}"));
        assert!(shown.contains("cret") && !shown.contains('\x1b'), "{shown}");
        assert!(!all.contains("PRIVATE"), "{all}");
    }
}

// REQ-INST-002: a file that somebody keeps elsewhere and links to is not cut off from there.
#[test]
fn an_exchange_does_not_go_through_a_link_and_leaves_no_temporary_file() {
    let dir = TempDir::new();
    let mut host = host(dir.path());
    fs::write(dir.at("real"), "old").unwrap();
    std::os::unix::fs::symlink("real", dir.at("link")).unwrap();
    assert_eq!(
        host.exchange("link", Some(b"old"), b"new", 0o644),
        Ok(false)
    );
    assert_eq!(host.exchange("link", None, b"new", 0o644), Ok(false));
    // A link is as long as the name in it, here as long as the content.
    fs::write(dir.at("abc"), "old").unwrap();
    symlink("abc", dir.at("same")).unwrap();
    let through = host.exchange("same", Some(b"old"), b"new", 0o644);
    assert_eq!(through, Ok(false));
    fs::remove_file(dir.at("same")).unwrap();
    fs::remove_file(dir.at("abc")).unwrap();
    assert_eq!(
        host.exchange("real", Some(b"other"), b"new", 0o644),
        Ok(false)
    );
    assert_eq!(names(&dir), ["link", "real"]);
    assert_eq!(fs::read(dir.at("real")).unwrap(), b"old");
    assert_eq!(host.exchange("real", Some(b"old"), b"new", 0o777), Ok(true));
    // The mode is the one that was asked for, whatever the umask of the process is.
    let mode = fs::metadata(dir.at("real")).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o777);
    assert_eq!(names(&dir), ["link", "real"]);
}

// REQ-INST-001: the hooks get the path of the program that runs.
#[test]
fn the_host_knows_the_path_of_its_program() {
    assert_eq!(host("/").own_path().as_deref(), Some("/bin/sh"));
}

// REQ-INST-001: of many programs that read the same file, one replaces it.
#[test]
fn of_many_that_create_a_file_by_exchange_one_does() {
    let dir = TempDir::new();
    for round in 0..10 {
        let path = dir.at(&format!("hook{round}"));
        let done: usize = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8u8)
                .map(|n| {
                    let path = &path;
                    scope.spawn(move || host("/").exchange(path, None, &[n; 100], 0o755))
                })
                .collect();
            let results = threads.into_iter().map(|thread| thread.join().unwrap());
            results.filter(|result| *result == Ok(true)).count()
        });
        assert_eq!(done, 1);
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.len() == 100 && bytes.iter().all(|byte| *byte == bytes[0]));
    }
}

// REQ-LINK-005, REQ-STORE-004: the message of a commit in a repository that a group shares stays the group's.
#[test]
fn a_replaced_file_keeps_its_mode() {
    let dir = TempDir::new();
    let mut host = host(dir.path());
    let file = dir.at("message");
    for mode in [0o644, 0o664, 0o600, 0o666] {
        fs::write(&file, "old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        host.replace_unsynced("message", b"new").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"new");
        let after = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(after & 0o7777, mode, "{mode:o}");
        assert_eq!(names(&dir), ["message"]);
    }

    // What a link leads to is not replaced, and the link neither.
    std::os::unix::fs::symlink(&file, dir.at("link")).unwrap();
    assert!(host.replace_unsynced("link", b"x").is_err());
    assert!(fs::symlink_metadata(dir.at("link")).unwrap().is_symlink());
    assert_eq!(fs::read(&file).unwrap(), b"new");
}
