//! Small files: whole or not there, readable by their owner only.
//!
//! A new content is written to one fixed name in the directory of the file and then moved into place. Whoever writes makes
//! sure of the directory before, with [`create_parent`].
//! Who writes under that name holds the lock on it. A name that is there and not locked was left by a
//! writer that was killed, and the next writer in that directory takes it away. So at most one such
//! file is left, and no write has to search for it. Only a writer that waited too long for its turn, or
//! that gets no lock, uses a name of its own. A skill installer always uses its own name: even
//! `.gitregister.tmp` in a user's skill directory could be somebody else's file.

use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::{DirEntry, EntryKind, HostError, Listing, Locked, Metadata};

/// The most entries of a directory that are listed.
pub const MAX_DIR_ENTRIES: usize = 100_000;

/// The name under which a new content is written. A listing leaves out every name that starts with it.
pub const TEMPORARY: &str = ".gitregister.tmp";

/// How long a writer waits for another one in the same directory. A hook may be waiting for it.
const PATIENCE: Duration = Duration::from_millis(250);
const PAUSE: Duration = Duration::from_millis(2);

/// How often a lock is asked for on a file that loses its name to another meanwhile.
pub(crate) const LOCK_TRIES: usize = 3;

/// The content of the regular file at `at`, unless it has more than `limit` bytes.
pub(crate) fn read(at: &Path, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
    let failed = HostError::io("read", path);
    let size = size_of_file(at, path)?;
    let too_large = HostError::FileTooLarge {
        path: path.to_string(),
        limit,
    };
    if size > limit {
        return Err(too_large);
    }
    let file = File::open(at).map_err(&failed)?;
    read_limited(file, limit).map_err(&failed)?.ok_or(too_large)
}

/// The first bytes of the regular file at `at`, at most `limit`.
pub(crate) fn read_start(at: &Path, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
    let failed = HostError::io("read", path);
    size_of_file(at, path)?;
    let mut bytes = Vec::new();
    let file = File::open(at).map_err(&failed)?;
    file.take(limit).read_to_end(&mut bytes).map_err(&failed)?;
    Ok(bytes)
}

/// The size of the regular file at `at`. It is asked before the file is opened, because opening a named pipe waits for
/// somebody who writes to it.
fn size_of_file(at: &Path, path: &str) -> Result<u64, HostError> {
    let metadata = fs::metadata(at).map_err(HostError::io("read", path))?;
    if metadata.is_file() {
        return Ok(metadata.len());
    }
    Err(HostError::NotAFile {
        path: path.to_string(),
    })
}

/// Everything `source` gives, or None when that is more than `limit` bytes. A file can grow after its
/// size was looked at.
fn read_limited(source: impl Read, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    source
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= limit).then_some(bytes))
}

/// Replaces the file at `at` in one step.
pub(crate) fn write_atomic(at: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = Temporary::write(at, bytes, flush)?;
    fs::rename(&temporary.path, at).inspect_err(|_| temporary.remove())
}

/// The same without a flush (DECISIONS D39).
pub(crate) fn write_unsynced(at: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = Temporary::write(at, bytes, |_| Ok(()))?;
    fs::rename(&temporary.path, at).inspect_err(|_| temporary.remove())
}

/// Replaces the regular file at `at` in one step by one with the same mode, which is not flushed (DECISIONS D39).
pub(crate) fn replace_unsynced(at: &Path, path: &str, bytes: &[u8]) -> Result<(), HostError> {
    let failed = HostError::io("write", path);
    let old = fs::symlink_metadata(at).map_err(&failed)?;
    if !old.is_file() {
        return Err(HostError::NotAFile {
            path: path.to_string(),
        });
    }
    let keep_mode = |file: &File| file.set_permissions(old.permissions());
    let temporary = Temporary::write(at, bytes, keep_mode).map_err(&failed)?;
    let renamed = fs::rename(&temporary.path, at).inspect_err(|_| temporary.remove());
    renamed.map_err(failed)
}

