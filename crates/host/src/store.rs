//! Creating the store: a private bare repository inside the Git directory of the code repository.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::environment::{Environment, store_options};
use crate::files::{LOCK_TRIES, create_dir, is_same, lock_and_count, lock_within, unique_name};
use crate::process::capture;
use crate::{GitVersion, HostError, Layout, Locked};

/// How long to wait for another process that creates the store.
const PATIENCE: Duration = Duration::from_secs(10);

/// The start of the names under which a store is built before it gets its own.
const UNFINISHED: &str = "store.git.new";

/// From here on `git init` can be told how to keep refs. Before, there is only one way.
const REF_FORMAT: GitVersion = GitVersion {
    major: 2,
    minor: 45,
};

/// True when the store is there. It gets its name only when it is complete.
pub(crate) fn exists(layout: &Layout) -> bool {
    Path::new(&layout.store()).join("HEAD").is_file()
}

/// How far a deletion of the register is, for a test that stops it there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// It has opened the directory, and asks for the lock on it.
    Waits,
    /// The directory is empty and still there. It comes here once more each time that somebody has put something there.
    Emptied,
}

/// Creates the store unless it is there. True when this call created it. `waited` is given the time that this waits for
/// others, bit by bit.
pub(crate) fn ensure(
    git: &Path,
    layout: &Layout,
    environment: &Environment,
    waited: &mut dyn FnMut(Duration),
) -> Result<bool, HostError> {
    let register = layout.register();
    let is_whole = exists(layout);
    if is_whole && unfinished(&register).is_empty() {
        return Ok(false);
    }
    let failed = |operation| HostError::io(operation, &register);

    // The lock on the directory itself keeps two creators apart, so that one cannot take the other's
    // unfinished store for a leftover. It is not `register/lock`, which the caller may hold.
    let patience = if is_whole { Duration::ZERO } else { PATIENCE };
    let lock = |file: &File| lock_and_count(patience, file, waited);
    let (_directory, locked) = create_and_lock(&register, lock)?;
    match locked {
        // Left by creators that were killed. Best effort: the Git of a killed creator can still be at
        // work, and then the next call takes away what it leaves.
        Ok(Locked::Held) => {
            for path in unfinished(&register) {
                let _ = fs::remove_dir_all(path);
            }
        }
        Ok(Locked::Busy) if !is_whole => {
            return Err(failed("lock")(io::ErrorKind::WouldBlock.into()));
        }
        // Somebody else can get the lock, and would take what is built here for a leftover (DECISIONS D35).
        Err(error) if !is_whole => return Err(failed("lock")(error)),
        // Without locks the unique name and the rename are enough. Only leftovers stay.
        Ok(Locked::Busy | Locked::Unsupported) | Err(_) => {}
    }
    if exists(layout) {
        return Ok(false);
    }

    let unfinished = format!("{register}/{}", unique_name(UNFINISHED));
    let created = build(git, layout, environment, &unfinished).and_then(|()| {
        match fs::rename(&unfinished, layout.store()) {
            // Somebody without a lock was faster. A directory that is not empty is never replaced.
            Err(_) if exists(layout) => Ok(false),
            renamed => renamed
                .map(|()| true)
                .map_err(failed("create the store in")),
        }
    });
    if !matches!(created, Ok(true)) {
        let _ = fs::remove_dir_all(&unfinished);
    }
    created
}

/// A repository that has a part of the objects of the store and nothing else, for one question to Git (DECISIONS D96, point
/// 7). It has links to directories of the store, and goes when this is dropped. It has the kind of name that a store has
/// before it is complete, so the next creator removes one that a killed process left.
pub(crate) struct Part {
    path: String,
    /// Open for the lock on it: a creator does not take away what is here meanwhile.
    _register: File,
}

