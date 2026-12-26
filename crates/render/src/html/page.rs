//! The only code that writes to an HTML page.
//!
//! `ours` takes markup of the program and `words` takes `Words`, which are made of nothing else. Any other text goes
//! through `text`, `line` or `block`, and becomes text content there: no tag and no comment. The one way for such a text into
//! an attribute is `attribute` of the viewer, which writes it with `text` between quotes of ours and each quote in it as
//! `&quot;`, so that it is the value of that attribute and nothing else.

use std::fmt::{self, Write};

use crate::visible::{EMPTY, Piece, blank_word, pieces};
use crate::words::Words;

/// How deep a page of the viewer lies.
#[derive(Clone, Copy)]
pub(super) enum Directories {
    None,
    Two,
}

/// An HTML page that is being written.
pub(super) struct Page<'o, W> {
    out: &'o mut W,
    /// The address of the first page of the viewer, seen from this page. A page that is a file has none.
    root: &'static str,
}

impl<'o, W: Write> Page<'o, W> {
    pub(super) fn new(out: &'o mut W) -> Page<'o, W> {
        Page { out, root: "" }
    }

    /// A page of the viewer that is this many directories below its first page. Its links are relative, so that they stay
    /// below the key of the run, which no page knows. They begin with a dot, because a colon in a first segment would end the
    /// name of a scheme.
    pub(super) fn below(directories: Directories, out: &'o mut W) -> Page<'o, W> {
        let root = match directories {
            Directories::None => "./",
            Directories::Two => "../../",
        };
        Page { out, root }
    }

    /// Writes the start of an address of the viewer.
    pub(super) fn root(&mut self) -> fmt::Result {
        self.out.write_str(self.root)
    }

    /// Writes markup of ours.
    pub(super) fn ours(&mut self, html: &'static str) -> fmt::Result {
        self.out.write_str(html)
    }

    /// Writes words of ours.
    pub(super) fn words(&mut self, words: &Words) -> fmt::Result {
        self.out.write_str(words.as_str())
    }

    /// Writes untrusted text as text content.
    pub(super) fn text(&mut self, text: &str) -> fmt::Result {
        for piece in pieces(text) {
            match piece {
                Piece::Text(text) => self.escaped(text)?,
                Piece::LineFeed => self.ours("\n")?,
                Piece::Tab => self.ours("\t")?,
                Piece::Hidden(c) => write!(self.out, "{}", c.escape_unicode())?,
            }
        }
        Ok(())
    }

    /// Writes untrusted text as an element inside a line.
    pub(super) fn line(&mut self, text: &str) -> fmt::Result {
        if let Some(word) = blank_word(text) {
            return self.ours(word);
        }
        // `dir` keeps text that runs from right to left from moving what stands beside it.
        self.ours("<code dir=\"auto\">")?;
        self.text(text)?;
        self.ours("</code>")
    }

    /// Writes untrusted text as a block with its spaces and line ends.
    pub(super) fn block(&mut self, text: &str) -> fmt::Result {
        if text.is_empty() {
            self.ours("<p>")?;
            self.ours(EMPTY)?;
            return self.ours("</p>\n");
        }
        // A reader drops a line feed that follows the tag, so there is always one of ours to drop.
        self.ours("<pre dir=\"auto\">\n")?;
        self.text(text)?;
        self.ours("</pre>\n")
    }

    /// Writes characters with those that HTML reads as markup as entities.
    fn escaped(&mut self, text: &str) -> fmt::Result {
        for part in text.split_inclusive(['&', '<', '>']) {
            let mut chars = part.chars();
            let entity = match chars.next_back() {
                Some('&') => "&amp;",
                Some('<') => "&lt;",
                Some('>') => "&gt;",
                _ => {
                    self.out.write_str(part)?;
                    continue;
                }
            };
            self.out.write_str(chars.as_str())?;
            self.ours(entity)?;
        }
        Ok(())
    }
}
