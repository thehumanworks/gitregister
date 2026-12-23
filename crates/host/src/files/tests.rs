use std::io::{Read, repeat};
use std::os::unix::ffi::{OsStrExt, OsStringExt};

use super::*;

/// A directory of its own for one test, removed at the end.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let dir = std::env::temp_dir().join(unique_name("gitregister-unit"));
        create_dir(&dir).unwrap();
        Dir(dir)
    }

    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.0).unwrap();
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// REQ-NFR-008: a file can grow after its size was looked at.
#[test]
fn reading_stops_at_the_limit_whatever_the_size_was_before() {
    assert_eq!(
        read_limited(repeat(7).take(10), 10).unwrap(),
        Some(vec![7; 10])
    );
    assert_eq!(read_limited(repeat(7).take(11), 10).unwrap(), None);
    assert_eq!(read_limited(repeat(7), 0).unwrap(), None);
    assert_eq!(read_limited(repeat(7), 1000).unwrap(), None);
    assert_eq!(read_limited(io::empty(), 0).unwrap(), Some(Vec::new()));
    assert_eq!(read_limited(&b"ab"[..], u64::MAX).unwrap().unwrap(), b"ab");
}

// REQ-STORE-007, DECISIONS D26: the numbers that macOS and Linux give for "no locks here".
#[test]
fn every_refusal_to_lock_an_open_file_means_unsupported() {
    for code in [22, 37, 45, 77, 95] {
        let refusal = TryLockError::Error(io::Error::from_raw_os_error(code));
        assert_eq!(answer(Err(refusal)), Locked::Unsupported, "{code}");
    }
    assert_eq!(answer(Err(TryLockError::WouldBlock)), Locked::Busy);
    assert_eq!(answer(Ok(())), Locked::Held);
}

// REQ-STORE-007: without locks two writers must not share a temporary file.
#[test]
fn without_locks_every_writer_has_its_own_temporary_file() {
    let dir = Dir::new();
    let target = dir.0.join("state");
    let open = || Temporary::open(&target, |_| Locked::Unsupported).unwrap();
    let (one, two) = (open(), open());
    assert_ne!(one.path, two.path);
    for temporary in [&one, &two] {
        let name = temporary.path.file_name().unwrap();
        assert!(name.as_bytes().starts_with(TEMPORARY.as_bytes()));
        temporary.remove();
    }
    assert_eq!(dir.names(), [""; 0]);
}

// REQ-STORE-007: a writer that is stopped, or a slow disk, must not make the others fail.
#[test]
fn a_writer_that_waited_long_enough_uses_a_name_of_its_own() {
    let dir = Dir::new();
    let target = dir.0.join("state");
    let other = Temporary::open(&target, |file| lock_within(PATIENCE, file)).unwrap();
    let start = Instant::now();
    write_atomic(&target, b"mine").unwrap();
    assert!(start.elapsed() >= PATIENCE);
    assert_eq!(fs::read(&target).unwrap(), b"mine");
    assert_eq!(dir.names(), [TEMPORARY, "state"], "its own name is gone");
    drop(other);
    write_atomic(&target, b"again").unwrap();
    assert_eq!(dir.names(), ["state"]);
}

// REQ-NFR-008
#[test]
fn a_directory_with_too_many_entries_is_not_listed() {
    let dir = Dir::new();
    for name in ["a", "b", "c"] {
        fs::write(dir.0.join(name), "").unwrap();
    }
    assert_eq!(list(&dir.0, "dir", 3).unwrap().entries.len(), 3);
    let (path, limit) = ("dir".to_string(), 2);
    let error = list(&dir.0, "dir", 2).unwrap_err();
    assert_eq!(error, HostError::TooManyEntries { path, limit });
}

// REQ-NFR-008: made up, because the filesystem of macOS refuses such a name.
#[test]
fn names_that_are_not_utf8_are_counted() {
    let found = [&b"b"[..], b"\xff", b"a", b"a\xc3"];
    let found = found.map(|name| (OsString::from_vec(name.to_vec()), EntryKind::File, 1));
    let listing = arrange(found.to_vec());
    let names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!((names, listing.not_utf8), (vec!["a", "b"], 2));
}
