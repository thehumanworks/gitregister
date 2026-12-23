//! The files of one thread as one transcript.
//!
//! When a person goes back to an earlier point of a thread, or takes it up again, the program can go on in a new file. No
//! line of the earlier files is repeated there, and each new file begins after the last one ended. So their bytes, one
//! file after the other, are the transcript of the thread, and the reader takes them like any other.

use std::fmt;

use super::first_meta;
use crate::{Limits, Moment};

/// A file that was found at one of the candidates of a thread.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CodexPart<'a> {
    /// The name of the file. It says whether the file was compressed, and whether it goes on with the thread.
    pub name: &'a str,
    /// The whole file, unpacked when it was compressed.
    pub bytes: &'a [u8],
}

/// Why files cannot be joined. The numbers are places among the files that were given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexPartsError {
    /// By its name or its first object the file is none of this thread.
    OtherThread(usize),
    /// No file has a name without a second ID, so the beginning is missing.
    NoFirst,
    /// The file does not say when it begins, and it is not the only one.
    NoTime(usize),
    /// The two files begin at the same time and are not the same.
    SameTime(usize, usize),
}

/// The files of the thread in the order to join them: by the time that the first object of each states. A file that is
/// there in both forms counts as it is not compressed, and a copy of another file does not count.
pub fn codex_order<'p, 'a>(
    thread: &str,
    parts: &'p [CodexPart<'a>],
    limits: Limits,
) -> Result<Vec<&'p CodexPart<'a>>, CodexPartsError> {
    let is_twice = |part: &CodexPart<'_>| {
        let plain = part.name.strip_suffix(PACKED);
        plain.is_some_and(|plain| parts.iter().any(|other| other.name == plain))
    };
    let mut begun = Vec::new();
    let mut has_first = false;
    for (place, part) in parts.iter().enumerate() {
        if is_twice(part) {
            continue;
        }
        let other = CodexPartsError::OtherThread(place);
        has_first |= is_first(part.name, thread).ok_or(other)?;
        let meta = first_meta(part.bytes, limits).filter(|meta| meta.id == thread);
        let time = meta.ok_or(other)?.payload.text("timestamp");
        let time = time.and_then(|time| Moment::parse(&time));
        begun.push((time.map(|time| time.total_millis()), place, part));
    }
    if !has_first {
        return Err(CodexPartsError::NoFirst);
    }
    begun.sort_by_key(|(time, place, _)| (*time, *place));
    // Without a time a file stands before those that have one.
    if let [(None, place, _), _, ..] = begun.as_slice() {
        return Err(CodexPartsError::NoTime(*place));
    }
    let mut order: Vec<(Option<u64>, usize, &CodexPart<'a>)> = Vec::new();
    for (time, place, part) in begun {
        match order.last() {
            Some((before, _, same)) if *before == time && same.bytes == part.bytes => {}
            Some((before, other, _)) if *before == time => {
                return Err(CodexPartsError::SameTime(*other, place));
            }
            _ => order.push((time, place, part)),
        }
    }
    Ok(order.into_iter().map(|(_, _, part)| part).collect())
}

/// The bytes of these files, one after the other. A line that is not ended is ended before the next file begins. The end of
/// the last file stays as it is, so that a transcript that grows there continues the one from before.
pub fn codex_join(order: &[&CodexPart<'_>]) -> Vec<u8> {
    let mut joined: Vec<u8> = Vec::new();
    for part in order {
        if joined.last().is_some_and(|last| *last != b'\n') {
            joined.push(b'\n');
        }
        joined.extend_from_slice(part.bytes);
    }
    joined
}

/// The ending that a file has besides its own when it is compressed.
const PACKED: &str = ".zst";

/// Whether a file with this name is the first of the thread, or goes on with it. `None` when it is neither.
fn is_first(name: &str, thread: &str) -> Option<bool> {
    let name = name.strip_suffix(PACKED).unwrap_or(name);
    let name = name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
    if name.ends_with(&["-", thread].concat()) {
        return Some(true);
    }
    name.contains(&["-", thread, "_"].concat()).then_some(false)
}

impl fmt::Display for CodexPartsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self {
            CodexPartsError::OtherThread(_) => "one of them is of another thread",
            CodexPartsError::NoFirst => {
                "the first one, whose name ends with the ID of the thread, is missing"
            }
            CodexPartsError::NoTime(_) => "one of them does not say when it begins",
            CodexPartsError::SameTime(_, _) => {
                "two of them begin at the same time and are not the same"
            }
        };
        write!(
            f,
            "the files of this Codex thread cannot be read as one: {reason}"
        )
    }
}

impl fmt::Debug for CodexPart<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexPart")
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
