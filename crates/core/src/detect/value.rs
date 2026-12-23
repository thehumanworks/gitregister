//! What rows 12 and 14 share: the way from a name to its value, and the values that are no secrets.

use super::unit::Gap;

/// Values that say something about a secret and are none.
const WORDS: &[&str] = &[
    "true",
    "false",
    "null",
    "none",
    "nil",
    "undefined",
    "required",
    "optional",
    "string",
    "await",
    "new",
];

/// A value that has been read: the bytes of a gap from `start` up to `end`.
pub(super) struct Value<'t> {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) text: &'t str,
    /// It ends at a marker, and nobody knows how it went on.
    pub(super) is_cut: bool,
}

impl<'t> Value<'t> {
    /// The value from `start` up to `end`. If that is where the gap ends, a marker may cut it.
    pub(super) fn new(gap: &Gap<'t>, start: usize, end: usize) -> Self {
        let is_cut = gap.before_marker && end == gap.text.len();
        let end = if is_cut { gap.value_end } else { end };
        Value::between(gap, start, end, is_cut)
    }

    /// The bytes from `start` up to `end`; none if the end comes first.
    pub(super) fn between(gap: &Gap<'t>, start: usize, end: usize, is_cut: bool) -> Self {
        let end = end.max(start);
        Value {
            start,
            end,
            text: gap.text.get(start..end).unwrap_or_default(),
            is_cut,
        }
    }

    /// The value without its first `len` bytes.
    pub(super) fn after(self, len: usize) -> Self {
        Value {
            start: self.start.saturating_add(len),
            text: self.text.get(len..).unwrap_or_default(),
            ..self
        }
    }

    /// True for a reference to a secret that is kept elsewhere, and for a cut value that may have been one.
    pub(super) fn is_reference(&self) -> bool {
        is_reference(self.text) || (self.is_cut && self.text.starts_with(['$', '%', '<', '{']))
    }

    /// True for a word such as `null`, and for a cut value that may have been one.
    pub(super) fn is_word(&self) -> bool {
        WORDS.iter().any(|word| {
            let start = if self.is_cut {
                word.get(..self.text.len())
            } else {
                Some(*word)
            };
            start.is_some_and(|start| start.eq_ignore_ascii_case(self.text))
        })
    }
}

fn is_reference(value: &str) -> bool {
    if let Some(rest) = value.strip_prefix("${") {
        return !has_default(rest);
    }
    let variable = value
        .strip_prefix('%')
        .and_then(|rest| rest.strip_suffix('%'));
    value.starts_with("$(")
        || value.starts_with("{{")
        || value
            .strip_prefix('$')
            .or(variable)
            .is_some_and(is_identifier)
        || (value.starts_with('<') && value.ends_with('>'))
}

/// True when `rest`, which follows `${`, gives a default that is not empty, as in `${NAME:-default}`. That can be a
/// secret.
fn has_default(rest: &str) -> bool {
    let name_len = rest
        .bytes()
        .take(64)
        .take_while(|byte| is_identifier_byte(*byte))
        .count();
    let rest = rest.get(name_len..).unwrap_or_default();
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    rest.strip_prefix(['-', '=', '+'])
        .is_some_and(|default| !default.is_empty() && !default.starts_with('}'))
}

fn is_identifier(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.bytes().all(is_identifier_byte)
}

fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// A quote and the backslashes before it: one in ordinary text, more in text that was escaped.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Quote {
    pub(super) byte: u8,
    pub(super) backslashes: usize,
}

/// The most backslashes that a quote can have.
const MAX_BACKSLASHES: usize = 7;

/// The quote at `at`, one of `quotes`, and the place after it.
pub(super) fn quote_at(gap: &Gap, at: usize, quotes: &[u8]) -> Option<(Quote, usize)> {
    let end = gap.run(at, MAX_BACKSLASHES, |byte| byte == b'\\');
    let byte = gap.byte(end).filter(|byte| quotes.contains(byte))?;
    let backslashes = end.saturating_sub(at);
    Some((Quote { byte, backslashes }, end.saturating_add(1)))
}

/// The place after an optional `"` or `'`.
pub(super) fn skip_quote(gap: &Gap, at: usize) -> usize {
    quote_at(gap, at, b"\"'").map_or(at, |(_, after)| after)
}

/// The place after up to 8 spaces and tabs. With a ninth there is none.
pub(super) fn skip_blanks(gap: &Gap, at: usize) -> Option<usize> {
    let end = gap.run(at, 9, is_blank);
    (end.saturating_sub(at) < 9).then_some(end)
}

pub(super) fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}
