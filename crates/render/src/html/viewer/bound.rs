//! How much of an entry a page of the viewer shows, so that a browser can take it whatever a transcript holds.

use std::fmt::{self, Write};

use register_adapters::Entry;

use super::super::{Texts, write_entry};
use super::Page;
use crate::visible;
use crate::words::Words;

/// The most text of one entry that is shown, in bytes as the transcript has them.
const ENTRY_BYTES: usize = 1024 * 1024;

/// What a path takes of the room beside its text, because an entry can have a great many short ones: about as much as the
/// markup of its line.
const PATH_BYTES: usize = 40;

/// An entry with as much of its text as is shown.
pub(super) struct Bounded {
    /// Without the arguments of a tool call.
    entry: Entry,
    /// The arguments as they are shown.
    args: Option<String>,
    /// What it takes of the room of a page.
    pub bytes: usize,
    left_out: usize,
}

impl Bounded {
    /// Cuts the texts to what is shown. The text of the entry goes before what is said about it, so that it is never
    /// missing.
    pub fn new(mut entry: Entry) -> Bounded {
        let mut room = Room {
            left: ENTRY_BYTES,
            left_out: 0,
        };
        let plain = str::floor_char_boundary;
        entry.text = room.take(entry.text, plain);
        if let Some(tool) = &mut entry.tool {
            tool.name = room.take(tool.name.take(), plain);
        }
        entry.id = room.take(entry.id, plain);
        if let Some(tool) = &mut entry.tool {
            tool.summary = room.take(tool.summary.take(), plain);
        }
        entry.files.retain(|path| room.takes_path(path));
        let mut args = None;
        if let Some(tool) = &mut entry.tool {
            args = room.take(tool.args.take().as_ref().map(visible::json), json_boundary);
            tool.result = room.take(tool.result.take(), plain);
        }
        Bounded {
            entry,
            args,
            bytes: ENTRY_BYTES.saturating_sub(room.left),
            left_out: room.left_out,
        }
    }

    /// Whether some of its text is not shown.
    pub fn is_cut(&self) -> bool {
        self.left_out > 0
    }

    pub fn write(
        &self,
        number: &Words,
        texts: &mut impl Texts,
        page: &mut Page<'_, impl Write>,
    ) -> fmt::Result {
        write_entry(number, &self.entry, self.args.as_deref(), texts, page)
    }

    /// Writes what is not shown, and how to get it, when there is such a thing.
    pub fn write_left_out(&self, key: &str, page: &mut Page<'_, impl Write>) -> fmt::Result {
        if !self.is_cut() {
            return Ok(());
        }
        page.ours("<p class=\"about\">")?;
        page.words(&super::count(self.left_out))?;
        page.ours(if self.left_out == 1 {
            " byte of this entry is left out, and a search does not look at it."
        } else {
            " bytes of this entry are left out, and a search does not look at them."
        })?;
        page.ours(" To print all of it, run <code>git register transcript ")?;
        page.text(key)?;
        page.ours("</code>.</p>\n")
    }
}

/// The room for the texts of an entry.
struct Room {
    left: usize,
    left_out: usize,
}

impl Room {
    /// The start of `text` that there is room for, or none when that is nothing: a text that is left out is not an empty one.
    /// After a text that was cut there is no room. `boundary` gives the last place up to a number of bytes at which the text
    /// can be cut.
    fn take(
        &mut self,
        text: Option<String>,
        boundary: impl Fn(&str, usize) -> usize,
    ) -> Option<String> {
        let mut text = text?;
        if let Some(left) = self.left.checked_sub(text.len()) {
            self.left = left;
            return Some(text);
        }
        let shown = text.get(..boundary(&text, self.left)).unwrap_or_default();
        self.left_out = self
            .left_out
            .saturating_add(text.len().saturating_sub(shown.len()));
        self.left = 0;
        text = shown.to_string();
        (!text.is_empty()).then_some(text)
    }

    /// Whether there is room for a path. One is never cut, because its start would be another path.
    fn takes_path(&mut self, path: &str) -> bool {
        let left = self.left.checked_sub(path.len().saturating_add(PATH_BYTES));
        self.left = left.unwrap_or(0);
        if left.is_none() {
            // With the end of its line, so that even an empty one is counted.
            self.left_out = self.left_out.saturating_add(path.len()).saturating_add(1);
        }
        left.is_some()
    }
}

/// The last place in JSON, up to `most` bytes, that is within no character and no escape of one.
fn json_boundary(json: &str, most: usize) -> usize {
    let mut end = 0;
    let mut rest = json;
    while let Some(first) = rest.chars().next() {
        let length = match first {
            '\\' if is_high_surrogate(rest) => 12,
            '\\' if rest.starts_with("\\u") => 6,
            '\\' => 2,
            _ => first.len_utf8(),
        };
        let next: usize = length.saturating_add(end);
        if next > most {
            break;
        }
        end = next;
        rest = rest.get(length..).unwrap_or_default();
    }
    end
}

/// Whether JSON begins with the first of the two escapes that stand for one character above U+FFFF.
fn is_high_surrogate(json: &str) -> bool {
    ["\\ud8", "\\ud9", "\\uda", "\\udb"]
        .iter()
        .any(|start| json.starts_with(start))
}
