//! The cases that the real host and the fake answer alike, from one body each.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::time::{Duration, UNIX_EPOCH};

use register_host::fake::{Call, FakeHost};
use register_host::{DirEntry, EntryKind, Host, HostError, Locked, Metadata, Output, Repo};

use crate::support::TempDir;
use crate::{host, take};

/// Runs `body` on both hosts, with a directory that is empty at the start.
fn on_both(body: fn(&mut dyn Host, &str)) {
    let dir = TempDir::new();
    body(&mut host("/"), dir.path().to_str().unwrap());
    let mut fake = FakeHost::new();
    fake.now = 1_766_000_000_000_000_000;
    fake.env.insert("HOME".to_string(), "/dev/null".to_string());
    body(&mut fake, "/fake");
}

fn entry(name: &str, kind: EntryKind, size: u64) -> DirEntry {
    let name = name.to_string();
    DirEntry { name, kind, size }
}

// REQ-NFR-008: a size is checked before the content is used.
#[test]
fn a_file_is_read_up_to_its_limit() {
    on_both(|host, root| {
        let path = format!("{root}/file");
        host.write_file_atomic(&path, b"12345").unwrap();
        assert_eq!(host.read_file(&path, 5).unwrap(), b"12345");
        assert_eq!(host.read_file(&path, u64::MAX).unwrap(), b"12345");
        assert_eq!(
            host.read_file(&path, 4),
            Err(HostError::FileTooLarge {
                path: path.clone(),
                limit: 4
            })
        );
        let missing = host.read_file(&format!("{root}/none"), 5).unwrap_err();
        assert!(missing.is_not_found());
        assert_eq!(
            host.read_file(root, 5),
            Err(HostError::NotAFile {
                path: root.to_string()
            })
        );
    });
}

// REQ-STORE-007
#[test]
fn a_write_replaces_and_an_exclusive_one_does_not() {
    on_both(|host, root| {
        let path = format!("{root}/deep/er/file");
        host.write_file_atomic(&path, b"first").unwrap();
        host.write_file_atomic(&path, b"").unwrap();
        assert_eq!(host.read_file(&path, 9).unwrap(), b"");
        assert_eq!(host.create_exclusive(&path, b"other"), Ok(false));
        assert_eq!(host.read_file(&path, 9).unwrap(), b"");

        let event = format!("{root}/events/1");
        assert_eq!(host.create_exclusive(&event, b"event"), Ok(true));
        assert_eq!(host.create_exclusive(&event, b"other"), Ok(false));
        assert_eq!(host.read_file(&event, 9).unwrap(), b"event");
        assert_eq!(
            host.create_exclusive(&format!("{root}/deep"), b""),
            Ok(false)
        );

        // A file cannot take the place of a directory, and the failure leaves both alone.
        let deep = format!("{root}/deep");
        assert!(host.write_file_atomic(&deep, b"x").is_err());
        assert!(host.rename(&event, &deep).is_err());
        assert_eq!(host.read_file(&event, 9).unwrap(), b"event");
        assert!(host.write_file_atomic(&format!("{event}/x"), b"x").is_err());
    });
}

// REQ-STORE-007
#[test]
fn files_are_appended_to_renamed_and_removed() {
    on_both(|host, root| {
        let (log, old) = (format!("{root}/log"), format!("{root}/log.1"));
        host.append(&log, b"one\n").unwrap();
        host.append(&log, b"two\n").unwrap();
        assert_eq!(host.read_file(&log, 99).unwrap(), b"one\ntwo\n");
        host.append(&old, b"older\n").unwrap();
        host.rename(&log, &old).unwrap();
        assert_eq!(host.read_file(&old, 99).unwrap(), b"one\ntwo\n");
        assert!(host.read_file(&log, 99).unwrap_err().is_not_found());
        assert!(host.rename(&log, &old).unwrap_err().is_not_found());
        assert_eq!(host.remove_file(&old), Ok(()));
        assert_eq!(host.remove_file(&old), Ok(()));
        assert!(host.read_file(&old, 99).unwrap_err().is_not_found());
    });
}