/// Replaces the regular file at `at` by one with this content and these permission bits if it holds `old`, or without
/// `old` creates it if nothing is there. Otherwise it changes nothing and gives false.
pub(crate) fn exchange(at: &Path, old: Option<&[u8]>, new: &[u8], mode: u32) -> io::Result<bool> {
    let finish = |file: &File| {
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        flush(file)
    };
    let temporary = Temporary::write(at, new, finish)?;
    let Some(old) = old else {
        return create(temporary, at);
    };
    // As late as possible: what somebody else writes between this look and the rename is lost.
    match holds(at, old) {
        Ok(true) => {
            fs::rename(&temporary.path, at).inspect_err(|_| temporary.remove())?;
            Ok(true)
        }
        other => {
            temporary.remove();
            other
        }
    }
}

/// Gives the regular file at `at` these permission bits if it holds `old` and has no other name. Otherwise it changes
/// nothing and gives false. What it changes is the file that it read, whatever has the name by then.
pub(crate) fn set_mode(at: &Path, old: &[u8], mode: u32) -> io::Result<bool> {
    let size = old.len() as u64;
    let found = match fs::symlink_metadata(at) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        found => found?,
    };
    if !found.is_file() || found.len() != size || found.nlink() != 1 {
        return Ok(false);
    }
    let file = File::open(at)?;
    let is_it = is_same(&found, file.metadata())?;
    if !is_it || read_limited(&file, size)?.as_deref() != Some(old) {
        return Ok(false);
    }
    file.set_permissions(fs::Permissions::from_mode(mode))?;
    Ok(true)
}

/// Whether there is a regular file at `at` with exactly this content.
fn holds(at: &Path, content: &[u8]) -> io::Result<bool> {
    let size = content.len() as u64;
    match fs::symlink_metadata(at) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        found => {
            let found = found?;
            if !found.is_file() || found.len() != size {
                return Ok(false);
            }
        }
    }
    Ok(read_limited(File::open(at)?, size)?.as_deref() == Some(content))
}

/// Creates the file at `at` in one step, or gives false when the name is taken. Nobody waits for the disk (DECISIONS
/// D39).
pub(crate) fn create_unsynced(at: &Path, bytes: &[u8]) -> io::Result<bool> {
    create(Temporary::write(at, bytes, |_| Ok(()))?, at)
}

/// The synced, create-only form for an agent skill beside files that do not belong to us.
pub(crate) fn create_user_file(at: &Path, bytes: &[u8]) -> io::Result<bool> {
    create(Temporary::open_apart(at)?.fill(bytes, flush)?, at)
}

/// The same for several files. All are written before the first gets its name, and nothing is done between two names.
pub(crate) fn create_all_unsynced(files: &[(PathBuf, &[u8])]) -> io::Result<Vec<bool>> {
    let mut written: Vec<Temporary> = Vec::new();
    for (at, bytes) in files {
        // The first one has the lock of the name that writers share, so the others would wait for it.
        let temporary = match written.is_empty() {
            true => Temporary::write(at, bytes, |_| Ok(())),
            false => Temporary::write_apart(at, bytes),
        };
        match temporary {
            Ok(temporary) => written.push(temporary),
            Err(error) => {
                written.iter().for_each(Temporary::remove);
                return Err(error);
            }
        }
    }
    let each = written.iter().zip(files);
    let linked: Vec<io::Result<bool>> = each.map(|(one, (at, _))| link(one, at)).collect();
    written.iter().for_each(Temporary::remove);
    linked.into_iter().collect()
}

fn create(temporary: Temporary, at: &Path) -> io::Result<bool> {
    let linked = link(&temporary, at);
    temporary.remove();
    linked
}

/// Gives the content its name, or false when that is taken.
fn link(temporary: &Temporary, at: &Path) -> io::Result<bool> {
    // Unlike a rename, a new link never replaces a file.
    match fs::hard_link(&temporary.path, at) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        linked => linked.map(|()| true),
    }
}

