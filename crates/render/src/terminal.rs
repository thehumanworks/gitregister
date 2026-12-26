//! Text for a terminal (ARCHITECTURE section 7.5).
//!
//! A command prints [`Safe`] values and nothing else. There is no way to make one that keeps a control character of
//! its input, whether the text comes from the source code or from a repository, so nobody has to remember which is
//! which:
//!
//! ```
//! use register_render::terminal::Safe;
//! assert_eq!(Safe::escape("a\u{1b}[2Jb").as_str(), "a\\u{1b}[2Jb");
//! ```
//!
//! [`Safe::line`] is asked for by its name where a tab has to stay: in a line of somebody's file.
//!
//! Its field is private, and no text turns into one by itself:
//!
//! ```compile_fail,E0423
//! use register_render::terminal::Safe;
//! let path = Safe("a\u{1b}[2Jb".to_string());
//! ```
//!
//! ```compile_fail,E0308
//! use register_render::terminal::Safe;
//! let path: Safe = "a\u{1b}[2Jb";
//! ```
//!
//! ```compile_fail,E0277
//! use register_render::terminal::Safe;
//! let path: Safe = String::from("a\u{1b}[2Jb").into();
//! ```

mod column;
mod session;

use std::fmt;

use register_core::json::Json;

use crate::visible::{self, is_hidden, push_json_escape};

pub use column::{Sessions, sessions_column};
pub use session::write_session;

/// Text that cannot make a terminal do anything but show it. A line break is escaped too, so it is one line at most.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Safe(String);

/// A colour that supports a word and never replaces one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colour {
    Green,
    Yellow,
    Red,
}

impl Safe {
    /// `text` with each character that a reader cannot see or that changes how its neighbours are shown (the list of
    /// ARCHITECTURE section 7.6), and each line break and tab, written as `\u{…}` with its number in hex.
    pub fn escape(text: &str) -> Safe {
        let mut safe = String::with_capacity(text.len());
        for c in text.chars() {
            if is_hidden(c) {
                safe.extend(c.escape_unicode());
            } else {
                safe.push(c);
            }
        }
        Safe(safe)
    }

    /// The same for a line of a file, whose tabs stay as they are.
    pub fn line(text: &str) -> Safe {
        let mut safe = String::with_capacity(text.len());
        for (at, part) in text.split('\t').enumerate() {
            if at > 0 {
                safe.push('\t');
            }
            safe.push_str(Safe::escape(part).as_str());
        }
        Safe(safe)
    }

    /// `value` as JSON on one line. The characters that `escape` replaces are written as JSON escapes, so a program that
    /// reads it gets the same value.
    pub fn json(value: &Json) -> Safe {
        Safe(visible::json(value))
    }

    /// Adds another safe text at the end.
    pub fn push(&mut self, other: &Safe) {
        self.0.push_str(&other.0);
    }

    /// The text in a colour. This is the only place that writes a control character.
    pub fn painted(self, colour: Colour) -> Safe {
        let code = match colour {
            Colour::Green => 32,
            Colour::Yellow => 33,
            Colour::Red => 31,
        };
        Safe(format!("\u{1b}[{code}m{}\u{1b}[0m", self.0))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Safe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Passes a JSON document on to `out` while it is written, with the characters that [`Safe::escape`] replaces as JSON
/// escapes. So a program that reads it gets the same value, and a terminal is only made to show it.
pub struct JsonText<'o, W>(&'o mut W);

impl<'o, W: fmt::Write> JsonText<'o, W> {
    /// What is written here has to be JSON without line breaks or tabs between its tokens, as `json::write` gives it. Then
    /// such a character can only be inside a string.
    pub fn new(out: &'o mut W) -> JsonText<'o, W> {
        JsonText(out)
    }
}

impl<W: fmt::Write> fmt::Write for JsonText<'_, W> {
    fn write_str(&mut self, json: &str) -> fmt::Result {
        let mut rest = json;
        while let Some((plain, hidden, after)) = split_at_hidden(rest) {
            self.0.write_str(plain)?;
            let mut escaped = String::new();
            push_json_escape(hidden, &mut escaped);
            self.0.write_str(&escaped)?;
            rest = after;
        }
        self.0.write_str(rest)
    }
}

/// The text before the first character that is not shown, that character, and the text after it.
fn split_at_hidden(text: &str) -> Option<(&str, char, &str)> {
    let (plain, rest) = text.split_at_checked(text.find(is_hidden)?)?;
    let mut chars = rest.chars();
    let hidden = chars.next()?;
    Some((plain, hidden, chars.as_str()))
}
