//! Row 13: passwords in URLs.

use super::unit::Unit;
use super::{Finding, URL_PASSWORD};

const MAX_SCHEME: usize = 16;

pub(super) fn find(unit: &Unit) -> Vec<Finding> {
    let mut found = Vec::new();
    for gap in &unit.gaps {
        // Neither a user nor a password holds a slash, so no byte is read for more than one of these.
        for (at, separator) in gap.text.match_indices("://") {
            if !ends_with_scheme(gap.before(at)) {
                continue;
            }
            let user = at.saturating_add(separator.len());
            let user_end = gap.find(user, |byte| byte == b':' || !is_part(byte));
            let Some(password) = gap.skip(user_end, ":") else {
                continue;
            };
            let end = gap.find(password, |byte| !is_part(byte));
            if end > password && gap.byte(end) == Some(b'@') {
                found.push(gap.finding(password, end, URL_PASSWORD));
            }
        }
    }
    found
}

/// True when the last 2 to 16 bytes of `text` are a scheme: a letter, then letters, digits, `+`, `.` or `-`.
fn ends_with_scheme(text: &[u8]) -> bool {
    text.iter()
        .rev()
        .take(MAX_SCHEME)
        .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-'))
        .skip(1)
        .any(u8::is_ascii_alphabetic)
}

/// True for a byte that a password may have, and a user too, but for the colon.
fn is_part(byte: u8) -> bool {
    !matches!(byte, b' ' | b'\t'..=b'\r' | b'/' | b'@' | b'"' | b'\'')
}