/// Adds `line` at the end of the file at `at` with one write. It makes no directory: the register can have been deleted
/// just now, and is not to be there again.
pub(crate) fn append(at: &Path, line: &[u8]) -> io::Result<()> {
    private_file().append(true).open(at)?.write_all(line)
}

/// Write through this directory only while it is still there. Nothing creates a missing source directory.
pub(crate) fn write_from(
    directory: &Path,
    to: &Path,
    bytes: &[u8],
    register: Option<&Path>,
) -> io::Result<()> {
    if !fs::symlink_metadata(directory)?.is_dir() {
        return Err(ErrorKind::NotADirectory.into());
    }
    let temporary = Temporary::write_apart(&directory.join(TEMPORARY), bytes)?;
    rename(&temporary.path, to, register).inspect_err(|_| temporary.remove())
}

/// D85. An announcement has only one owner, even if its name was guessed by another writer.
pub(crate) fn create_directory(path: &Path) -> io::Result<bool> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

/// Only the exclusive names made by open_apart. A shared lock probe must be left to its writer.
pub(crate) fn is_private_temporary(name: &OsStr) -> bool {
    let Some(suffix) = name
        .to_str()
        .and_then(|name| name.strip_prefix(TEMPORARY))
        .and_then(|name| name.strip_prefix('.'))
    else {
        return false;
    };
    let Some((pid, number)) = suffix.split_once('.') else {
        return false;
    };
    pid.parse::<u32>().is_ok() && number.parse::<u64>().is_ok()
}

/// The files of a killed writer under names of its own. Do not enter directories or follow links.
pub(crate) fn remove_temporaries(path: &Path, now: u64, age: u64) -> io::Result<u64> {
    let mut count = 0u64;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if !is_private_temporary(&entry.file_name()) {
            continue;
        }
        let file = entry.path();
        let info = match metadata(&file) {
            Ok(info) => info,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if info.kind == EntryKind::File && now.saturating_sub(info.modified) > age {
            remove(&file)?;
            count = count.saturating_add(1);
        }
    }
    Ok(count)
}

/// Gives the file at `from` the name `to`, whose directory is made as [`create_parent`] does when it is not there.
pub(crate) fn rename(from: &Path, to: &Path, register: Option<&Path>) -> io::Result<()> {
    match fs::rename(from, to) {
        // One of the two is not there. Without the file nothing is made.
        Err(error) if error.kind() == ErrorKind::NotFound => {
            fs::symlink_metadata(from)?;
            create_parent(to, register)?;
            fs::rename(from, to)
        }
        renamed => renamed,
    }
}

/// Removes the file at `at`, if there is one.
pub(crate) fn remove(at: &Path) -> io::Result<()> {
    remove_if_present(at).map(drop)
}

/// Only the caller that unlinked the name gets true.
pub(crate) fn remove_if_present(at: &Path) -> io::Result<bool> {
    match fs::remove_file(at) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        removed => removed.map(|()| true),
    }
}

/// Removes the directory at `at`, if there is one. One that is not empty is an error, unless all that is in it are the temporary
/// files of killed writers. They go with it: no listing shows them, so nobody else could take them away.
pub(crate) fn remove_dir(at: &Path) -> io::Result<()> {
    let remove_it = || match fs::remove_dir(at) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    };
    match remove_it() {
        Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => {
            let entries = fs::read_dir(at)?.map(|entry| Ok(entry?.file_name()));
            let names: Vec<OsString> = entries.collect::<io::Result<_>>()?;
            if !names.iter().all(|name| is_temporary(name)) {
                return Err(error);
            }
            names.iter().try_for_each(|name| remove(&at.join(name)))?;
            remove_it()
        }
        removed => removed,
    }
}

/// What the filesystem says about what is at `at` itself, also when that is a symbolic link.
pub(crate) fn metadata(at: &Path) -> io::Result<Metadata> {
    describe(&fs::symlink_metadata(at)?)
}

