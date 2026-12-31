//! Keep the action of each reflog entry the drain asks for (ARCHITECTURE section 5.4).

use std::io::{self, BufRead, BufReader, Read};

/// Each entry is the commit name and a space, then the message. The drain considers only the action, up to
/// the first `: `. Keep that separator too, including when it straddles a read. Count the entire bounded input.
pub(super) fn actions(input: impl Read, out: &mut Vec<u8>) -> io::Result<usize> {
    let mut reader = BufReader::new(input);
    let mut bytes = 0_usize;
    let mut in_subject = false;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(bytes);
        }
        for part in chunk.split_inclusive(|byte| *byte == b'\n') {
            if !in_subject {
                for byte in part {
                    let separator = *byte == b' ' && out.last() == Some(&b':');
                    out.push(*byte);
                    if separator {
                        in_subject = true;
                        break;
                    }
                }
            }
            if in_subject && part.ends_with(b"\n") {
                out.push(b'\n');
                in_subject = false;
            }
        }
        let read = chunk.len();
        bytes = bytes.saturating_add(read);
        reader.consume(read);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Like a pipe, it can give only part of the next entry at a time.
    struct Pieces<'a> {
        left: &'a [u8],
        width: usize,
    }

    impl Read for Pieces<'_> {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            let length = self.width.min(to.len());
            self.left.read(&mut to[..length])
        }
    }

    // REQ-LINEAGE-001, REQ-NFR-004: the delimiter can fall across two reads. Keep every action, even a custom one
    // whose end would be lost by truncating the message, and leave untouched an entry without this delimiter.
    #[test]
    fn only_the_part_after_the_first_colon_and_space_goes() {
        let lines = b"a rebase (pick): one: two\nb \xff:three\nc : \nd :: \ne action:\nf end: last";
        let expected = b"a rebase (pick): \nb \xff:three\nc : \nd :: \ne action:\nf end: ";
        for width in 1..=lines.len() {
            let mut out = Vec::new();
            let read = actions(Pieces { left: lines, width }, &mut out).unwrap();
            assert_eq!(read, lines.len(), "{width}");
            assert_eq!(out, expected, "{width}");
        }
    }

    // REQ-NFR-004, REQ-STORE-004: the limit applies before discarding. A long action still ends in the right step.
    #[test]
    fn the_subject_counts_toward_the_limit_and_takes_no_space_of_its_own() {
        let action = format!("a {} (squash): ", "x".repeat(60_000));
        let input = format!("{action}{}\nb commit: last\n", "s".repeat(3 << 20));
        for limit in [100_000, usize::MAX] {
            let mut out = Vec::new();
            let read = actions(input.as_bytes().take(limit as u64), &mut out).unwrap();
            assert_eq!(read, input.len().min(limit));
            let suffix = if read == input.len() {
                "\nb commit: \n"
            } else {
                ""
            };
            assert_eq!(out, format!("{action}{suffix}").as_bytes());
            assert!(out.capacity() < 1 << 17);
        }
    }
}
