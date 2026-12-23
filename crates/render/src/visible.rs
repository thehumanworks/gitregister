//! Untrusted text cut into pieces, so that no character of it is invisible or changes how its neighbours are shown
//! (ARCHITECTURE section 7.6). Both formats write a text from these pieces and from nothing else, and a terminal gets the
//! same characters escaped.

use std::iter;

use register_core::json::{Json, write};

/// A part of an untrusted text.
pub(crate) enum Piece<'a> {
    /// Characters that stand for themselves. A format still has to escape its own.
    Text(&'a str),
    /// The end of a line, however the source wrote it.
    LineFeed,
    Tab,
    /// A character to write as `\u{…}`, which is what its `escape_unicode` gives.
    Hidden(char),
}

/// The pieces of `text`, in order.
pub(crate) fn pieces(text: &str) -> impl Iterator<Item = Piece<'_>> {
    let mut rest = text;
    iter::from_fn(move || {
        let mut chars = rest.chars();
        let first = chars.next()?;
        let after = chars.as_str();
        let (piece, after) = match first {
            '\n' => (Piece::LineFeed, after),
            '\r' => (Piece::LineFeed, after.strip_prefix('\n').unwrap_or(after)),
            '\t' => (Piece::Tab, after),
            _ if is_hidden(first) => (Piece::Hidden(first), after),
            _ => {
                let end = rest.find(is_hidden).unwrap_or(rest.len());
                let (text, after) = rest.split_at_checked(end)?;
                (Piece::Text(text), after)
            }
        };
        rest = after;
        Some(piece)
    })
}

/// True for the characters that never stand for themselves: the controls, the line and paragraph separators, the
/// direction controls, and those that show nothing and so could hide a text from its reader. Joiners and variation
/// selectors are not among them, because scripts and emoji need them.
pub(crate) fn is_hidden(c: char) -> bool {
    matches!(
        c,
        '\0'..='\u{1f}'
            | '\u{7f}'..='\u{9f}'
            | '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

/// `value` as JSON on one line that reads to the same value and has no hidden character: each is written as a JSON
/// escape.
pub(crate) fn json(value: &Json) -> String {
    let mut shown = String::new();
    // In what `write` gives, such a character can only be inside a string.
    for c in write(value).chars() {
        if is_hidden(c) {
            push_json_escape(c, &mut shown);
        } else {
            shown.push(c);
        }
    }
    shown
}

/// Adds the character as a JSON string escapes it: with its number, and above U+FFFF as two surrogates.
pub(crate) fn push_json_escape(c: char, out: &mut String) {
    for unit in c.encode_utf16(&mut [0; 2]) {
        out.push_str(&format!("\\u{unit:04x}"));
    }
}

/// True for what `pieces` gives as a line feed or a tab, and for the space.
pub(crate) fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

/// What stands for a text that would show nothing on a line of its own.
pub(crate) fn blank_word(text: &str) -> Option<&'static str> {
    if text.is_empty() {
        Some(EMPTY)
    } else if text.chars().all(is_blank) {
        Some("(only spaces)")
    } else {
        None
    }
}

/// What stands for an empty text.
pub(crate) const EMPTY: &str = "(empty)";