/// What the filesystem says about what a symbolic link at `at` leads to.
pub(crate) fn target_metadata(at: &Path) -> io::Result<Metadata> {
    describe(&fs::metadata(at)?)
}

fn describe(metadata: &fs::Metadata) -> io::Result<Metadata> {
    // A time before 1970 is wrong anyway, and one after 2554 does not fit.
    let since_1970 = metadata.modified()?.duration_since(UNIX_EPOCH);
    let modified = since_1970.map_or(0, |time| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX));
    let mode = metadata.mode() & 0o7777;
    let kind = kind(metadata.file_type());
    Ok(Metadata {
        mode,
        modified,
        size: size(metadata, kind),
        kind,
    })
}

fn kind(of: fs::FileType) -> EntryKind {
    if of.is_file() {
        EntryKind::File
    } else if of.is_dir() {
        EntryKind::Dir
    } else if of.is_symlink() {
        EntryKind::Link
    } else {
        EntryKind::Other
    }
}

fn size(metadata: &fs::Metadata, kind: EntryKind) -> u64 {
    if kind == EntryKind::File {
        metadata.len()
    } else {
        0
    }
}

/// `path` as seen from `cwd`, in one absolute form: without `.`, and with `..` applied to the name before it.
pub(crate) fn absolute(cwd: &Path, path: &str) -> Result<String, HostError> {
    let failed = HostError::io("find the absolute path of", path);
    let whole = std::path::absolute(cwd.join(path)).map_err(failed)?;
    let mut absolute = PathBuf::new();
    for component in whole.components() {
        match component {
            Component::ParentDir => {
                absolute.pop();
            }
            component => absolute.push(component),
        }
    }
    text(absolute, path)
}

/// Where `at` is without any symbolic link.
pub(crate) fn resolve(at: &Path, path: &str) -> Result<String, HostError> {
    text(
        fs::canonicalize(at).map_err(HostError::io("resolve", path))?,
        path,
    )
}

/// What the symbolic link at `at` says.
pub(crate) fn read_link(at: &Path, path: &str) -> Result<String, HostError> {
    text(
        fs::read_link(at).map_err(HostError::io("read the symbolic link", path))?,
        path,
    )
}

/// `found` as text. `path` is what it was found for.
fn text(found: PathBuf, path: &str) -> Result<String, HostError> {
    let text = found.into_os_string().into_string();
    text.map_err(|_| HostError::UnsupportedPath {
        directory: path.to_string(),
    })
}

/// What the directory at `at` holds, unless it has more than `limit` entries.
pub(crate) fn list(at: &Path, path: &str, limit: usize) -> Result<Listing, HostError> {
    let failed = HostError::io("list", path);
    let mut found = Vec::new();
    for (seen, entry) in fs::read_dir(at).map_err(&failed)?.enumerate() {
        if seen >= limit {
            return Err(HostError::TooManyEntries {
                path: path.to_string(),
                limit,
            });
        }
        let entry = entry.map_err(&failed)?;
        let metadata = match entry.metadata() {
            // Removed since the directory was read.
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            metadata => metadata.map_err(&failed)?,
        };
        let kind = kind(metadata.file_type());
        found.push((entry.file_name(), kind, size(&metadata, kind)));
    }
    Ok(arrange(found))
}

/// Shows `see` each entry of the directory at `at` until it says false.
pub(crate) fn visit(
    at: &Path,
    see: &mut dyn FnMut(Option<&str>, EntryKind) -> bool,
) -> io::Result<()> {
    for entry in fs::read_dir(at)? {
        let entry = entry?;
        let name = entry.file_name();
        if is_temporary(&name) {
            continue;
        }
        let kind = match entry.file_type() {
            // Removed since the directory was read.
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            found => kind(found?),
        };
        if !see(name.to_str(), kind) {
            break;
        }
    }
    Ok(())
}

