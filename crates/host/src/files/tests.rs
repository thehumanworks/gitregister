use std::cell::Cell;
use std::io::{Read, repeat};
use std::os::unix::ffi::{OsStrExt, OsStringExt};

use super::*;

thread_local! {
    /// How often a test has waited for the disk.
    pub(super) static FLUSHES: Cell<usize> = const { Cell::new(0) };
}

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

fn failure(code: i32) -> io::Result<Locked> {
    answer(Err(TryLockError::Error(io::Error::from_raw_os_error(code))))
}

// REQ-STORE-007, DECISIONS D35: only "not supported" means that there are no locks. The numbers are those of macOS and of
// Linux: an interrupted call, a broken disk, no memory, a wrong argument, and no lock record left (77 and 37).
#[test]
fn only_a_system_that_says_so_has_no_locks() {
    let unsupported = if cfg!(target_vendor = "apple") {
        [45, 102, 78]
    } else {
        [95, 95, 38]
    };
    for code in unsupported {
        assert_eq!(failure(code).unwrap(), Locked::Unsupported, "{code}");
    }
    let no_records = if cfg!(target_vendor = "apple") {
        77
    } else {
        37
    };
    for code in [4, 5, 12, 22, no_records] {
        let error = failure(code).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(code));
    }
    if !cfg!(target_vendor = "apple") {
        assert!(failure(45).is_err(), "another error there");
    }
    assert_eq!(answer(Err(TryLockError::WouldBlock)).unwrap(), Locked::Busy);
    assert_eq!(answer(Ok(())).unwrap(), Locked::Held);
}

/// Requests that are answered like this in turn, the last one for ever, and how many were made.
fn requests(
    patience: Duration,
    waits: bool,
    answers: &[fn() -> Result<(), TryLockError>],
) -> (io::Result<Locked>, usize) {
    let mut made = 0;
    let locked = request(patience, waits, || {
        made += 1;
        answers[(made - 1).min(answers.len() - 1)]()
    });
    (locked, made)
}

// REQ-STORE-007, DECISIONS D35
#[test]
fn an_interrupted_request_for_a_lock_is_made_again_and_no_other_failure_is() {
    let interrupted = || Err(TryLockError::Error(ErrorKind::Interrupted.into()));
    let broken = || Err(TryLockError::Error(ErrorKind::OutOfMemory.into()));
    let busy = || Err(TryLockError::WouldBlock);
    let long = Duration::MAX;
    for waits in [false, true] {
        let (locked, made) = requests(long, waits, &[interrupted, interrupted, || Ok(())]);
        assert_eq!((locked.unwrap(), made), (Locked::Held, 3));
        let (locked, made) = requests(long, waits, &[broken]);
        assert_eq!(locked.unwrap_err().kind(), ErrorKind::OutOfMemory);
        assert_eq!(made, 1);
        // It ends all the same, and not before its time. On a busy machine that can be over after the first request, so it
        // gets more until there was a second one.
        let mut patience = Duration::from_millis(20);
        loop {
            let start = Instant::now();
            let (locked, made) = requests(patience, waits, &[interrupted]);
            assert_eq!(locked.unwrap_err().kind(), ErrorKind::Interrupted);
            assert!(start.elapsed() > patience);
            if made > 1 {
                break;
            }
            patience *= 2;
        }
    }
    // Whoever has the lock is only waited for when that was asked for.
    let (locked, made) = requests(long, false, &[busy]);
    assert_eq!((locked.unwrap(), made), (Locked::Busy, 1));
    let (locked, made) = requests(long, true, &[busy, busy, || Ok(())]);
    assert_eq!((locked.unwrap(), made), (Locked::Held, 3));
}

// REQ-STORE-007, DECISIONS D35: an event is written also when nothing can be locked. The file that another writer may
// have the lock on stays, and the next writer takes it over.
#[test]
fn a_writer_whose_lock_fails_has_its_own_name_and_removes_nothing() {
    let dir = Dir::new();
    let target = dir.0.join("event");
    let other = Temporary::open(&target, |file| lock_within(PATIENCE, file)).unwrap();
    let failing = |_: &File| Err(ErrorKind::OutOfMemory.into());
    let mine = Temporary::open(&target, failing).unwrap();
    assert_ne!(mine.path, other.path);
    assert!(fs::exists(&other.path).unwrap());
    mine.remove();
    drop(other);
    write_atomic(&target, b"x").unwrap();
    assert_eq!(dir.names(), ["event"]);
}

// REQ-STORE-007: without locks two writers must not share a temporary file.
#[test]
fn without_locks_every_writer_has_its_own_temporary_file() {
    let dir = Dir::new();
    let target = dir.0.join("state");
    let open = || Temporary::open(&target, |_| Ok(Locked::Unsupported)).unwrap();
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
