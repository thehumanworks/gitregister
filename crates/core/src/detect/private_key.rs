//! Row 1: PEM and PGP blocks that hold a private key.

use super::unit::{Memo, Unit};
use super::{Finding, PRIVATE_KEY};

const MAX_BLOCK: usize = 16_384;
const MIN_LABEL: usize = 11;
const MAX_LABEL: usize = 57;

pub(super) fn find(unit: &Unit) -> Vec<Finding> {
    let mut found = Vec::new();
    let mut lines = None;
    for gap in &unit.gaps {
        let mut body = Memo::new();
        for (start, after) in key_lines(gap.text, "-----BEGIN ") {
            // Where the end lines of the whole unit stand: one behind a marker still says that this is a block.
            let ends = lines.get_or_insert_with(|| -> Vec<(usize, usize)> {
                key_lines(unit.text, "-----END ").collect()
            });
            let after_in_unit = gap.offset.saturating_add(after);
            let next = ends.partition_point(|line| line.0 < after_in_unit);
            let end = match ends.get(next) {
                Some((start, end)) if *start <= after_in_unit.saturating_add(MAX_BLOCK) => {
                    end.saturating_sub(gap.offset)
                }
                _ => body.get(after, |at| gap.find(at, |byte| !is_body(byte))),
            };
            // A marker ends the block. The line itself holds no backslash.
            let end = if end < gap.text.len() {
                end
            } else {
                gap.value_end
            };
            found.push(gap.finding(start, end, PRIVATE_KEY));
        }
    }
    found
}

/// Start and end of every line that begins with `prefix` and names a private key.
fn key_lines(text: &str, prefix: &'static str) -> impl Iterator<Item = (usize, usize)> {
    text.match_indices(prefix).filter_map(move |(start, _)| {
        let after = text.get(start.saturating_add(prefix.len())..)?;
        let label_len = after
            .bytes()
            .take(MAX_LABEL)
            .take_while(|byte| matches!(byte, b'A'..=b'Z' | b'0'..=b'9' | b' '))
            .count();
        let (label, rest) = after.split_at_checked(label_len)?;
        let is_key = label.len() >= MIN_LABEL
            && (label.ends_with("PRIVATE KEY") || label.ends_with("PRIVATE KEY BLOCK"));
        let rest = rest.strip_prefix("-----")?;
        is_key.then(|| (start, text.len().saturating_sub(rest.len())))
    })
}

/// True for a byte that the text of a key and its headers can have, also when line breaks are escaped.
fn is_body(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'\t'..=b'\r' | b' ' | b'+' | b'/' | b'=' | b'\\' | b'-' | b':' | b','
        )
}
