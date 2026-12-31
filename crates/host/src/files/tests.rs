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
    let waited: &mut dyn FnMut(Duration) = &mut |_| {};
    let locked = request(patience, waits.then_some(waited), || {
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

// REQ-INST-005: whoever waits for a lock is told how long, bit by bit: after each request that found it busy and that another
// one follows. A command says from this that it waits (ARCHITECTURE section 7.5).
#[test]
fn the_time_of_a_wait_is_counted() {
    let mut bits: Vec<Duration> = Vec::new();
    let mut count = |time| bits.push(time);
    let mut made = 0;
    let start = Instant::now();
    let locked = request(Duration::MAX, Some(&mut count), || {
        made += 1;
        match made {
            4 => Ok(()),
            _ => Err(TryLockError::WouldBlock),
        }
    });
    let all = start.elapsed();
    assert_eq!((locked.unwrap(), bits.len()), (Locked::Held, 3));
    // The first request waited for nobody. Before each other one there was a pause, and the last one was not found busy.
    let sum: Duration = bits.iter().sum();
    assert!(bits[1] >= PAUSE && bits[2] >= PAUSE, "{bits:?}");
    assert!(sum >= PAUSE * 2 && sum + PAUSE <= all, "{sum:?} of {all:?}");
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

// REQ-STORE-007: what no listing shows does not keep a directory there, and nothing else goes with it.
#[test]
fn a_directory_goes_with_the_temporary_files_in_it_and_with_nothing_else() {
    let dir = Dir::new();
    let own = dir.0.join("own");
    let temporary = own.join(unique_name(TEMPORARY));
    fs::create_dir(&own).unwrap();
    fs::write(&temporary, "").unwrap();
    fs::write(own.join("other"), "").unwrap();
    let failed = remove_dir(&own).unwrap_err();
    assert_eq!(failed.kind(), ErrorKind::DirectoryNotEmpty);
    assert!(fs::exists(own.join("other")).unwrap() && fs::exists(&temporary).unwrap());
    fs::remove_file(own.join("other")).unwrap();
    remove_dir(&own).unwrap();
    remove_dir(&own).unwrap();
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

// REQ-STORE-007, REQ-INST-004: the file went, and another has its name, between the opening and the lock. The lock on the
// file that went keeps nobody away, so it is the other one that counts.
#[test]
fn a_lock_counts_only_on_the_file_that_has_the_name() {
    let dir = Dir::new();
    let at = dir.0.join("lock");
    let asked = Cell::new(0);
    let replace = |times: usize| {
        asked.set(asked.get() + 1);
        if asked.get() <= times {
            // The new one is made first, so that it cannot get the number of the old one.
            fs::write(dir.0.join("new"), "").unwrap();
            fs::rename(dir.0.join("new"), &at).unwrap();
        }
    };
    for (times, expected) in [(0, 1), (1, 2), (2, 3), (9, 3)] {
        asked.set(0);
        let (file, locked) = open_and_lock(&at, |_| {
            replace(times);
            Ok(Locked::Held)
        })
        .unwrap();
        assert_eq!((locked, asked.get()), (Locked::Held, expected), "{times}");
        // A system that has another number each time has a lock all the same.
        let (mine, there) = (file.metadata().unwrap(), fs::metadata(&at).unwrap());
        assert_eq!(mine.ino() == there.ino(), times < 9, "{times}");
    }
    // Nothing is made sure of for a lock that this one does not have.
    for answer in [Locked::Busy, Locked::Unsupported] {
        asked.set(0);
        let (_, locked) = open_and_lock(&at, |_| {
            replace(1);
            Ok(answer)
        })
        .unwrap();
        assert_eq!((locked, asked.get()), (answer, 1));
    }

    // The directory went with the file, and stays away.
    let below = dir.0.join("register");
    fs::create_dir(&below).unwrap();
    let gone = open_and_lock(&below.join("lock"), |_| {
        fs::remove_dir_all(&below).unwrap();
        Ok(Locked::Held)
    });
    assert_eq!(gone.unwrap_err().kind(), ErrorKind::NotFound);
    assert!(!fs::exists(&below).unwrap());
    // A link to a file has the lock of that file.
    std::os::unix::fs::symlink("lock", dir.0.join("link")).unwrap();
    asked.set(0);
    let locked = open_and_lock(&dir.0.join("link"), |_| {
        replace(0);
        Ok(Locked::Held)
    });
    assert_eq!((locked.unwrap().1, asked.get()), (Locked::Held, 1));
}

// REQ-INST-004, REQ-STORE-007: a register that goes while several files are written for it stays away. None of them makes a
// directory, the first as little as those after it, and of what was written nothing is left.
#[test]
fn files_that_are_created_together_make_no_directory() {
    let dir = Dir::new();
    let (there, gone) = (dir.0.join("1"), dir.0.join("register/events/2"));
    for paths in [[&there, &gone], [&gone, &there]] {
        let files = paths.map(|path| (path.clone(), &b"x"[..]));
        let created = create_all_unsynced(&files);
        assert_eq!(created.unwrap_err().kind(), ErrorKind::NotFound);
        assert_eq!(dir.names(), [""; 0]);
    }
}

// REQ-INST-004: a file with a second name, perhaps the hook of another repository, keeps its bits under both. The change is
// made to the file itself, and nothing is written beside it.
#[test]
fn the_mode_of_a_file_with_two_names_stays() {
    let dir = Dir::new();
    let (one, two) = (dir.0.join("one"), dir.0.join("two"));
    fs::write(&one, "x").unwrap();
    fs::set_permissions(&one, fs::Permissions::from_mode(0o755)).unwrap();
    fs::hard_link(&one, &two).unwrap();
    let mode = || fs::metadata(&one).unwrap().mode() & 0o777;
    assert!(!set_mode(&one, b"x", 0o644).unwrap());
    assert_eq!(mode(), 0o755);
    fs::remove_file(&two).unwrap();
    let before = fs::metadata(&one).unwrap().ino();
    // Nor through a link, whose own size is that of its text.
    std::os::unix::fs::symlink("one", &two).unwrap();
    for old in [&b"x"[..], b"one"] {
        assert!(!set_mode(&two, old, 0o644).unwrap());
    }
    assert_eq!(mode(), 0o755);
    fs::remove_file(&two).unwrap();
    assert!(set_mode(&one, b"x", 0o644).unwrap());
    assert_eq!((mode(), fs::metadata(&one).unwrap().ino()), (0o644, before));
    assert_eq!(dir.names(), ["one"]);

    // What is no file is not opened: a pipe would keep whoever does so waiting.
    let _socket = std::os::unix::net::UnixListener::bind(&two).unwrap();
    assert!(!set_mode(&two, b"", 0o644).unwrap());
}

// REQ-CAPTURE-009, REQ-STORE-007, D85: both writers opened the shared lock probe before the file system told
// either of them that it has no locks. Both give the probe up, and publish through separate, exclusive names.
#[test]
fn two_writers_that_find_no_locks_can_both_finish() {
    let dir = Dir::new();
    let at = dir.0.join("event");
    use std::sync::mpsc::{Receiver, Sender, channel};
    for _ in 0..200 {
        std::thread::scope(|scope| {
            let write = |name: &str, arrived: Sender<()>, other: Receiver<()>| {
                let own = Temporary::open(&at, |_| {
                    arrived.send(()).unwrap();
                    other
                        .recv_timeout(std::time::Duration::from_secs(30))
                        .unwrap();
                    Ok(Locked::Unsupported)
                })
                .unwrap();
                let filled = own.fill(name.as_bytes(), |_| Ok(())).unwrap();
                let target = dir.0.join(name);
                assert!(create(filled, &target).unwrap());
                assert_eq!(fs::read(&target).unwrap(), name.as_bytes());
                fs::remove_file(target).unwrap();
            };
            let (a, from_a) = channel();
            let (b, from_b) = channel();
            let other = scope.spawn(move || write("first", a, from_b));
            write("second", b, from_a);
            other.join().unwrap();
        });
        assert!(dir.names().is_empty());
    }
}

// REQ-CAPTURE-009. A process ID comes again after the earlier writer died. None of those files is ours.
#[test]
fn a_killed_writer_cannot_take_the_name_of_the_next_one() {
    let dir = Dir::new();
    let previous = unique_name(TEMPORARY);
    let (prefix, count) = previous.rsplit_once('.').unwrap();
    let after = count.parse::<u64>().unwrap() + 1;
    for n in after..after + 32 {
        fs::write(dir.0.join(format!("{prefix}.{n}")), b"old").unwrap();
    }
    let target = dir.0.join("event");
    let own = Temporary::write_apart(&target, b"new").unwrap();
    assert!(create(own, &target).unwrap());
    assert_eq!(fs::read(&target).unwrap(), b"new");
    for n in after..after + 32 {
        assert_eq!(
            fs::read(dir.0.join(format!("{prefix}.{n}"))).unwrap(),
            b"old"
        );
    }
}

// REQ-STORE-007, REQ-NFR-006. The importer gets an open private file at its beginning,
// with no name at which a second writer could open it or find the transcript.
#[test]
fn an_import_has_no_name_and_preserves_every_byte() {
    let dir = Dir::new();
    let input = [0, 1, 2, 255, 0, 3].repeat(50_000);
    let mut open = import_input(&dir.0, &input).unwrap();
    assert!(dir.names().is_empty());
    let info = open.metadata().unwrap();
    assert!(info.is_file());
    assert_eq!(info.mode() & 0o777, 0o600);
    assert_eq!(info.nlink(), 0);
    let mut got = vec![];
    open.read_to_end(&mut got).unwrap();
    assert_eq!(got, input);
    let missing = dir.0.join("absent");
    assert_eq!(
        import_input(&missing, &input).unwrap_err().kind(),
        ErrorKind::NotFound
    );
    assert!(dir.names().is_empty());
}

// REQ-SKILL-002
// model: Skills.PublishedWhole
// model: Skills.NoReplacement
#[test]
fn an_interrupted_install_leaves_no_partial_skill() {
    for stopped in 0..=4 {
        let dir = Dir::new();
        let path = dir.0.join("SKILL.md");
        let complete = b"first version\n";
        let mut stage = Temporary::open_apart(&path).unwrap();
        if stopped >= 1 {
            stage.file.write_all(&complete[..5]).unwrap();
        }
        if stopped >= 2 {
            stage.file.write_all(&complete[5..]).unwrap();
        }
        if stopped >= 3 {
            flush(&stage.file).unwrap();
        }
        if stopped == 4 {
            assert!(link(&stage, &path).unwrap());
        }
        let leftover = stage.path.clone();
        drop(stage);
        let before = fs::read(&leftover).unwrap();
        assert_eq!(path.exists(), stopped == 4);
        let next = b"newer version\n";
        let count = flushes();
        assert_eq!(create_user_file(&path, next).unwrap(), stopped != 4);
        assert_eq!(flushes(), count + 1);
        assert_eq!(fs::read(&leftover).unwrap(), before);
        assert_eq!(
            fs::read(&path).unwrap(),
            if stopped == 4 { complete } else { next }
        );
    }
}
