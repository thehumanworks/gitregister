//! Reading the files of a transcript, whole and as they are at one moment.

use std::collections::BTreeSet;

use register_adapters::{CodexPart, Limits, codex_join, codex_order, is_compressed};
use register_core::capture::{Now, Part, settled};
use register_core::drain::Fault;
use register_core::ids::SessionKey;
use register_host::unpack::{Unpacked, unpack};
use register_host::{EntryKind, Host, HostError, Metadata};

/// How often a file is read that changes meanwhile.
const TRIES: usize = 3;

/// How a file was: its path, its size and its time.
pub type Seen = (String, u64, u64);

/// A file of an agent before it is read.
pub struct There {
    pub metadata: Metadata,
    pub is_link: bool,
}

/// What the filesystem says about a file, and about what a symbolic link leads to.
pub fn there(host: &mut impl Host, path: &str) -> Result<There, Fault> {
    let own = host.metadata(path).map_err(|error| fault(&error))?;
    let is_link = own.kind == EntryKind::Link;
    let metadata = match is_link {
        true => host.target_metadata(path).map_err(|error| fault(&error))?,
        false => own,
    };
    match metadata.kind {
        EntryKind::File => Ok(There { metadata, is_link }),
        _ => Err(Fault::Unreadable),
    }
}

fn fault(error: &HostError) -> Fault {
    match error.is_not_found() {
        true => Fault::Missing,
        false => Fault::Unreadable,
    }
}

/// How the files are, whatever their order.
pub fn seen(parts: &[(String, There)]) -> BTreeSet<Seen> {
    let parts = parts.iter();
    parts
        .map(|(path, there)| (path.clone(), there.metadata.size, there.metadata.modified))
        .collect()
}

/// The same for a comparison with the last capture, in their order.
pub fn now(parts: &[(String, There)]) -> Vec<Now<'_>> {
    let parts = parts.iter();
    parts
        .map(|(path, there)| Now {
            path,
            bytes: there.metadata.size,
            modified: (!there.is_link).then_some(there.metadata.modified),
        })
        .collect()
}

/// What the next capture may know the files by that were read at `read_at` or later, in their order.
pub fn parts(files: &[(String, There)], read_at: u64) -> Vec<Part> {
    let files = files.iter();
    files
        .map(|(path, there)| Part {
            path: path.clone(),
            bytes: there.metadata.size,
            modified: match there.is_link {
                true => None,
                false => settled(there.metadata.modified, read_at),
            },
        })
        .collect()
}

/// The transcript that the files are together, with what the filesystem says about them: the first one that was given, then
/// the others in the order in which they are joined, and at the end those that add nothing, as a copy of another one. None
/// when it is over the limit. With `unpacks` a compressed file counts as what is in it.
pub fn read_parts(
    host: &mut impl Host,
    session: &SessionKey,
    parts: Vec<(String, There)>,
    limit: usize,
    unpacks: bool,
) -> Result<Option<Whole>, Fault> {
    let mut left = limit;
    let (mut contents, mut whole) = (Vec::new(), Vec::new());
    for (path, before) in parts {
        let Some((bytes, after)) = read_whole(host, &path, before, left)? else {
            return Ok(None);
        };
        let bytes = match unpacks && is_compressed(&bytes) {
            true => match unpack(host, &bytes, u64::try_from(left).unwrap_or(u64::MAX)) {
                Unpacked::Bytes(bytes) => bytes,
                Unpacked::TooLarge => return Ok(None),
                Unpacked::NoProgram | Unpacked::Failed => return Err(Fault::Parts),
            },
            false => bytes,
        };
        left = left.saturating_sub(bytes.len());
        contents.push(bytes);
        whole.push((path, after));
    }
    if whole.len() == 1 {
        return Ok(contents.pop().map(|bytes| (bytes, whole)));
    }
    let files = whole.iter().zip(&contents);
    let files = files.map(|((path, _), bytes)| CodexPart {
        name: path.rsplit('/').next().unwrap_or_default(),
        bytes,
    });
    let files: Vec<CodexPart<'_>> = files.collect();
    let order = codex_order(session.native(), &files, Limits::TRANSCRIPT);
    let order = order.map_err(|_| Fault::Parts)?;
    let joined = codex_join(&order);
    let mut places = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let place = order.iter().position(|one| std::ptr::eq(*one, file));
        places.push((index > 0, place.is_none(), place));
    }
    let mut whole: Vec<_> = places.into_iter().zip(whole).collect();
    whole.sort_by_key(|(place, _)| *place);
    let whole = whole.into_iter().map(|(_, file)| file).collect();
    Ok(Some((joined, whole)))
}

