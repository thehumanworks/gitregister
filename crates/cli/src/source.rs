//! Reading the file that a command is given, and its failures in words.

use register_core::ids::Time;
use register_host::{EntryKind, Host, HostError};

/// How often a file is read that changes meanwhile.
const TRIES: usize = 3;

/// What the filesystem says about a file without opening it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub bytes: u64,
    /// When it was changed last, in nanoseconds since 1970.
    pub modified: u64,
}

/// A file and when it was changed last. The two belong together.
pub struct File {
    pub bytes: Vec<u8>,
    pub modified: Time,
    /// The same in nanoseconds since 1970.
    nanoseconds: u64,
}

impl File {
    /// Whether the file was as `look` says when it was read.
    pub fn is(&self, look: &Look) -> bool {
        self.nanoseconds == look.modified && u64::try_from(self.bytes.len()) == Ok(look.bytes)
    }
}

/// Looks at a file. There is nothing to say about one that is not a regular file: the time of a symbolic link does not
/// change with the file that it leads to. Whatever goes wrong is left to the one who reads it.
pub fn look(host: &mut impl Host, path: &str) -> Option<Look> {
    let modified = host.metadata(path).ok()?.modified;
    // The host tells the size and the kind of a file only as an entry of its directory.
    let (directory, name) = match path.rsplit_once('/') {
        Some(("", name)) => ("/", name),
        Some((directory, name)) => (directory, name),
        None => (".", path),
    };
    let entries = host.list_dir(directory).ok()?.entries;
    let mut files = entries.iter().filter(|one| one.kind == EntryKind::File);
    let bytes = files.find(|one| one.name == name)?.size;
    Some(Look { bytes, modified })
}

/// Reads a file of at most `limit` bytes.
pub fn read(host: &mut impl Host, path: &str, limit: usize) -> Result<Vec<u8>, String> {
    let read = host.read_file(path, u64::try_from(limit).unwrap_or(u64::MAX));
    read.map_err(|error| words(&error, path))
}

/// Reads a file together with its time.
pub fn read_with_time(host: &mut impl Host, path: &str, limit: usize) -> Result<File, String> {
    let mut before = time(host, path)?;
    for _ in 0..TRIES {
        let bytes = read(host, path, limit)?;
        let after = time(host, path)?;
        if before == after {
            let modified = Time::new(after / 1_000_000_000).ok_or_else(|| {
                format!("{path:?} has a time of change that cannot be recorded. Run 'touch' on it.")
            })?;
            return Ok(File {
                bytes,
                modified,
                nanoseconds: after,
            });
        }
        before = after;
    }
    Err(format!(
        "{path:?} was changed while it was read. Run the command again."
    ))
}

fn time(host: &mut impl Host, path: &str) -> Result<u64, String> {
    let metadata = host.metadata(path).map_err(|error| words(&error, path))?;
    Ok(metadata.modified)
}

fn words(error: &HostError, path: &str) -> String {
    match error {
        HostError::FileTooLarge { limit, .. } => format!(
            "{path:?} is larger than the limit of {limit} bytes for a transcript, and one is never cut. Raise the limit with 'git config register.maxTranscriptBytes <bytes>'."
        ),
        HostError::NotAFile { .. } => format!("{error} Name the transcript file itself."),
        error if error.is_not_found() => format!("{path:?} is not there. Check the path."),
        error => format!("{error} Check the file and its permissions."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-CAPTURE-005: a look counts for what was read only when both saw the same size and the same time.
    #[test]
    fn a_look_is_of_the_file_that_was_read() {
        let file = File {
            bytes: b"abc".to_vec(),
            modified: Time::new(5).unwrap(),
            nanoseconds: 5_000_000_001,
        };
        for (bytes, modified, expected) in [
            (3, 5_000_000_001, true),
            (4, 5_000_000_001, false),
            (3, 5_000_000_000, false),
        ] {
            assert_eq!(file.is(&Look { bytes, modified }), expected);
        }
    }
}
