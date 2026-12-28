//! The only code that writes to a Markdown page.
//!
//! `ours` takes words of the program and `words` takes `Words`, which are made of nothing else. Any other text goes
//! through `span` or `block`, and stands inside code there.

use std::fmt::{self, Write};

use register_core::json::Json;

use crate::visible::{self, EMPTY, Piece, blank_word, is_blank, is_hidden, pieces};
use crate::words::Words;

/// The longest run of backticks that is written as it is. A delimiter is one longer.
///
/// Readers have limits of their own. The one of GitHub, cmark-gfm, takes no delimiter of a span over 80 backticks,
/// and it lets 255 backticks end every fence that is longer than that. So the rest of a longer run is written as
/// `\u{60}`; otherwise the text after it would be read as Markdown.
const MAX_RUN: usize = 79;

/// A Markdown page that is being written.
pub(crate) struct Page<'o, W> {
    out: &'o mut W,
    max_text: Option<usize>,
}

impl<'o, W: Write> Page<'o, W> {
    /// A page that shows at most `max_text` bytes of one untrusted text.
    pub(crate) fn new(out: &'o mut W, max_text: Option<usize>) -> Page<'o, W> {
        Page { out, max_text }
    }

    /// Writes Markdown of ours.
    pub(crate) fn ours(&mut self, markdown: &'static str) -> fmt::Result {
        self.out.write_str(markdown)
    }

    /// Writes words of ours.
    pub(crate) fn words(&mut self, words: &Words) -> fmt::Result {
        self.out.write_str(words.as_str())
    }

    /// Writes untrusted text as a code span, on one line.
    pub(crate) fn span(&mut self, text: &str) -> fmt::Result {
        let (shown, left_out) = cut(text, self.max_text);
        if let Some(word) = blank_word(shown) {
            if !shown.is_empty() || left_out == 0 {
                self.ours(word)?;
            }
        } else {
            let delimiter = longest_run(shown).saturating_add(1);
            let is_at_edge = |c| c == '`' || is_blank(c);
            // A reader takes one space from each end when there is one at both.
            let is_padded = shown.starts_with(is_at_edge) || shown.ends_with(is_at_edge);
            self.backticks(delimiter)?;
            if is_padded {
                self.ours(" ")?;
            }
            self.content(shown, " ", " ")?;
            if is_padded {
                self.ours(" ")?;
            }
            self.backticks(delimiter)?;
        }
        if left_out > 0 {
            self.ours(" ")?;
            self.words(&Words::left_out(left_out))?;
        }
        Ok(())
    }

    /// Writes untrusted text as a fenced block with this word after the fence. It has to start at the start of a
    /// line, outside any list.
    pub(super) fn block(&mut self, info: &'static str, text: &str) -> fmt::Result {
        let (shown, left_out) = cut(text, self.max_text);
        if !shown.is_empty() {
            let fence = longest_run(shown).saturating_add(1).max(3);
            self.backticks(fence)?;
            self.ours(info)?;
            self.ours("\n")?;
            self.content(shown, "\n", "\t")?;
            if !shown.ends_with(['\n', '\r']) {
                self.ours("\n")?;
            }
            self.backticks(fence)?;
            self.ours("\n")?;
        } else if left_out == 0 {
            self.ours(EMPTY)?;
            self.ours("\n")?;
        }
        if left_out > 0 {
            self.ours("\n")?;
            self.words(&Words::left_out(left_out))?;
            self.ours("\n")?;
        }
        Ok(())
    }

    /// Writes a value as a block of JSON that reads to the same value.
    pub(super) fn json(&mut self, value: &Json) -> fmt::Result {
        let mut json = String::new();
        let mut run = 0;
        for c in visible::json(value).chars() {
            run = next_run(run, c);
            if run > MAX_RUN {
                // What `block` would write for the rest of a long run is no escape of JSON.
                visible::push_json_escape(c, &mut json);
            } else {
                json.push(c);
            }
        }
        self.block("json", &json)
    }

    /// Writes what stands between the delimiters.
    fn content(&mut self, text: &str, line_feed: &'static str, tab: &'static str) -> fmt::Result {
        for piece in pieces(text) {
            match piece {
                Piece::Text(text) if longest_run(text) < MAX_RUN => self.out.write_str(text)?,
                Piece::Text(text) => {
                    let mut run = 0;
                    for c in text.chars() {
                        run = next_run(run, c);
                        if run > MAX_RUN {
                            write!(self.out, "{}", c.escape_unicode())?;
                        } else {
                            self.out.write_char(c)?;
                        }
                    }
                }
                Piece::LineFeed => self.ours(line_feed)?,
                Piece::Tab => self.ours(tab)?,
                Piece::Hidden(c) => write!(self.out, "{}", c.escape_unicode())?,
            }
        }
        Ok(())
    }

    fn backticks(&mut self, count: usize) -> fmt::Result {
        (0..count).try_for_each(|_| self.out.write_char('`'))
    }
}

/// The backticks that end at `c`, after `run` of them.
fn next_run(run: usize, c: char) -> usize {
    if c == '`' { run.saturating_add(1) } else { 0 }
}

/// The longest run of backticks that `content` writes for `text`.
fn longest_run(text: &str) -> usize {
    let mut longest = 0;
    let mut run: usize = 0;
    for byte in text.bytes() {
        run = if byte == b'`' {
            run.saturating_add(1)
        } else {
            0
        };
        longest = run.max(longest);
    }
    longest.min(MAX_RUN)
}

/// The start of `text` that takes at most `max` bytes as `content` writes it, and how many bytes of `text` follow.
fn cut(text: &str, max: Option<usize>) -> (&str, usize) {
    let Some(max) = max else {
        return (text, 0);
    };
    let (mut size, mut run) = (0_usize, 0);
    for (at, c) in text.char_indices() {
        run = next_run(run, c);
        let is_escaped = run > MAX_RUN || (is_hidden(c) && !is_blank(c));
        size = size.saturating_add(if is_escaped {
            c.escape_unicode().len()
        } else {
            c.len_utf8()
        });
        if size > max {
            let shown = text.get(..at).unwrap_or_default();
            return (shown, text.len().saturating_sub(shown.len()));
        }
    }
    (text, 0)
}