// REQ-STORE-007: only a directory that is empty goes.
#[test]
fn a_directory_is_removed_when_it_is_empty() {
    on_both(|host, root| {
        let (dir, file) = (format!("{root}/deep/er"), format!("{root}/deep/er/file"));
        host.write_file_atomic(&file, b"x").unwrap();
        let of_kind = |removed: Result<(), HostError>| match removed {
            Err(HostError::Io { kind, .. }) => Some(kind),
            Err(_) => None,
            Ok(()) => None,
        };
        for path in [&dir, &format!("{root}/deep")] {
            let kind = of_kind(host.remove_dir(path));
            assert_eq!(kind, Some(ErrorKind::DirectoryNotEmpty), "{path}");
        }
        let kind = of_kind(host.remove_dir(&file));
        assert_eq!(kind, Some(ErrorKind::NotADirectory));
        assert_eq!(host.read_file(&file, 9).unwrap(), b"x");
        host.remove_file(&file).unwrap();
        assert_eq!(host.remove_dir(&dir), Ok(()));
        assert_eq!(host.remove_dir(&dir), Ok(()), "it is not there");
        assert!(host.list_dir(&dir).unwrap_err().is_not_found());
        assert_eq!(host.list_dir(&format!("{root}/deep")).unwrap().entries, []);
    });
}

// REQ-NFR-008
#[test]
fn a_listing_is_in_byte_order_with_kinds_and_sizes() {
    on_both(|host, root| {
        for (name, text) in [
            ("b", "22"),
            ("a-1", ""),
            ("a/x", "1"),
            ("C", "333"),
            ("é", "1"),
        ] {
            let path = format!("{root}/{name}");
            host.write_file_atomic(&path, text.as_bytes()).unwrap();
        }
        let listing = host.list_dir(root).unwrap();
        assert_eq!(listing.not_utf8, 0);
        assert_eq!(
            listing.entries,
            [
                entry("C", EntryKind::File, 3),
                entry("a", EntryKind::Dir, 0),
                entry("a-1", EntryKind::File, 0),
                entry("b", EntryKind::File, 2),
                entry("é", EntryKind::File, 1),
            ]
        );
        host.remove_file(&format!("{root}/a/x")).unwrap();
        assert_eq!(host.list_dir(&format!("{root}/a")).unwrap().entries, []);
        let missing = host.list_dir(&format!("{root}/none")).unwrap_err();
        assert!(missing.is_not_found());
    });
}

/// Whether a file was changed in this time. The clock of a filesystem can be a little behind; a second is plenty.
fn is_between(before: u64, modified: u64, after: u64) -> bool {
    (before - 1_000_000_000..=after).contains(&modified)
}

// REQ-INST-003: what `doctor` needs about `register/`, and the time.
#[test]
fn metadata_is_that_of_the_path_itself() {
    on_both(|host, root| {
        let file = format!("{root}/deep/file");
        let before = host.now();
        host.write_file_atomic(&file, b"x").unwrap();
        for (path, mode) in [(file, 0o600), (format!("{root}/deep"), 0o700)] {
            let metadata = host.metadata(&path).unwrap();
            assert_eq!(metadata.mode, mode, "{path}");
            assert!(is_between(before, metadata.modified, host.now()));
        }
        let missing = host.metadata(&format!("{root}/none")).unwrap_err();
        assert!(missing.is_not_found());
    });

    // The trait makes no links and sets no modes or times, so here each host is prepared in its own way.
    let dir = TempDir::new();
    let mut real = host("/");
    let before = real.now();
    let (file, link, dangling) = (dir.at("file"), dir.at("link"), dir.at("dangling"));
    fs::write(&file, "x").unwrap();
    let time = UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_000);
    let open = fs::File::open(&file).unwrap();
    open.set_modified(time).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o604)).unwrap();
    symlink(&file, &link).unwrap();
    symlink(dir.at("none"), &dangling).unwrap();
    let set = Metadata {
        mode: 0o604,
        modified: 1_700_000_000_123_456_000,
    };
    assert_eq!(real.metadata(&file), Ok(set));
    for link in [&link, &dangling] {
        let own = fs::symlink_metadata(link).unwrap().permissions().mode() & 0o7777;
        let metadata = real.metadata(link).unwrap();
        assert_eq!(metadata.mode, own);
        assert!(is_between(before, metadata.modified, real.now()));
    }
    let old = UNIX_EPOCH - Duration::from_secs(1);
    open.set_modified(old).unwrap();
    assert_eq!(real.metadata(&file).unwrap().modified, 0, "before 1970");

    let mut fake = FakeHost::new();
    fake.metadata.insert("/link".to_string(), set);
    assert_eq!(fake.metadata("/link"), Ok(set));
}

