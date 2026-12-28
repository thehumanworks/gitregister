//! A session as Markdown, for people and for the forges (ARCHITECTURE section 7.6).

pub(crate) mod page;

use std::fmt::{self, Write};

use register_adapters::{Entry, Kind, Tool};

use crate::session::{NO_ENTRIES, NO_TEXT, Value, WHOLE_SESSION, label, numbered};
use crate::words::Words;
use crate::{Kinds, Session};
use page::Page;

/// The digits of a commit ID that are shown.
const COMMIT_DIGITS: usize = 12;

/// What a Markdown page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// The entries to show. The facts at the top are those of the whole session.
    pub kinds: Kinds,
    /// The most bytes that one text from outside takes, without what delimits it. A longer one is cut, and the page
    /// says how much was left out. `None` cuts nothing.
    pub max_text: Option<usize>,
}

/// Writes a session as Markdown to `out`.
///
/// `entries` are those of the stored transcript, or `None` when it is not local; then the page is a summary. They
/// are read twice, because the active time stands before them, and each is written before the next is read. Every text of
/// the session stands inside code.
///
/// `started` is how many sessions this one started, or `None` when the register is too large to count them.
pub fn write_session(
    session: &Session<'_>,
    started: Option<u64>,
    entries: Option<impl Iterator<Item = Entry> + Clone>,
    options: Options,
    out: &mut impl Write,
) -> fmt::Result {
    let mut page = Page::new(out, options.max_text);
    page.ours("# ")?;
    page.span(session.title())?;
    page.ours("\n\n")?;
    let mut facts = session.facts(entries.clone());
    facts.extend(session.family(started));
    for (name, value) in facts {
        page.ours("- ")?;
        page.ours(name)?;
        page.ours(": ")?;
        write_value(&value, &mut page)?;
        page.ours("\n")?;
    }
    let Some(entries) = entries else {
        return Ok(());
    };
    if let Some(note) = options.kinds.note() {
        page.ours("\n")?;
        page.ours(note)?;
        page.ours(WHOLE_SESSION)?;
        page.ours("\n")?;
    }
    let mut is_empty = true;
    for (number, entry) in numbered(entries, options.kinds) {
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
        Value::Ours(words) => page.words(words),
        Value::Text(text) => page.span(text),
        Value::Commits(commits) if commits.is_empty() => page.ours("none"),
        Value::Commits(commits) => {
            for (index, commit) in commits.iter().enumerate() {
                if index > 0 {
                    page.ours(", ")?;
                }
                let id = commit.as_str();
                page.span(id.get(..COMMIT_DIGITS).unwrap_or(id))?;
            }
            Ok(())
        }
    }
}

fn write_entry(number: u64, entry: &Entry, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("\n## ")?;
    page.words(&Words::number(number))?;
    page.ours(". ")?;
    page.ours(label(entry.kind))?;
    if let Some(at) = entry.at {
        page.ours(", ")?;
        page.words(&Words::time(at))?;
    }
    if entry.id.is_none() {
        page.ours(", line ")?;
        page.words(&Words::number(entry.line))?;
    }
    page.ours("\n")?;

    if entry.id.is_some() || entry.tool.is_some() || !entry.files.is_empty() {
        page.ours("\n")?;
    }
    if let Some(id) = &entry.id {
        write_item("- ID: ", id, page)?;
    }
    if let Some(tool) = &entry.tool {
        if let Some(name) = &tool.name {
            write_item("- Tool: ", name, page)?;
        }
        page.ours("- Status: ")?;
        page.ours(tool.status.as_str())?;
        page.ours("\n")?;
        if let Some(summary) = &tool.summary {
            write_item("- Summary: ", summary, page)?;
        }
    }
    if !entry.files.is_empty() {
        page.ours("- Files written:\n")?;
        for path in &entry.files {
            write_item("  - ", path, page)?;
        }
    }
    match &entry.text {
        Some(text) => {
            page.ours("\n")?;
            page.block("text", text)?;
        }
        None if entry.kind == Kind::Tool => {}
        None => {
            page.ours("\n")?;
            page.ours(NO_TEXT)?;
            page.ours("\n")?;
        }
    }
    entry
        .tool
        .as_ref()
        .map_or(Ok(()), |tool| write_tool(tool, page))
}

fn write_item(start: &'static str, text: &str, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours(start)?;
    page.span(text)?;
    page.ours("\n")
}

/// Writes what went into a tool call and what came out.
fn write_tool(tool: &Tool, page: &mut Page<'_, impl Write>) -> fmt::Result {
    if let Some(args) = &tool.args {
        page.ours("\nArguments:\n\n")?;
        page.json(args)?;
    }
    if let Some(result) = &tool.result {
        page.ours("\nResult:\n\n")?;
        page.block("text", result)?;
    }
    Ok(())
}