/// Moves the entries of the directory at `at` whose names are not UTF-8 into `aside`, and says how many it moved.
pub(crate) fn move_unnamed(
    at: &Path,
    aside: &Path,
    limit: usize,
    register: Option<&Path>,
) -> io::Result<usize> {
    let mut names = Vec::new();
    for entry in fs::read_dir(at)? {
        let name = entry?.file_name();
        if name.to_str().is_none() && !is_temporary(&name) {
            names.push(name);
        }
        if names.len() >= limit {
            break;
        }
    }
    let moved = names.iter();
    let moved = moved.filter(|name| rename(&at.join(name), &aside.join(name), register).is_ok());
    Ok(moved.count())
}

fn is_temporary(name: &OsStr) -> bool {
    name.as_bytes().starts_with(TEMPORARY.as_bytes())
}

/// Puts names in order, without temporary files and with a count of those that are not UTF-8.
fn arrange(found: Vec<(OsString, EntryKind, u64)>) -> Listing {
    let mut listing = Listing::default();
    for (name, kind, size) in found {
        if is_temporary(&name) {
            continue;
        }
        match name.into_string() {
            Ok(name) => listing.entries.push(DirEntry { name, kind, size }),
            Err(_) => listing.not_utf8 += 1,
        }
    }
    listing.entries.sort_by(|a, b| a.name.cmp(&b.name));
    listing
}

/// Opens the lock file at `at` for reading only and asks for its lock, without waiting for whoever has it. The lock lasts
/// as long as the file is open, here or in a process that was given it. A request that fails for any reason but that
/// there are no locks is an error (DECISIONS D35).
pub(crate) fn open_lock(at: &Path) -> io::Result<(File, Locked)> {
    open_and_lock(at, |file| request(PATIENCE, None, || file.try_lock()))
}

fn open_and_lock(
    at: &Path,
    lock: impl Fn(&File) -> io::Result<Locked>,
) -> io::Result<(File, Locked)> {
    let mut tries = 0;
    loop {
        let file = match File::open(at) {
            // It makes no directory, as `append`.
            Err(error) if error.kind() == ErrorKind::NotFound => {
                open_or_create(at)?;
                File::open(at)
            }
            opened => opened,
        }?;
        let locked = lock(&file)?;
        tries += 1;
        // When the register was deleted since the file was opened, a lock on it keeps nobody away.
        let counts = locked != Locked::Held
            || is_same(&file.metadata()?, fs::metadata(at))?
            // It never is on a file system that has no fixed numbers for its files.
            || tries == LOCK_TRIES;
        if counts {
            return Ok((file, locked));
        }
    }
}

/// Whether an open file is still the one that was found by its name.
pub(crate) fn is_same(mine: &fs::Metadata, there: io::Result<fs::Metadata>) -> io::Result<bool> {
    match there {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        there => there.map(|there| (there.dev(), there.ino()) == (mine.dev(), mine.ino())),
    }
}

/// The answer that [`open_lock`] would give, or none when there is no file at `at`. The file is closed again, and with it
/// goes the lock.
pub(crate) fn probe_lock(at: &Path, path: &str) -> Result<Option<Locked>, HostError> {
    let failed = HostError::io("look at the lock", path);
    // Looked at before opening, because opening a named pipe waits for somebody who writes to it.
    match fs::symlink_metadata(at) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed(error)),
        Ok(found) if !found.is_file() => {
            return Err(HostError::NotAFile {
                path: path.to_string(),
            });
        }
        Ok(_) => {}
    }
    let file = File::open(at).map_err(failed)?;
    let locked = request(PATIENCE, None, || file.try_lock());
    locked.map(Some).map_err(HostError::io("lock", path))
}

/// Locks `file`, and waits a bounded time for whoever has the lock.
pub(crate) fn lock_within(patience: Duration, file: &File) -> io::Result<Locked> {
    lock_and_count(patience, file, &mut |_| {})
}

/// The same, and it gives `waited` the time since the last call each time that somebody still has the lock.
pub(crate) fn lock_and_count(
    patience: Duration,
    file: &File,
    waited: &mut dyn FnMut(Duration),
) -> io::Result<Locked> {
    request(patience, Some(waited), || file.try_lock())
}

