//! Row 12: the credential of an `Authorization` header, in text and as a member of a JSON object.

use super::unit::{Gap, Memo, Unit};
use super::value::{Value, skip_blanks, skip_quote};
use super::{AUTHORIZATION, Finding};

const NAME: &str = "authorization";
const MAX_SCHEME: usize = 20;

pub(super) fn find(unit: &Unit) -> Vec<Finding> {
    let mut found = Vec::new();
    for gap in &unit.gaps {
        let mut stop = Memo::new();
        // The last stop that was seen, and where a value ends that stops there.
        let mut known = None;
        for at in gap.openings(b"aA") {
            let Some(start) = value_start(gap, at) else {
                continue;
            };
            let stop = stop.get(start, |at| {
                gap.find(at, |byte| matches!(byte, b'"' | b'\'' | b'\r' | b'\n'))
            });
            let end = match known {
                Some((known_stop, end)) if known_stop == stop => end,
                _ => value_end(gap, stop),
            };
            known = Some((stop, end));
            let is_cut = gap.before_marker && stop == gap.text.len();
            found.extend(credential(gap, Value::between(gap, start, end, is_cut)));
        }
    }
    found
}

/// The value after the name that starts at `at`.
fn value_start(gap: &Gap, at: usize) -> Option<usize> {
    let name_end = at.saturating_add(NAME.len());
    let name = gap.bytes().get(at..name_end)?;
    if !name.eq_ignore_ascii_case(NAME.as_bytes()) {
        return None;
    }
    let separator = skip_blanks(gap, skip_quote(gap, name_end))?;
    let after = gap
        .skip(separator, ":")
        .or_else(|| gap.skip(separator, "="))?;
    Some(skip_quote(gap, skip_blanks(gap, after)?))
}

/// Where a value ends that `stop` ends: without the backslashes of a quote or before a marker, and without the
/// blanks before that.
fn value_end(gap: &Gap, stop: usize) -> usize {
    let value = match gap.byte(stop) {
        Some(b'"' | b'\'') => {
            let value = gap.text.get(..stop).unwrap_or_default();
            value.trim_end_matches('\\')
        }
        Some(_) => gap.text.get(..stop).unwrap_or_default(),
        None => gap.text.get(..gap.value_end).unwrap_or_default(),
    };
    value.trim_end_matches([' ', '\t']).len()
}

/// The credential in the string that a JSON object holds under `authorization`.
pub(super) fn find_in_member(unit: &Unit) -> Option<Finding> {
    let gap = unit.gaps.first()?;
    credential(gap, Value::new(gap, 0, gap.text.len()))
}

/// The part of a value to be reported: what follows its scheme, or all of it.
fn credential(gap: &Gap, value: Value) -> Option<Finding> {
    let scheme_len = scheme_len(value.text);
    let is_scheme_alone = scheme_len > 0 && value.text.len() <= scheme_len.saturating_add(1);
    let credential = match value.text.as_bytes().get(scheme_len) {
        Some(b' ') if scheme_len > 0 && !is_scheme_alone => {
            value.after(scheme_len.saturating_add(1))
        }
        _ if is_scheme_alone && value.is_cut => return None,
        _ => value,
    };
    (!credential.text.is_empty() && !credential.is_reference())
        .then(|| gap.finding(credential.start, credential.end, AUTHORIZATION))
}

/// The length of the scheme that `value` starts with, such as `Bearer`, up to a space or the end; 0 if there is none.
fn scheme_len(value: &str) -> usize {
    let is_scheme_byte = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'-';
    let len = value
        .bytes()
        .take(MAX_SCHEME)
        .take_while(is_scheme_byte)
        .count();
    match value.as_bytes() {
        [first, ..]
            if first.is_ascii_alphabetic()
                && matches!(value.as_bytes().get(len), None | Some(b' ')) =>
        {
            len
        }
        _ => 0,
    }
}

/// True when the value of a member with this key is an `Authorization` header.
pub(super) fn is_name(key: &str) -> bool {
    let key = key.as_bytes();
    let before = key.len().checked_sub(NAME.len());
    before.is_some_and(|len| {
        key.get(len..)
            .is_some_and(|end| end.eq_ignore_ascii_case(NAME.as_bytes()))
            && matches!(key.get(..len), Some([] | [.., b'-']))
    })
}