impl Part {
    /// One with the packs of the store, or one with its single objects.
    pub(crate) fn make(layout: &Layout, is_of_packs: bool) -> Result<Part, HostError> {
        let register = layout.register();
        let failed = |operation| HostError::io(operation, &register);
        let directory = File::open(&register).map_err(failed("open"))?;
        // On a filesystem without locks no creator removes anything.
        if lock_within(PATIENCE, &directory).map_err(failed("lock"))? == Locked::Busy {
            return Err(failed("lock")(io::ErrorKind::WouldBlock.into()));
        }
        let path = format!("{register}/{}", unique_name(UNFINISHED));
        // What has the name of a process with the number of this one is of one that has ended.
        let _ = fs::remove_dir_all(&path);
        let part = Part {
            path,
            _register: directory,
        };
        let filled = part.fill(&layout.store(), is_of_packs);
        filled.map_err(failed("link to the objects of the store in"))?;
        Ok(part)
    }

    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    fn fill(&self, store: &str, is_of_packs: bool) -> io::Result<()> {
        let (from, to) = (
            Path::new(store).join("objects"),
            Path::new(&self.path).join("objects"),
        );
        create_dir(&to)?;
        create_dir(&Path::new(&self.path).join("refs"))?;
        fs::write(format!("{}/HEAD", self.path), "ref: refs/heads/none\n")?;
        // It says which hash function the store has.
        fs::copy(format!("{store}/config"), format!("{}/config", self.path))?;
        for entry in fs::read_dir(&from)? {
            let entry = entry?;
            let name = entry.file_name();
            let is_wanted = match is_of_packs {
                true => name == "pack",
                false => name.to_str().is_some_and(is_fan),
            };
            if is_wanted && entry.file_type()?.is_dir() {
                symlink(entry.path(), to.join(name))?;
            }
        }
        Ok(())
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        // The links go and not what they lead to.
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Whether a directory with this name has single objects: the first two digits of their IDs.
pub(crate) fn is_fan(name: &str) -> bool {
    let is_digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    name.len() == 2 && name.bytes().all(is_digit)
}

/// Creates the directory of the register unless it is there, and locks it. A lock on one that a deletion took while this
/// waited keeps nobody away, so then there is another try. The first error is that of the directory, the second that of the
/// lock.
fn create_and_lock(
    register: &str,
    mut lock: impl FnMut(&File) -> io::Result<Locked>,
) -> Result<(File, io::Result<Locked>), HostError> {
    let failed = |operation| HostError::io(operation, register);
    let mut tries = 0;
    loop {
        tries += 1;
        create_dir(Path::new(register)).map_err(failed("create"))?;
        let directory = match File::open(register) {
            Err(error) if error.kind() == io::ErrorKind::NotFound && tries < LOCK_TRIES => continue,
            opened => opened.map_err(failed("open"))?,
        };
        let locked = lock(&directory);
        let counts = !matches!(locked, Ok(Locked::Held))
            || has_name(&directory, register).map_err(failed("look at"))?
            || tries == LOCK_TRIES;
        if counts {
            return Ok((directory, locked));
        }
    }
}

/// Removes the register with the store and everything else in it. The caller has the lock of the store, so nobody writes to
/// it. A hook takes no lock, and can put an event there until the directory is gone. `step` is called at each step.
/// `lock` is the open file of the lock that the caller has, if there are locks. `waited` is as for [`ensure`].
pub(crate) fn remove(
    layout: &Layout,
    lock: Option<&File>,
    step: &mut dyn FnMut(Removal),
    waited: &mut dyn FnMut(Duration),
) -> Result<(), HostError> {
    remove_by(layout, lock, step, waited, &|path| fs::metadata(path))
}

/// The same, where `look` says what is at a path.
fn remove_by(
    layout: &Layout,
    lock: Option<&File>,
    step: &mut dyn FnMut(Removal),
    waited: &mut dyn FnMut(Duration),
    look: &dyn Fn(&str) -> io::Result<fs::Metadata>,
) -> Result<(), HostError> {
    let register = layout.register();
    let failed = |operation| HostError::io(operation, &register);
    let directory = match File::open(&register) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        opened => opened.map_err(failed("open"))?,
    };
    step(Removal::Waits);
    // As in `ensure`: nobody creates a store in what is taken away here.
    match lock_and_count(PATIENCE, &directory, waited) {
        Ok(Locked::Held | Locked::Unsupported) => {}
        Ok(Locked::Busy) => return Err(failed("lock")(io::ErrorKind::WouldBlock.into())),
        Err(error) => return Err(failed("lock")(error)),
    }
    // Somebody else deleted it while this waited for one of the two locks. What has the name now is a register that was made
    // since, and nobody asked to delete that.
    let is_mine = still_has_name(&directory, || look(&register));
    let is_mine = is_mine.and_then(|is_mine| match lock {
        Some(lock) if is_mine => still_has_name(lock, || look(&layout.lock())),
        _ => Ok(is_mine),
    });
    if !is_mine.map_err(failed("look at"))? {
        return Ok(());
    }
    // In one step there is no store for anybody. If this process is killed now, the next `ensure` takes the rest away.
    let unfinished = format!("{register}/{}", unique_name(UNFINISHED));
    match fs::rename(layout.store(), unfinished) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        renamed => renamed.map_err(failed("remove the store in"))?,
    }
    let start = Instant::now();
    loop {
        let removed = empty(Path::new(&register)).and_then(|()| {
            step(Removal::Emptied);
            fs::remove_dir(&register)
        });
        match removed {
            // A hook that began before the store was gone has written its event.
            Err(error)
                if error.kind() == io::ErrorKind::DirectoryNotEmpty
                    && start.elapsed() < PATIENCE => {}
            // Somebody else who deletes it was faster.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            removed => return removed.map_err(failed("remove")),
        }
    }
}

