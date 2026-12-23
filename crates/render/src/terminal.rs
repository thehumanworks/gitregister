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

use std::fmt;

use register_core::json::{Json, write};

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
    /// `text` with each control character (also escape, delete and the C1 range) and each bidirectional formatting
    /// character written as `\u{…}` with its number in hex.
    pub fn escape(text: &str) -> Safe {
        let mut safe = String::with_capacity(text.len());
        for c in text.chars() {
            if acts(c) {
                safe.extend(c.escape_unicode());
            } else {
                safe.push(c);
            }
        }
        Safe(safe)
    }

    /// `value` as JSON on one line. The characters that `escape` replaces are written as JSON escapes, so a program that
    /// reads it gets the same value.
    pub fn json(value: &Json) -> Safe {
        let mut safe = String::new();
        for c in write(value).chars() {
            // In what `write` gives, such a character can only be inside a string. All of them have at most 16 bits.
            if acts(c) {
                safe.push_str(&format!("\\u{:04x}", u32::from(c)));
            } else {
                safe.push(c);
            }
        }
        Safe(safe)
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

/// Whether a terminal does something else with the character than show it in its place.
fn acts(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}
