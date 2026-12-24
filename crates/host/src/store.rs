//! Creating the store: a private bare repository inside the Git directory of the code repository.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::environment::{Environment, store_options};
use crate::files::{create_dir, lock_within, unique_name};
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

/// Creates the store unless it is there. True when this call created it.
pub(crate) fn ensure(
    git: &Path,
    layout: &Layout,
    environment: &Environment,
) -> Result<bool, HostError> {
    let register = layout.register();
    let is_whole = exists(layout);
    if is_whole && unfinished(&register).is_empty() {
        return Ok(false);
    }
    let failed = |operation| HostError::io(operation, &register);
    create_dir(Path::new(&register)).map_err(failed("create"))?;

    // The lock on the directory itself keeps two creators apart, so that one cannot take the other's
    // unfinished store for a leftover. It is not `register/lock`, which the caller may hold.
    let directory = File::open(&register).map_err(failed("open"))?;
    let patience = if is_whole { Duration::ZERO } else { PATIENCE };
    match lock_within(patience, &directory) {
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

/// Removes the register with the store and everything else in it. The caller has the lock of the store, so nobody writes to
/// it. A hook takes no lock, and can put an event there until the store is gone.
pub(crate) fn remove(layout: &Layout) -> Result<(), HostError> {
    let register = layout.register();
    let failed = |operation| HostError::io(operation, &register);
    let directory = match File::open(&register) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        opened => opened.map_err(failed("open"))?,
    };
    // As in `ensure`: nobody creates a store in what is taken away here.
    match lock_within(PATIENCE, &directory) {
        Ok(Locked::Held | Locked::Unsupported) => {}
        Ok(Locked::Busy) => return Err(failed("lock")(io::ErrorKind::WouldBlock.into())),
        Err(error) => return Err(failed("lock")(error)),
    }
    // In one step there is no store for anybody. If this process is killed now, the next `ensure` takes the rest away.
    let unfinished = format!("{register}/{}", unique_name(UNFINISHED));
    match fs::rename(layout.store(), unfinished) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        renamed => renamed.map_err(failed("remove the store in"))?,
    }
    let start = Instant::now();
    loop {
        match fs::remove_dir_all(&register) {
            // A hook that began before the store was gone has written its event.
            Err(error)
                if error.kind() == io::ErrorKind::DirectoryNotEmpty
                    && start.elapsed() < PATIENCE => {}
            removed => return removed.map_err(failed("remove")),
        }
    }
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