/// Asks for a lock. A request that was interrupted is made again, and with `waited` also one that came while somebody had
/// the lock, both for no longer than `patience`.
fn request(
    patience: Duration,
    mut waited: Option<&mut dyn FnMut(Duration)>,
    mut ask: impl FnMut() -> Result<(), TryLockError>,
) -> io::Result<Locked> {
    let start = Instant::now();
    let mut counted = Duration::ZERO;
    loop {
        let answer = answer(ask());
        let is_open = match &answer {
            Ok(locked) => waited.is_some() && *locked == Locked::Busy,
            Err(error) => error.kind() == ErrorKind::Interrupted,
        };
        let elapsed = start.elapsed();
        if !is_open || elapsed > patience {
            return answer;
        }
        if let Some(waited) = &mut waited {
            waited(elapsed.saturating_sub(counted));
            counted = elapsed;
        }
        std::thread::sleep(PAUSE);
    }
}

/// Only a system that says so has no locks. Whoever takes another failure for that goes on without a lock that somebody
/// else can get.
fn answer(result: Result<(), TryLockError>) -> io::Result<Locked> {
    match result {
        Ok(()) => Ok(Locked::Held),
        Err(TryLockError::WouldBlock) => Ok(Locked::Busy),
        Err(TryLockError::Error(error)) if is_unsupported(&error) => Ok(Locked::Unsupported),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Whether the system says "operation not supported". Apple's systems have two numbers for that, and Rust gives a kind
/// only to the one for sockets. The one for files is 45, `ENOTSUP`.
fn is_unsupported(error: &io::Error) -> bool {
    let is_apple = cfg!(target_vendor = "apple");
    error.kind() == ErrorKind::Unsupported || (is_apple && error.raw_os_error() == Some(45))
}

/// Creates the directory at `dir` and those above it, as far as they are missing, for their owner only.
pub(crate) fn create_dir(dir: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)
}

/// A name that no other call in any process uses now.
pub(crate) fn unique_name(prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}.{}.{number}", std::process::id())
}

/// Creates the directory of a file and those above it, as far as they are missing, for their owner only. For a file in the
/// register it makes one after another those below `register`, and never `register` itself: somebody can delete it at any
/// moment, and it is not to be there again.
pub(crate) fn create_parent(at: &Path, register: Option<&Path>) -> io::Result<()> {
    let Some(parent) = at.parent() else {
        return Ok(());
    };
    let Some(register) = register else {
        return create_dir(parent);
    };
    let below = parent.strip_prefix(register).unwrap_or(Path::new(""));
    let mut dir = register.to_path_buf();
    for name in below {
        dir.push(name);
        // This fails when the directory above is not there, so nothing has to be looked at before.
        match DirBuilder::new().mode(0o700).create(&dir) {
            // When it is no directory, whatever is done in it says so.
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            created => created?,
        }
    }
    Ok(())
}

fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.create(true).mode(0o600);
    options
}

/// A new file for what a program prints, for its owner only, in a directory that is there. It can be read too.
pub(crate) fn create_for_output(at: &Path) -> io::Result<File> {
    let mut options = private_file();
    options.create_new(true).read(true).write(true).open(at)
}

fn open_or_create(at: &Path) -> io::Result<File> {
    private_file().write(true).truncate(false).open(at)
}

/// A new content on its way to its place. The lock on it ends when this is dropped.
struct Temporary {
    path: PathBuf,
    file: File,
}

/// Complete standard input for `git fast-import`. Git can loop at an EOF in a merge line.
/// Take the name away while the file is still empty. A kill even earlier leaves only an
/// empty `tmp_obj_` in the store's objects directory, already recognised by repair.
/// An error writing or rewinding it stops the import before Git can start.
pub(crate) fn import_input(objects: &Path, bytes: &[u8]) -> io::Result<File> {
    let Temporary { path, mut file } = Temporary::unique(objects, "tmp_obj_input", true)?;
    fs::remove_file(path)?;
    file.write_all(bytes)?;
    file.rewind()?;
    Ok(file)
}