/// Whether an open file or directory is still the one at `path`.
fn has_name(file: &File, path: &str) -> io::Result<bool> {
    is_same(&file.metadata()?, fs::metadata(path))
}

/// Whether an open file or directory still has its name, where `look` says what has the name now. Two looks that agree on
/// another number are needed for a no: on a file system without fixed numbers for its files each look shows another one, and
/// says nothing.
fn still_has_name(
    file: &File,
    mut look: impl FnMut() -> io::Result<fs::Metadata>,
) -> io::Result<bool> {
    let mine = file.metadata()?;
    let mut others = Vec::new();
    while others.len() < LOCK_TRIES {
        let there = match look() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            there => there?,
        };
        let other = (there.dev(), there.ino());
        if other == (mine.dev(), mine.ino()) {
            return Ok(true);
        }
        if others.contains(&other) {
            return Ok(false);
        }
        others.push(other);
    }
    Ok(true)
}

/// Removes what is in a directory. What goes meanwhile counts as removed.
fn empty(directory: &Path) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let removed = entry.file_type().and_then(|kind| match kind.is_dir() {
            true => fs::remove_dir_all(entry.path()),
            false => fs::remove_file(entry.path()),
        });
        match removed {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            removed => removed?,
        }
    }
    Ok(())
}

/// Makes a complete repository at `path`, down to the disk.
fn build(
    git: &Path,
    layout: &Layout,
    environment: &Environment,
    path: &str,
) -> Result<(), HostError> {
    let failed = HostError::io("create", path);
    create_dir(Path::new(path)).map_err(&failed)?;
    let mut command = Command::new(git);
    environment.for_store(&mut command);
    command
        .args(store_options(path))
        .args(["init", "--quiet", "--bare", "--template="])
        .arg(format!("--object-format={}", layout.object_format.as_str()))
        .current_dir(path);
    if layout.git_version >= REF_FORMAT {
        // What a killed Git leaves is looked for where refs are files (DECISIONS D31), whatever a later Git prefers.
        command.arg("--ref-format=files");
    }
    let output = capture(command, "git", b"")?;
    if output.status != 0 {
        return Err(HostError::GitFailed {
            operation: "init",
            status: output.status,
        });
    }
    // This directory is private until the rename, which publishes the complete store.
    let config = format!("{path}/config");
    let initial = fs::read(&config).map_err(&failed)?;
    if let Some(new) = crate::store_io::config::protected(&initial) {
        fs::write(config, new).map_err(&failed)?;
    }
    for entry in fs::read_dir(path).map_err(&failed)? {
        let file = entry.map_err(&failed)?.path();
        if file.is_file() {
            File::open(&file)
                .and_then(|file| file.sync_all())
                .map_err(&failed)?;
        }
    }
    Ok(())
}