// REQ-STORE-007
#[test]
fn a_lock_is_held_until_it_is_released() {
    on_both(|host, root| {
        let (lock, other) = (format!("{root}/lock"), format!("{root}/other"));
        assert_eq!(host.try_lock(&lock), Ok(Locked::Held));
        assert_eq!(host.try_lock(&lock), Ok(Locked::Busy));
        assert_eq!(host.try_lock(&other), Ok(Locked::Held));
        assert_eq!(host.unlock(&lock), Ok(()));
        assert_eq!(host.unlock(&lock), Ok(()));
        assert_eq!(host.try_lock(&other), Ok(Locked::Busy));
        assert_eq!(host.read_file(&lock, 0), Ok(Vec::new()), "the file stays");
        take(host, &lock);
        assert_eq!(host.try_lock(&lock), Ok(Locked::Busy));
    });
}

// REQ-STORE-007
#[test]
fn the_clock_counts_nanoseconds_and_the_environment_is_the_given_one() {
    on_both(|host, _| {
        let seconds = host.now() / 1_000_000_000;
        assert!((1_700_000_000..10_000_000_000).contains(&seconds));
        assert_eq!(host.env("HOME").as_deref(), Some("/dev/null"));
        assert_eq!(host.env("CARGO_MANIFEST_DIR"), None);
    });
}

// REQ-STORE-007: what only the fake can do.
#[test]
fn the_fake_answers_expected_calls_in_order_and_remembers_others() {
    let mut fake = FakeHost::new();
    let output = |text: &str| Output {
        status: 0,
        stdout: text.into(),
        stderr: Vec::new(),
    };
    fake.expect(Call::git(Repo::Store, &["a"], b"in"), Ok(output("1")));
    fake.expect(Call::run("ps", &["-p"], b""), Ok(output("2")));

    assert!(fake.run("ps", &["-p"], b"").is_err(), "too early");
    assert!(fake.git(Repo::Code, &["rev-parse"], b"in").is_err());
    assert_eq!(fake.git(Repo::Store, &["a"], b"in"), Ok(output("1")));
    assert_eq!(fake.missing(), 1);
    assert_eq!(fake.run("ps", &["-p"], b""), Ok(output("2")));
    assert_eq!(fake.missing(), 0);
    assert!(fake.run("ps", &["-p"], b"").is_err(), "one answer each");
    assert_eq!(fake.unexpected().len(), 3);
    assert_eq!(
        fake.unexpected()[1],
        Call::git(Repo::Code, &["rev-parse"], b"in")
    );

    fake.spawn_detached(&["drain"]).unwrap();
    assert_eq!(fake.spawned, [["drain"]]);
    fake.locked_elsewhere.insert("/lock".to_string());
    assert_eq!(fake.try_lock("/lock"), Ok(Locked::Busy));
    fake.without_locks = true;
    assert_eq!(fake.try_lock("/lock"), Ok(Locked::Unsupported));
}
