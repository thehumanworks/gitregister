//! Reading the file that a command is given, and its failures in words.

use register_core::ids::Time;
use register_host::{EntryKind, Host, HostError, Metadata};

use crate::advice;
use crate::words::without_login;

/// How often a file is read that changes meanwhile.
const TRIES: usize = 3;

/// A file and when it was changed last. The two belong together, also when the file is found through a symbolic link.
pub struct File {
    pub bytes: Vec<u8>,
    pub modified: Time,
    /// The same in nanoseconds since 1970.
    pub nanoseconds: u64,
    /// Whether its path is a symbolic link. The link can lead to another file tomorrow, so the next capture does not know
    /// this one by its path, size and time (FORMATS section 6).
    pub is_link: bool,
}

/// Reads a file of at most `limit` bytes.
pub fn read(host: &mut impl Host, path: &str, limit: usize) -> Result<Vec<u8>, String> {
    let read = host.read_file(path, u64::try_from(limit).unwrap_or(u64::MAX));
    read.map_err(|error| match error {
        HostError::FileTooLarge { limit, .. } => {
            // It can have become smaller since, or be gone.
            let found = host.target_metadata(path).ok();
            let size = found.map(|found| found.size).filter(|size| *size > limit);
            too_large(path, size, limit)
        }
        error => words(&error, path),
    })
}

/// Reads a file together with its time.
pub fn read_with_time(host: &mut impl Host, path: &str, limit: usize) -> Result<File, String> {
    let (mut before, _) = look(host, path)?;
    for _ in 0..TRIES {
        let bytes = read(host, path, limit)?;
        let (after, is_link) = look(host, path)?;
        if before == after && u64::try_from(bytes.len()) == Ok(after.size) {
            let modified = Time::new(after.modified / 1_000_000_000).ok_or_else(|| {
                format!(
                    "{:?} has a time of change that cannot be recorded. Run 'touch' on it.",
                    without_login(path)
                )
            })?;
            return Ok(File {
                bytes,
                modified,
                nanoseconds: after.modified,
                is_link,
            });
        }
        before = after;
    }
    Err(format!(
        "{:?} was changed while it was read. Run the command again.",
        without_login(path)
    ))
}

/// What the filesystem says about the file that is read, and whether `path` is a symbolic link to it.
fn look(host: &mut impl Host, path: &str) -> Result<(Metadata, bool), String> {
    let of_path = host.metadata(path).map_err(|error| words(&error, path))?;
    if of_path.kind != EntryKind::Link {
        return Ok((of_path, false));
    }
    let of_target = host.target_metadata(path);
    Ok((of_target.map_err(|error| words(&error, path))?, true))
}

fn too_large(path: &str, size: Option<u64>, limit: u64) -> String {
    let what = match size {
        Some(size) => format!("has {size} bytes, and the limit is {limit}"),
        None => format!("has more bytes than the limit of {limit}"),
    };
    format!(
        "{:?} {what}. A transcript is stored whole or not at all. Raise the limit with 'git config register.maxTranscriptBytes <bytes>'.",
        without_login(path)
    )
}

fn words(error: &HostError, path: &str) -> String {
    let error = advice::without_login_in(error);
    match &error {
        HostError::NotAFile { .. } => format!("{error} Name the transcript file itself."),
        error if error.is_not_found() => {
            format!("{:?} is not there. Check the path.", without_login(path))
        }
        error => format!("{error} Check the file and its permissions."),
    }
}