/// The stores in `register` that are being built, or that were when their creator was killed.
fn unfinished(register: &str) -> Vec<PathBuf> {
    let entries = fs::read_dir(register).into_iter().flatten().flatten();
    entries
        .filter(|entry| {
            let name = entry.file_name();
            name.as_encoded_bytes().starts_with(UNFINISHED.as_bytes())
        })
        .map(|entry| entry.path())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use crate::ObjectFormat;

    use super::*;

    // REQ-STORE-007, REQ-INST-004: a deletion takes the directory while `init` waits for the lock on it. With the lock on a
    // directory that is gone it would build a store where the next deletion can take it away.
    #[test]
    fn a_lock_on_a_directory_that_went_is_none() {
        let name = unique_name("gitregister-test-ensure");
        let register = std::env::temp_dir().join(name);
        let register = register.to_str().unwrap();
        for (times, expected) in [(0, 1), (1, 2), (2, 3), (9, 3)] {
            let asked = Cell::new(0);
            let (directory, locked) = create_and_lock(register, |_| {
                asked.set(asked.get() + 1);
                if asked.get() <= times {
                    fs::remove_dir(register).unwrap();
                }
                Ok(Locked::Held)
            })
            .unwrap();
            assert_eq!((locked.unwrap(), asked.get()), (Locked::Held, expected));
            assert_eq!(has_name(&directory, register).unwrap(), times < 9);
            let _ = fs::remove_dir(register);
        }
        for busy in [Locked::Busy, Locked::Unsupported] {
            let (_, locked) = create_and_lock(register, |_| {
                fs::remove_dir(register).unwrap();
                Ok(busy)
            })
            .unwrap();
            assert_eq!(locked.unwrap(), busy);
        }
    }
    /// A directory of one test.
    struct Scratch(String);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let directory = std::env::temp_dir().join(unique_name(name));
            fs::create_dir(&directory).unwrap();
            Scratch(directory.to_str().unwrap().to_string())
        }

        fn file(&self, name: &str) -> String {
            let path = format!("{}/{name}", self.0);
            fs::write(&path, "").unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // REQ-INST-004: what has the name is another register when two looks agree on its number. Three looks that each show
    // another number are those of a file system without fixed ones, and say nothing.
    #[test]
    fn numbers_that_change_at_every_look_say_nothing() {
        let scratch = Scratch::new("gitregister-test-numbers");
        let files = ["mine", "a", "b", "c"].map(|name| scratch.file(name));
        let mine = File::open(&files[0]).unwrap();
        for (looks, expected) in [
            (&[0][..], (true, 1)),
            (&[1, 1], (false, 2)),
            (&[1, 2, 1], (false, 3)),
            (&[1, 2, 2], (false, 3)),
            (&[1, 0], (true, 2)),
            (&[1, 2, 3], (true, 3)),
            (&[9], (false, 1)),
            (&[1, 9], (false, 2)),
        ] {
            let mut asked = 0;
            let is_mine = still_has_name(&mine, || {
                asked += 1;
                let gone = || io::Error::from(io::ErrorKind::NotFound);
                fs::metadata(files.get(looks[asked - 1]).ok_or_else(gone)?)
            });
            assert_eq!((is_mine.unwrap(), asked), expected, "{looks:?}");
        }
    }

    // REQ-INST-004: on such a file system a deletion deletes, with a lock and without one.
    #[test]
    fn a_register_whose_number_always_changes_is_deleted() {
        let scratch = Scratch::new("gitregister-test-deletion");
        let numbers = Cell::new(0);
        let look = |_: &str| {
            numbers.set(numbers.get() + 1);
            fs::metadata(scratch.file(&format!("number-{}", numbers.get())))
        };
        let layout = Layout {
            git_version: REF_FORMAT,
            git_dir: scratch.0.clone(),
            common_dir: scratch.0.clone(),
            worktree: None,
            object_format: ObjectFormat::Sha1,
            is_bare: true,
        };
        for has_lock in [false, true] {
            fs::create_dir_all(format!("{}/refs", layout.store())).unwrap();
            fs::write(layout.lock(), "").unwrap();
            let lock = has_lock.then(|| File::open(layout.lock()).unwrap());
            let (step, waited) = (&mut |_| {}, &mut |_| {});
            let removed = remove_by(&layout, lock.as_ref(), step, waited, &look);
            assert_eq!(removed, Ok(()));
            assert!(!fs::exists(layout.register()).unwrap(), "{has_lock}");
        }
    }
}
