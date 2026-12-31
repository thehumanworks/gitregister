//! Reading the porcelain form of blame without the first lines of the commit messages.

use std::io::{self, Read};

/// Keep the keyword and the newline. Neither is present in a file line, which always starts with a tab.
/// Read from the caller's limited stream and return the count before any text was left out.
pub(super) fn skip(mut input: impl Read, out: &mut Vec<u8>) -> io::Result<usize> {
    const PREFIX: &[u8] = b"summary ";
    let mut buffer = [0; 8192];
    let mut total = 0;
    let mut start = out.len();
    loop {
        let count = match input.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
            Ok(0) => return Ok(total),
            Ok(n) => n,
        };
        total += count;
        for part in buffer[..count].split_inclusive(|byte| *byte == b'\n') {
            // The prefix itself can be split across reads. Keep that much of any line before deciding.
            let missing = PREFIX.len().saturating_sub(out.len() - start);
            let (first, rest) = part.split_at(missing.min(part.len()));
            out.extend_from_slice(first);
            let ends = part.ends_with(b"\n");
            if !out[start..].starts_with(PREFIX) {
                out.extend_from_slice(rest);
            } else if ends {
                out.push(b'\n');
            }
            if ends {
                start = out.len();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-QUERY-003: even a line that starts with the keyword is file content after the tab.
    #[test]
    fn only_a_summary_loses_its_text() {
        let given = b"header\nsummary message\n\tsummary contents\nsummary\nsummary \nfilename summary f\n\t\xff\nsummary last";
        let kept = b"header\nsummary \n\tsummary contents\nsummary\nsummary \nfilename summary f\n\t\xff\nsummary ";
        for cut in 0..=given.len() {
            let (left, right) = given.split_at(cut);
            let mut output = Vec::new();
            assert_eq!(skip(left.chain(right), &mut output).unwrap(), given.len());
            assert_eq!(output, kept, "read in two at byte {cut}");
        }
    }

    // REQ-QUERY-003, REQ-NFR-008: a long first line still counts towards the limit on the raw output.
    #[test]
    fn the_whole_message_counts_but_does_not_take_up_space() {
        let size = 4 * 1024 * 1024;
        let given = b"summary "
            .as_slice()
            .chain(io::repeat(b'a').take(size))
            .chain(b"\n\tline\n".as_slice());
        let mut output = Vec::new();
        let count = skip(given, &mut output).unwrap();
        assert!(output.len() < 1024);
        assert_eq!(output, b"summary \n\tline\n");
        assert_eq!(count as u64, size + output.len() as u64);
        assert!(output.capacity() < 1024);
    }
}
