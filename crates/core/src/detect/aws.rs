//! Rows 7 and 8: AWS access key IDs, and the secret key that follows one.

use super::unit::{Gap, Unit};
use super::{AWS_ACCESS_KEY, AWS_SECRET_KEY, Finding};

const MAX_DISTANCE: usize = 200;
const SECRET_LEN: usize = 40;

pub(super) fn find(unit: &Unit) -> Vec<Finding> {
    let mut found = Vec::new();
    // The part of the unit, up to and including its end, where a secret key may start. It can go on after a marker.
    let (mut from, mut to) = (1, 0);
    for gap in unit.gaps() {
        for at in gap.openings(b"A") {
            let Some(end) = access_key_end(gap, at) else {
                continue;
            };
            found.push(gap.finding(at, end, AWS_ACCESS_KEY));
            let end = gap.offset.saturating_add(end);
            // Every place is looked at once, however many keys stand before it.
            find_secret_keys(gap, from, to.min(end), &mut found);
            (from, to) = (end, end.saturating_add(MAX_DISTANCE));
        }
        find_secret_keys(gap, from, to, &mut found);
    }
    found
}

fn access_key_end(gap: &Gap, at: usize) -> Option<usize> {
    let is_key_byte = |byte: u8| byte.is_ascii_uppercase() || byte.is_ascii_digit();
    let body = gap.skip(at, "AKIA").or_else(|| gap.skip(at, "ASIA"))?;
    let end = gap.run(body, 16, is_key_byte);
    (end.saturating_sub(body) == 16 && !gap.continues(end, is_key_byte)).then_some(end)
}

fn is_base64(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/'
}

/// Adds the secret keys that start in the gap and, as places of the unit, at `from` or later and not after `to`.
fn find_secret_keys(gap: &Gap, from: usize, to: usize, found: &mut Vec<Finding>) {
    let is_near = |byte: u8| is_base64(byte) || byte == b'=';
    let first = from.saturating_sub(gap.offset);
    let last = match to.checked_sub(gap.offset) {
        Some(last) => last.min(gap.text.len()),
        None => return,
    };
    for at in first..=last {
        let before = at.checked_sub(1).and_then(|before| gap.byte(before));
        // At the start of a gap there is a marker before it, which counts as such a byte. The start of the unit
        // is no place after an access key.
        if before.is_none_or(is_near) {
            continue;
        }
        let end = gap.run(at, SECRET_LEN, is_base64);
        if end.saturating_sub(at) == SECRET_LEN && !gap.continues(end, is_near) {
            found.push(gap.finding(at, end, AWS_SECRET_KEY));
        }
    }
}
