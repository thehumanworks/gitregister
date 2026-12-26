//! A session as text for a terminal: the facts and the structure of the Markdown page (ARCHITECTURE section 7.6).
//!
//! Only the title and headings of ours start at the edge. Labels stand two spaces in and every line of a text from outside
//! four, so no text can look like a heading or a label.

use std::fmt::{self, Write};

use register_adapters::{Entry, Kind, Status, Tool};

use super::{Colour, Safe};
use crate::session::{NO_ENTRIES, NO_TEXT, Value, WHOLE_SESSION, label, numbered};
use crate::visible::{self, Piece, blank_word, pieces};
use crate::words::Words;
use crate::{Kinds, Session};

/// The digits of a commit ID that are shown.
const COMMIT_DIGITS: usize = 12;

/// Writes a session to `out`, with colours when `has_colour` says so.
///
/// `entries` are those of the stored transcript, or `None` when it is not local; then this is a summary. They are read
/// twice, because the active time stands before them, and each is written before the next is read. Entries of other kinds
/// than `kinds` are left out; the facts at the top are those of the whole session.
///
/// `started` is how many sessions this one started, or `None` when the register is too large to count them.
pub fn write_session(
    session: &Session<'_>,
    started: Option<u64>,
    entries: Option<impl Iterator<Item = Entry> + Clone>,
    kinds: Kinds,
    has_colour: bool,
    out: &mut impl Write,
) -> fmt::Result {
    let mut page = Page { out, has_colour };
    page.line(session.title())?;
    page.ours("\n")?;
    let mut facts = session.facts(entries.clone());
    facts.extend(session.family(started));
    for (name, value) in facts {
        write!(page.out, "  {name:14}  ")?;
        write_value(&value, &mut page)?;
    }
    let Some(entries) = entries else {
        return Ok(());
    };
    if let Some(note) = kinds.note() {
        page.ours("\n")?;
        page.ours(note)?;
        page.ours(WHOLE_SESSION)?;
        page.ours("\n")?;
    }
    let mut is_empty = true;
    for (number, entry) in numbered(entries, kinds) {
        is_empty = false;
        write_entry(number, &entry, &mut page)?;
    }
    if is_empty {
        page.ours("\n")?;
        page.ours(NO_ENTRIES)?;
        page.ours("\n")?;
    }
    Ok(())
}

fn write_value(value: &Value<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    match value {
        Value::Ours(words) => page.words(words)?,
        Value::Text(text) => return page.line(text),
        Value::Commits(commits) if commits.is_empty() => page.ours("none")?,
        Value::Commits(commits) => {
            for (index, commit) in commits.iter().enumerate() {
                if index > 0 {
                    page.ours(", ")?;
                }
                let id = commit.as_str();
                let id = id.get(..COMMIT_DIGITS).unwrap_or(id);
                page.out.write_str(Safe::escape(id).as_str())?;
            }
        }
    }
    page.ours("\n")
}

fn write_entry(number: u64, entry: &Entry, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("\n")?;
    let name = format!("{number}. {}", label(entry.kind));
    page.coloured(&name, Some(Colour::Green))?;
    if let Some(at) = entry.at {
        page.ours(", ")?;
        page.words(&Words::time(at))?;
    }
    if entry.id.is_none() {
        page.ours(", line ")?;
        page.words(&Words::number(entry.line))?;
    }
    page.ours("\n")?;
    if let Some(id) = &entry.id {
        page.ours("  ID       ")?;
        page.line(id)?;
    }
    if let Some(tool) = &entry.tool {
        if let Some(name) = &tool.name {
            page.ours("  Tool     ")?;
            page.line(name)?;
        }
        page.ours("  Status   ")?;
        page.coloured(tool.status.as_str(), colour_of(tool.status))?;
        page.ours("\n")?;
        if let Some(summary) = &tool.summary {
            page.ours("  Summary  ")?;
            page.line(summary)?;
        }
    }
    if !entry.files.is_empty() {
        page.ours("  Files written\n")?;
        for path in &entry.files {
            page.ours("    ")?;
            page.line(path)?;
        }
    }
    match &entry.text {
        Some(text) => page.block(text)?,
        None if entry.kind == Kind::Tool => {}
        None => {
            page.ours("    ")?;
            page.ours(NO_TEXT)?;
            page.ours("\n")?;
        }
    }
    entry
        .tool
        .as_ref()
        .map_or(Ok(()), |tool| write_tool(tool, page))
}

/// Writes what went into a tool call and what came out.
fn write_tool(tool: &Tool, page: &mut Page<'_, impl Write>) -> fmt::Result {
    if let Some(args) = &tool.args {
        page.ours("  Arguments\n")?;
        page.block(&visible::json(args))?;
    }
    if let Some(result) = &tool.result {
        page.ours("  Result\n")?;
        page.block(result)?;
    }
    Ok(())
}

fn colour_of(status: Status) -> Option<Colour> {
    match status {
        Status::Failure => Some(Colour::Red),
        Status::Pending | Status::Cancelled => Some(Colour::Yellow),
        Status::Success | Status::Unknown => None,
    }
}

/// The text that is being written. Text from outside goes through `line` or `block`.
struct Page<'o, W> {
    out: &'o mut W,
    has_colour: bool,
}

impl<W: Write> Page<'_, W> {
    /// Writes text of ours.
    fn ours(&mut self, text: &'static str) -> fmt::Result {
        self.out.write_str(text)
    }

    /// Writes words of ours.
    fn words(&mut self, words: &Words) -> fmt::Result {
        self.out.write_str(words.as_str())
    }

    /// Writes a word that may have a colour.
    fn coloured(&mut self, word: &str, colour: Option<Colour>) -> fmt::Result {
        let word = Safe::escape(word);
        let word = match colour.filter(|_| self.has_colour) {
            Some(colour) => word.painted(colour),
            None => word,
        };
        self.out.write_str(word.as_str())
    }

    /// Writes untrusted text to the end of the line, whatever it has in it.
    fn line(&mut self, text: &str) -> fmt::Result {
        let shown = Safe::escape(blank_word(text).unwrap_or(text));
        self.out.write_str(shown.as_str())?;
        self.ours("\n")
    }

    /// Writes untrusted text line by line, each four spaces in. It keeps its tabs, because code is indented with them and
    /// they neither move the cursor back nor hide anything.
    fn block(&mut self, text: &str) -> fmt::Result {
        let text = blank_word(text).unwrap_or(text);
        let mut is_at_start = true;
        for piece in pieces(text) {
            if matches!(piece, Piece::LineFeed) {
                self.ours("\n")?;
                is_at_start = true;
                continue;
            }
            if is_at_start {
                self.ours("    ")?;
                is_at_start = false;
            }
            match piece {
                Piece::Text(text) => self.out.write_str(text)?,
                Piece::Tab => self.ours("\t")?,
                Piece::Hidden(c) => write!(self.out, "{}", c.escape_unicode())?,
                Piece::LineFeed => {}
            }
        }
        if is_at_start {
            // The last line feed of the text ended its last line.
            return Ok(());
        }
        self.ours("\n")
    }
}