/// Waits until the content of `file` is on the disk.
fn flush(file: &File) -> io::Result<()> {
    #[cfg(test)]
    tests::FLUSHES.set(tests::FLUSHES.get() + 1);
    file.sync_all()
}

/// How often this thread has waited for the disk.
#[cfg(test)]
pub(crate) fn flushes() -> usize {
    tests::FLUSHES.get()
}

impl Temporary {
    /// Writes `bytes` to a temporary file beside `at`, in a directory that is there, and then does `finish` to it.
    fn write(
        at: &Path,
        bytes: &[u8],
        finish: impl Fn(&File) -> io::Result<()>,
    ) -> io::Result<Temporary> {
        let temporary = Temporary::open(at, |file| lock_within(PATIENCE, file))?;
        temporary.fill(bytes, finish)
    }

    /// The same under a name of its own, for which nobody waits.
    fn write_apart(at: &Path, bytes: &[u8]) -> io::Result<Temporary> {
        Temporary::open_apart(at)?.fill(bytes, |_| Ok(()))
    }

    fn fill(
        mut self,
        bytes: &[u8],
        finish: impl Fn(&File) -> io::Result<()>,
    ) -> io::Result<Temporary> {
        let written = self.file.write_all(bytes);
        match written.and_then(|()| finish(&self.file)) {
            Ok(()) => Ok(self),
            Err(error) => {
                self.remove();
                Err(error)
            }
        }
    }

    /// An empty file that nobody else writes to.
    fn open(at: &Path, lock: impl Fn(&File) -> io::Result<Locked>) -> io::Result<Temporary> {
        let path = at.with_file_name(TEMPORARY);
        let start = Instant::now();
        while start.elapsed() <= PATIENCE {
            // Opening a link would create or lock what it leads to. No writer makes one, so it goes like a leftover.
            if fs::symlink_metadata(&path).is_ok_and(|there| there.is_symlink()) {
                fs::remove_file(&path)?;
            }
            let file = open_or_create(&path)?;
            match lock(&file) {
                Ok(Locked::Held) => {}
                // After a failure the file stays as well, because another writer can have its lock. An event is
                // written all the same: it waits until the store can be locked.
                Ok(Locked::Busy) | Err(_) => break,
                Ok(Locked::Unsupported) => {
                    // This was an empty probe. Another writer with no lock can already have discarded it.
                    // The payload is written only under the exclusive name below.
                    remove(&path)?;
                    break;
                }
            }
            // The writer before this one may have moved the file into place while this one waited.
            // Then `file` is a finished file, and another has to be opened.
            let mine = file.metadata()?;
            if !is_same(&mine, fs::symlink_metadata(&path))? {
                continue;
            }
            if mine.len() == 0 && mine.nlink() == 1 {
                return Ok(Temporary { path, file });
            }
            // Left by a writer that was killed. It is not emptied but taken away, because it may be a
            // second name of a file that `create` finished.
            fs::remove_file(&path)?;
        }
        Temporary::open_apart(at)
    }

    /// The same under a unique name, which needs no lock. It stays when this process is killed.
    fn open_apart(at: &Path) -> io::Result<Temporary> {
        let directory = at.parent().unwrap_or(at);
        Temporary::unique(directory, TEMPORARY, false)
    }

    fn unique(directory: &Path, prefix: &str, read: bool) -> io::Result<Temporary> {
        let mut options = OpenOptions::new();
        options.read(read).write(true).create_new(true).mode(0o600);
        loop {
            // A process ID and count can come again after a kill, and on another machine.
            let path = directory.join(unique_name(prefix));
            match options.open(&path) {
                Ok(file) => return Ok(Temporary { path, file }),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }

    /// Best effort: a file that stays is taken away by the next writer.
    fn remove(&self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests;
