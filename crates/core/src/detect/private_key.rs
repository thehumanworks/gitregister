//! Row 1: PEM and PGP blocks that hold a private key.

use super::unit::{Memo, Unit};
use super::{Finding, PRIVATE_KEY};

const BEGIN: &str = "-----BEGIN ";
const END: &str = "-----END ";
const MAX_BLOCK: usize = 16_384;
const MIN_LABEL: usize = 11;
const MAX_LABEL: usize = 57;

pub(super) fn find(unit: &Unit) -> Vec<Finding> {
    let mut found = Vec::new();
    if unit.gaps().all(|gap| gap.places.begins.is_empty()) {
        return found;
    }
    // Where the end lines of the whole unit stand: one behind a marker still says that this is a block. The begin
    // lines come in the order of the text too, so an end line that one of them has passed is of no use to the next.
    let ends = unit.text.match_indices(END).map(|(start, _)| start);
    let mut ends = key_lines(unit.text, END, ends).peekable();
    for gap in unit.gaps() {
        let mut body = Memo::new();
        let begins = gap.places.begins.iter().copied();
        for (start, after) in key_lines(gap.text, BEGIN, begins) {
            let after_in_unit = gap.offset.saturating_add(after);
            while ends.next_if(|line| line.0 < after_in_unit).is_some() {}
            let end = match ends.peek() {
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

/// Start and end of those lines that name a private key. Each starts with `prefix`, at one of `starts`.
fn key_lines(
    text: &str,
    prefix: &'static str,
    starts: impl Iterator<Item = usize>,
) -> impl Iterator<Item = (usize, usize)> {
    starts.filter_map(move |start| {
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