/// A transcript, and its files as they were when they were read.
pub type Whole = (Vec<u8>, Vec<(String, There)>);

/// The content of a file with what the filesystem says about that very content. None when it is over the limit.
fn read_whole(
    host: &mut impl Host,
    path: &str,
    mut before: There,
    limit: usize,
) -> Result<Option<(Vec<u8>, There)>, Fault> {
    for _ in 0..TRIES {
        let bytes = match host.read_file(path, u64::try_from(limit).unwrap_or(u64::MAX)) {
            Ok(bytes) => bytes,
            Err(HostError::FileTooLarge { .. }) => return Ok(None),
            Err(error) => return Err(fault(&error)),
        };
        let after = there(host, path)?;
        let is_whole = u64::try_from(bytes.len()) == Ok(after.metadata.size);
        if is_whole && before.metadata == after.metadata {
            return Ok(Some((bytes, after)));
        }
        before = after;
    }
    // An agent is writing to it. When it stops there is another event.
    Err(Fault::Unreadable)
}

#[cfg(test)]
mod tests {
    use register_host::fake::FakeHost;

    use super::*;

    const THREAD: &str = "01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9e";

    /// A file of the thread that began on this day.
    fn file(day: usize) -> String {
        format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{THREAD}\",\"timestamp\":\"2026-11-0{day}T08:00:00Z\"}}}}\n"
        )
    }

    /// What is read of files with these names and days, and which of them they are.
    fn read(files: &[(&str, usize)], limit: usize) -> Option<(Vec<u8>, Vec<usize>)> {
        let name = |end: &str| format!("/d/rollout-x-{THREAD}{end}.jsonl");
        let mut host = FakeHost::new();
        for (end, day) in files {
            host.write_file_atomic(&name(end), file(*day).as_bytes())
                .unwrap();
        }
        let session = SessionKey::new(&format!("codex:{THREAD}")).unwrap();
        let parts = files.iter().map(|(end, _)| {
            let there = there(&mut host, &name(end)).unwrap();
            (name(end), there)
        });
        let parts = parts.collect();
        let (bytes, parts) = read_parts(&mut host, &session, parts, limit, false).unwrap()?;
        let place = |(path, _): &(String, There)| {
            let mut ends = files.iter().map(|(end, _)| name(end));
            ends.position(|one| one == *path).unwrap()
        };
        Some((bytes, parts.iter().map(place).collect()))
    }

    // REQ-NFR-004: the files are bounded together, by what is read and not by what their sizes were before.
    #[test]
    fn the_files_of_a_thread_are_bounded_together() {
        let files = [("", 1), ("_2", 2)];
        let whole = [file(1), file(2)].concat();
        let read = |limit| read(&files, limit);
        assert_eq!(read(whole.len() - 1), None);
        assert_eq!(read(whole.len()), Some((whole.into_bytes(), vec![0, 1])));
    }

    // REQ-CAPTURE-005, FORMATS section 6: the first file that was given stays the first, the others are in the order in which
    // they are joined, and a copy of another file is not left out.
    #[test]
    fn the_files_stand_as_they_are_joined() {
        for (files, order, days) in [
            (
                &[("", 1), ("_4", 4), ("_2", 2), ("_3", 3)][..],
                [0, 2, 3, 1],
                &[1, 2, 3, 4][..],
            ),
            (
                &[("", 1), ("_2", 2), ("_3", 2), ("_4", 3)],
                [0, 1, 3, 2],
                &[1, 2, 3],
            ),
            // The clock was wrong when it began.
            (
                &[("", 3), ("_4", 4), ("_1", 1), ("_2", 2)],
                [0, 2, 3, 1],
                &[1, 2, 3, 4],
            ),
        ] {
            let joined: String = days.iter().map(|day| file(*day)).collect();
            let expected = Some((joined.into_bytes(), order.to_vec()));
            assert_eq!(read(files, 10_000), expected, "{files:?}");
        }
    }
}
