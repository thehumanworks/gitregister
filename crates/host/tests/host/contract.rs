//! The cases that the real host and the fake answer alike, from one body each.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::time::{Duration, UNIX_EPOCH};

use register_host::fake::{Call, FakeHost};
use register_host::{
    DirEntry, EntryKind, Host, HostError, Locked, MAX_DIR_ENTRIES, Metadata, Output, Repo,
};

use crate::support::TempDir;
use crate::{host, take};

/// Runs `body` on both hosts, with a directory that is empty at the start.
fn on_both(body: fn(&mut dyn Host, &str)) {
    let dir = TempDir::new();
    body(&mut host("/"), dir.path().to_str().unwrap());
    let mut fake = FakeHost::new();
    fake.now = 1_766_000_000_000_000_000;
    fake.env.insert("HOME".to_string(), "/dev/null".to_string());
    fake.create_dir("/fake").unwrap();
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

// REQ-NFR-008: a file of any size is looked at without reading more of it than was asked for.
#[test]
fn the_start_of_a_file_is_read() {
    on_both(|host, root| {
        let path = format!("{root}/file");
        host.write_file_atomic(&path, b"12345").unwrap();
        for (limit, expected) in [(0, ""), (3, "123"), (5, "12345"), (u64::MAX, "12345")] {
            let start = host.read_start(&path, limit).unwrap();
            assert_eq!(start, expected.as_bytes(), "{limit}");
        }
        let missing = host.read_start(&format!("{root}/none"), 5).unwrap_err();
        assert!(missing.is_not_found());
        assert_eq!(
            host.read_start(root, 5),
            Err(HostError::NotAFile {
                path: root.to_string()
            })
        );
    });
}

// REQ-CAPTURE-008: the first event that is set aside goes to a directory that nobody has made yet.
#[test]
fn a_file_is_renamed_into_a_new_directory() {
    on_both(|host, root| {
        let (from, to) = (format!("{root}/one"), format!("{root}/new/one"));
        host.write_file_atomic(&from, b"x").unwrap();
        host.rename(&from, &to).unwrap();
        assert_eq!(host.read_file(&to, 9).unwrap(), b"x");
        assert!(host.read_file(&from, 9).unwrap_err().is_not_found());
        let missing = host.rename(&from, &format!("{root}/other/one"));
        assert!(missing.unwrap_err().is_not_found());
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
        assert_eq!(host.create_unsynced(&path, b"other"), Ok(false));
        assert_eq!(host.read_file(&path, 9).unwrap(), b"");

        let event = format!("{root}/events/1");
        assert_eq!(host.create_unsynced(&event, b"event"), Ok(true));
        assert_eq!(host.create_unsynced(&event, b"other"), Ok(false));
        assert_eq!(host.read_file(&event, 9).unwrap(), b"event");
        assert_eq!(
            host.create_unsynced(&format!("{root}/deep"), b""),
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

// REQ-PRIV-004, REQ-CAPTURE-009: several files get their names when all of them are written, and otherwise none does.
#[test]
fn several_files_are_created_together_or_not_at_all() {
    on_both(|host, root| {
        let at = |name: &str| format!("{root}/events/{name}");
        let files = [(at("1"), &b"one"[..]), (at("2"), b""), (at("3"), b"three")];
        assert_eq!(host.create_all_unsynced(&files), Ok(vec![true; 3]));
        for (path, bytes) in &files {
            assert_eq!(host.read_file(path, 9).unwrap(), *bytes);
        }
        let files = [(at("4"), &b"four"[..]), (at("1"), b"x"), (at("5"), b"five")];
        assert_eq!(
            host.create_all_unsynced(&files),
            Ok(vec![true, false, true])
        );
        assert_eq!(host.read_file(&at("1"), 9).unwrap(), b"one");

        // The last one cannot be written, because a file is where its directory would be.
        let files = [
            (at("6"), &b"six"[..]),
            (at("7"), b"seven"),
            (at("1/x"), b"x"),
        ];
        assert!(host.create_all_unsynced(&files).is_err());
        for name in ["6", "7"] {
            assert!(host.read_file(&at(name), 9).unwrap_err().is_not_found());
        }
        assert_eq!(host.create_all_unsynced(&[]), Ok(vec![]));
    });
}

// REQ-CAPTURE-009: a hook's own ways of writing do what the others do.
#[test]
fn a_write_of_a_hook_is_whole_and_replaces_only_what_is_there() {
    on_both(|host, root| {
        let event = format!("{root}/events/1");
        assert_eq!(host.create_unsynced(&event, b"event"), Ok(true));
        assert_eq!(host.create_unsynced(&event, b"other"), Ok(false));
        assert_eq!(host.read_file(&event, 9).unwrap(), b"event");

        host.replace_unsynced(&event, b"new").unwrap();
        assert_eq!(host.read_file(&event, 9).unwrap(), b"new");
        // The one of the drain also creates.
        let state = format!("{root}/state/facts/1");
        for text in [&b"first"[..], b"", b"x"] {
            host.write_unsynced(&state, text).unwrap();
            assert_eq!(host.read_file(&state, 9).unwrap(), text);
        }
        assert!(host.write_unsynced(&format!("{root}/state"), b"x").is_err());
        let nothing = format!("{root}/events/2");
        let refused = host.replace_unsynced(&nothing, b"x").unwrap_err();
        assert!(refused.is_not_found(), "{refused:?}");
        assert!(host.metadata(&nothing).unwrap_err().is_not_found());
        let directory = format!("{root}/events");
        let refused = Err(HostError::NotAFile {
            path: directory.clone(),
        });
        assert_eq!(host.replace_unsynced(&directory, b"x"), refused);
        assert_eq!(host.list_dir(&directory).unwrap().entries.len(), 1);
    });
}

// REQ-INST-001, REQ-INST-002: a file of somebody else is replaced only while it is what was read before.
#[test]
fn a_file_is_exchanged_only_for_the_content_that_was_read() {
    on_both_with_links(|host, root| {
        let path = format!("{root}/deep/file");
        assert_eq!(host.exchange(&path, Some(b""), b"x", 0o755), Ok(false));
        assert!(host.metadata(&path).unwrap_err().is_not_found());
        assert_eq!(host.exchange(&path, None, b"one", 0o755), Ok(true));
        assert_eq!(host.read_file(&path, 9).unwrap(), b"one");
        assert_eq!(host.metadata(&path).unwrap().mode, 0o755);

        // Somebody was faster, or changed it: as long as before, shorter and longer.
        assert_eq!(host.exchange(&path, None, b"x", 0o600), Ok(false));
        for old in [&b"two"[..], b"on", b"one!", b""] {
            assert_eq!(host.exchange(&path, Some(old), b"x", 0o600), Ok(false));
        }
        assert_eq!(host.read_file(&path, 9).unwrap(), b"one");
        assert_eq!(host.metadata(&path).unwrap().mode, 0o755);
        assert_eq!(host.exchange(&path, Some(b"one"), b"", 0o640), Ok(true));
        assert_eq!(host.read_file(&path, 9).unwrap(), b"");
        assert_eq!(host.metadata(&path).unwrap().mode, 0o640);

        // Nothing goes through a link, or into the place of a directory.
        let deep = format!("{root}/deep");
        assert_eq!(host.exchange(&deep, None, b"x", 0o600), Ok(false));
        assert_eq!(host.list_dir(&deep).unwrap().entries.len(), 1);
        for link in ["link", "broken"].map(|name| format!("{root}/{name}")) {
            for old in [None, Some(&b""[..])] {
                assert_eq!(host.exchange(&link, old, b"x", 0o600), Ok(false), "{link}");
            }
            assert_eq!(host.metadata(&link).unwrap().kind, EntryKind::Link);
        }
    });
}

// REQ-INST-004, REQ-CAPTURE-008: the bits of a file change where it is, and only while it is what was read before.
#[test]
fn the_mode_of_a_file_is_set_only_for_the_content_that_was_read() {
    on_both_with_links(|host, root| {
        let path = format!("{root}/deep/file");
        assert_eq!(host.set_mode(&path, b"", 0o644), Ok(false));
        assert!(host.metadata(&path).unwrap_err().is_not_found());
        assert_eq!(host.exchange(&path, None, b"one", 0o755), Ok(true));
        for old in [&b"two"[..], b"on", b"one!", b""] {
            assert_eq!(host.set_mode(&path, old, 0o644), Ok(false));
        }
        assert_eq!(host.metadata(&path).unwrap().mode, 0o755);
        assert_eq!(host.set_mode(&path, b"one", 0o644), Ok(true));
        assert_eq!(host.metadata(&path).unwrap().mode, 0o644);
        assert_eq!(host.read_file(&path, 9).unwrap(), b"one");

        assert_eq!(
            host.set_mode(&format!("{root}/deep"), b"", 0o600),
            Ok(false)
        );
        for link in ["link", "broken"].map(|name| format!("{root}/{name}")) {
            assert_eq!(host.set_mode(&link, b"", 0o600), Ok(false), "{link}");
        }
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

// REQ-STORE-007, REQ-SYNC-008. Repair must know if a sync already
// removed the marker, even when the two try to remove it together.
#[test]
fn only_the_first_removal_takes_a_marker() {
    on_both(|host, root| {
        let path = format!("{root}/event");
        assert_eq!(host.remove_if_present(&path), Ok(false));
        assert_eq!(host.exchange(&path, None, b"pushed", 0o600), Ok(true));
        assert_eq!(host.remove_if_present(&path), Ok(true));
        assert_eq!(host.remove_if_present(&path), Ok(false));
        assert_eq!(host.remove_file(&path), Ok(()));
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
        let deep = format!("{root}/deep");
        for (path, mode, size, kind) in [
            (file, 0o600, 1, EntryKind::File),
            (deep, 0o700, 0, EntryKind::Dir),
        ] {
            let metadata = host.metadata(&path).unwrap();
            assert_eq!(metadata.mode, mode, "{path}");
            assert_eq!((metadata.size, metadata.kind), (size, kind), "{path}");
            assert!(is_between(before, metadata.modified, host.now()));
            assert_eq!(host.target_metadata(&path), Ok(metadata));
        }
        let none = format!("{root}/none");
        assert!(host.metadata(&none).unwrap_err().is_not_found());
        assert!(host.target_metadata(&none).unwrap_err().is_not_found());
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
        size: 1,
        kind: EntryKind::File,
    };
    assert_eq!(real.metadata(&file), Ok(set));
    for link in [&link, &dangling] {
        let own = fs::symlink_metadata(link).unwrap().permissions().mode() & 0o7777;
        let metadata = real.metadata(link).unwrap();
        assert_eq!(metadata.mode, own);
        assert_eq!((metadata.size, metadata.kind), (0, EntryKind::Link));
        assert!(is_between(before, metadata.modified, real.now()));
    }
    assert_eq!(real.target_metadata(&link), Ok(set), "of what it leads to");
    assert!(real.target_metadata(&dangling).unwrap_err().is_not_found());
    let old = UNIX_EPOCH - Duration::from_secs(1);
    open.set_modified(old).unwrap();
    assert_eq!(real.metadata(&file).unwrap().modified, 0, "before 1970");

    let mut fake = FakeHost::new();
    fake.metadata.insert("/link".to_string(), set);
    assert_eq!(fake.metadata("/link"), Ok(set));
}

/// Runs `body` on both hosts, with the files `real/file` and `real/deep/x`, a link `link` to `real` and one, `broken`, to
/// nothing.
fn on_both_with_links(body: fn(&mut dyn Host, &str)) {
    let dir = TempDir::new();
    let root = dir.path().to_str().unwrap();
    let mut fake = FakeHost::new();
    for (host, root) in [
        (&mut host("/") as &mut dyn Host, root),
        (&mut fake, "/fake"),
    ] {
        for name in ["file", "deep/x"] {
            let path = format!("{root}/real/{name}");
            host.write_file_atomic(&path, name.as_bytes()).unwrap();
        }
    }
    for (name, target) in [("link", "real"), ("broken", "none")] {
        symlink(dir.at(target), dir.at(name)).unwrap();
        let link = (format!("/fake/{name}"), format!("/fake/{target}"));
        fake.links.extend([link]);
    }
    body(&mut host("/"), root);
    body(&mut fake, "/fake");
}

// REQ-CAPTURE-005: two names of one directory are compared by what they lead to.
#[test]
fn a_path_is_made_absolute_and_links_are_resolved() {
    on_both_with_links(|host, root| {
        for (path, expected) in [
            ("a/b", "/a/b"),
            ("/a//b/", "/a/b"),
            ("/a/./b/../c", "/a/c"),
            ("/../..", "/"),
            (".", "/"),
        ] {
            assert_eq!(host.absolute(path).as_deref(), Ok(expected), "{path}");
        }
        for (name, expected) in [
            ("real/deep", "real/deep"),
            ("link", "real"),
            ("link/deep", "real/deep"),
            ("link/file", "real/file"),
        ] {
            let resolved = host.resolve(&format!("{root}/{name}"));
            assert_eq!(resolved, Ok(format!("{root}/{expected}")), "{name}");
        }
        for name in ["none", "broken", "link/none"] {
            let error = host.resolve(&format!("{root}/{name}")).unwrap_err();
            assert!(error.is_not_found(), "{name}: {error}");
        }
    });
}

// REQ-PRIV-004: a link says where it led also when nothing is there any more.
#[test]
fn a_link_is_read_without_its_target() {
    on_both_with_links(|host, root| {
        for name in ["link", "broken"] {
            let target = host.read_link(&format!("{root}/{name}")).unwrap();
            assert!(!target.is_empty() && !target.contains(name), "{target}");
        }
        assert!(host.read_link(&format!("{root}/real")).is_err());
        assert!(host.read_link(&format!("{root}/link/file")).is_err());
        let missing = host.read_link(&format!("{root}/none")).unwrap_err();
        assert!(missing.is_not_found());
    });
    let dir = TempDir::new();
    std::os::unix::fs::symlink("../a/./b", dir.at("link")).unwrap();
    let found = host(dir.path()).read_link("link");
    assert_eq!(found.as_deref(), Ok("../a/./b"));
}

// REQ-CAPTURE-005
#[test]
fn a_relative_path_starts_at_the_directory_of_the_host() {
    let dir = TempDir::new();
    let host = host(dir.path());
    assert_eq!(host.absolute("a/../b"), Ok(dir.at("b")));
    assert_eq!(
        host.absolute("."),
        Ok(dir.at("").trim_end_matches('/').to_string())
    );
}

// REQ-NFR-008: links are seen as links by what looks, and followed by what reads.
#[test]
fn a_link_is_followed_where_that_is_said() {
    on_both_with_links(|host, root| {
        let at = |name: &str| format!("{root}/{name}");
        assert_eq!(host.read_file(&at("link/file"), 9).unwrap(), b"file");
        assert_eq!(host.metadata(&at("link")).unwrap().kind, EntryKind::Link);
        let target = host.target_metadata(&at("link")).unwrap();
        assert_eq!(target, host.metadata(&at("real")).unwrap());
        let listing = host.list_dir(root).unwrap();
        let entries = [
            entry("broken", EntryKind::Link, 0),
            entry("link", EntryKind::Link, 0),
            entry("real", EntryKind::Dir, 0),
        ];
        assert_eq!(listing.entries, entries);
        let below = [
            entry("deep", EntryKind::Dir, 0),
            entry("file", EntryKind::File, 4),
        ];
        assert_eq!(host.list_dir(&at("link")).unwrap().entries, below);
    });
}

// REQ-QUERY-009: names are looked at one by one, so that a caller can count some and stop.
#[test]
fn the_entries_of_a_directory_are_shown_until_it_is_enough() {
    on_both_with_links(|host, root| {
        let mut seen = Vec::new();
        host.visit_dir(root, &mut |name, kind| {
            seen.push((name.unwrap().to_string(), kind));
            true
        })
        .unwrap();
        seen.sort_by(|a, b| a.0.cmp(&b.0));
        let expected = [
            ("broken".to_string(), EntryKind::Link),
            ("link".to_string(), EntryKind::Link),
            ("real".to_string(), EntryKind::Dir),
        ];
        assert_eq!(seen, expected);
        let mut shown = 0;
        host.visit_dir(root, &mut |_, _| {
            shown += 1;
            shown < 2
        })
        .unwrap();
        assert_eq!(shown, 2);
        let missing = host.visit_dir(&format!("{root}/none"), &mut |_, _| true);
        assert!(missing.unwrap_err().is_not_found());
    });
}

// REQ-CAPTURE-008: a directory without a name that is not UTF-8 stays as it is, and nothing is made for them.
#[test]
fn only_names_that_are_not_utf8_are_moved() {
    on_both(|host, root| {
        host.write_file_atomic(&format!("{root}/events/a"), b"x")
            .unwrap();
        let (events, aside) = (format!("{root}/events"), format!("{root}/aside"));
        assert_eq!(host.move_unnamed(&events, &aside), Ok(0));
        assert_eq!(host.read_file(&format!("{events}/a"), 9), Ok(b"x".to_vec()));
        assert!(host.metadata(&aside).unwrap_err().is_not_found());
    });
    let mut fake = FakeHost::new();
    fake.write_file_atomic("/events/a", b"x").unwrap();
    fake.unnamed.insert("/events".to_string(), 3);
    let mut seen = Vec::new();
    fake.visit_dir("/events", &mut |name, _| {
        seen.push(name.map(str::to_string));
        seen.len() < 4
    })
    .unwrap();
    assert_eq!(seen, [None, None, None, Some("a".to_string())]);
    assert_eq!(fake.list_dir("/events").unwrap().not_utf8, 3);
    assert_eq!(fake.move_unnamed("/events", "/events/failed"), Ok(3));
    assert_eq!(fake.unnamed["/events/failed"], 3);
    assert_eq!(fake.move_unnamed("/events", "/events/failed"), Ok(0));
    assert_eq!(fake.unnamed.len(), 1);
    // A call moves as many as are listed at most.
    fake.unnamed
        .insert("/many".to_string(), MAX_DIR_ENTRIES + 2);
    for moved in [MAX_DIR_ENTRIES, 2, 0] {
        assert_eq!(fake.move_unnamed("/many", "/aside"), Ok(moved));
    }
    assert_eq!(fake.unnamed["/aside"], MAX_DIR_ENTRIES + 2);
    assert_eq!(fake.move_unnamed("/none", "/other"), Ok(0));
    assert!(!fake.unnamed.contains_key("/other"));
}

// REQ-INST-003: a question about the lock changes nothing.
#[test]
fn a_probe_of_a_lock_does_not_create_or_keep_it() {
    on_both(|host, root| {
        let lock = format!("{root}/lock");
        assert_eq!(host.probe_lock(&lock), Ok(None));
        assert!(host.metadata(&lock).unwrap_err().is_not_found());
        assert_eq!(host.try_lock(&lock), Ok(Locked::Held));
        assert_eq!(host.probe_lock(&lock), Ok(Some(Locked::Busy)));
        host.unlock(&lock).unwrap();
        take(host, &lock);
        host.unlock(&lock).unwrap();
        crate::wait_until("a free lock", || {
            host.probe_lock(&lock) == Ok(Some(Locked::Held))
        });
        take(host, &lock);
    });
}

// REQ-INST-004: neither a lock nor a line makes the directory again that somebody deleted a moment ago. The fake says so
// too, or a test of a caller that relies on the directory would pass.
#[test]
fn a_lock_and_a_line_make_no_directory() {
    on_both(|host, root| {
        host.write_file_atomic(&format!("{root}/file"), b"x")
            .unwrap();
        for (directory, expected) in [
            ("gone", ErrorKind::NotFound),
            ("gone/deep", ErrorKind::NotFound),
            ("file", ErrorKind::NotADirectory),
            ("file/deep", ErrorKind::NotADirectory),
        ] {
            let path = format!("{root}/{directory}/name");
            for (name, refused) in [
                ("lock", host.try_lock(&path).map(drop)),
                ("append to", host.append(&path, b"x\n")),
            ] {
                let Err(HostError::Io {
                    operation, kind, ..
                }) = refused
                else {
                    panic!("{path}: {refused:?}");
                };
                assert_eq!((operation, kind), (name, expected), "{path}");
            }
        }
        let gone = host.metadata(&format!("{root}/gone")).unwrap_err();
        assert!(gone.is_not_found());
        // Where the directory is there, both work.
        host.write_file_atomic(&format!("{root}/gone/deep/x"), b"")
            .unwrap();
        let (lock, log) = (format!("{root}/gone/lock"), format!("{root}/gone/log"));
        assert_eq!(host.try_lock(&lock), Ok(Locked::Held));
        assert_eq!(host.append(&log, b"x\n"), Ok(()));
    });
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
    assert_eq!(fake.probe_lock("/lock"), Ok(Some(Locked::Unsupported)));
}

// REQ-STORE-007: what the fake can do to a caller: a request for a lock that fails, and another process in between.
#[test]
fn the_fake_fails_a_lock_and_lets_another_process_act_at_a_chosen_call() {
    let mut fake = FakeHost::new();
    fake.lock_errors.push_back(ErrorKind::OutOfMemory);
    let error = fake.try_lock("/lock").unwrap_err();
    assert_eq!(error.to_string(), "Cannot lock \"/lock\": out of memory.");
    assert_eq!(fake.try_lock("/lock"), Ok(Locked::Held), "the next one");
    fake.lock_errors.push_back(ErrorKind::OutOfMemory);
    assert_eq!(fake.probe_lock("/other"), Ok(None), "nothing to ask for");
    assert_eq!(fake.probe_lock("/lock"), Err(error));
    assert_eq!(fake.probe_lock("/lock"), Ok(Some(Locked::Busy)));

    fake.calls = 2;
    fake.append("/file", b"old").unwrap();
    let old = Metadata {
        mode: 0o600,
        modified: 1,
        size: 3,
        kind: EntryKind::File,
    };
    fake.metadata.insert("/file".to_string(), old);
    fake.now = 9;
    assert_eq!(fake.calls, 3);
    fake.meanwhile = Some((5, "/file".to_string(), b"new".to_vec()));
    assert_eq!(fake.metadata("/file"), Ok(old));
    assert_eq!(fake.metadata("/file").unwrap().modified, 9);
    assert_eq!(fake.file("/file"), Some(&b"new"[..]));
    assert_eq!((fake.calls, &fake.meanwhile), (5, &None));
}

// REQ-NFR-008: a directory with as many entries as are listed is listed whole, and one more is refused. The real one is
// tested with a limit that is given to it.
#[test]
fn the_fake_lists_as_many_entries_as_the_real_one() {
    let mut fake = FakeHost::new();
    fake.create_dir("/many").unwrap();
    for number in 0..MAX_DIR_ENTRIES {
        fake.append(&format!("/many/{number}"), b"").unwrap();
    }
    assert_eq!(
        fake.list_dir("/many").unwrap().entries.len(),
        MAX_DIR_ENTRIES
    );
    fake.append("/many/x", b"").unwrap();
    let refused = HostError::TooManyEntries {
        path: "/many".to_string(),
        limit: MAX_DIR_ENTRIES,
    };
    assert_eq!(fake.list_dir("/many"), Err(refused));
}

// REQ-CAPTURE-009, REQ-STORE-007. A state replacement needs the drain's own directory, not the target's.
// model: Announce.WhoWritesHasSeenWhatIsThere
#[test]
fn only_a_drain_that_still_has_its_directory_can_replace_a_state_file() {
    on_both(|host, root| {
        let mine = format!("{root}/state/drains/first");
        let target = format!("{root}/state/sessions/one");
        assert!(host.create_directory(&mine).unwrap());
        assert!(!host.create_directory(&mine).unwrap());
        host.write_from(&mine, &target, b"first").unwrap();
        assert_eq!(host.read_file(&target, 9).unwrap(), b"first");
        assert!(host.list_dir(&mine).unwrap().entries.is_empty());
        host.remove_dir(&mine).unwrap();
        host.write_unsynced(&target, b"later").unwrap();
        assert!(
            host.write_from(&mine, &target, b"earlier")
                .unwrap_err()
                .is_not_found()
        );
        assert!(host.metadata(&mine).unwrap_err().is_not_found());
        assert_eq!(host.read_file(&target, 9).unwrap(), b"later");
        let absent = format!("{root}/missing/target");
        assert!(
            host.write_from(&mine, &absent, b"x")
                .unwrap_err()
                .is_not_found()
        );
        assert!(
            host.metadata(&format!("{root}/missing"))
                .unwrap_err()
                .is_not_found()
        );
    });
}
