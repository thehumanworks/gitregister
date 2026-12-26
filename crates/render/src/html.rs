//! A session as one self-contained HTML document (ARCHITECTURE section 7.6).

mod page;
pub mod viewer;

use std::fmt::{self, Write};

use register_adapters::{Entry, Kind};

use crate::session::{NO_ENTRIES, NO_TEXT, Value, WHOLE_SESSION, label, numbered};
use crate::visible;
use crate::words::Words;
use crate::{Kinds, Session};
use page::Page;

/// Writes a session as an HTML document to `out`.
///
/// `entries` are those of the stored transcript, or `None` when it is not local; then the page is a summary. They
/// are read twice, because the active time stands before them, and each is written before the next is read. Every text of
/// the session is text content, never markup. Entries of other kinds than `kinds` are left out; the facts at the top are
/// those of the whole session.
///
/// `started` is how many sessions this one started, or `None` when the register is too large to count them.
pub fn write_session(
    session: &Session<'_>,
    started: Option<u64>,
    entries: Option<impl Iterator<Item = Entry> + Clone>,
    kinds: Kinds,
    out: &mut impl Write,
) -> fmt::Result {
    let mut page = Page::new(out);
    // The policy in it lets nothing run and nothing load, should an escape ever be wrong.
    page.ours(include_str!("html/start.html"))?;
    page.ours("<title>")?;
    page.text(session.title())?;
    page.ours("</title>\n<style>\n")?;
    page.ours(include_str!("html/page.css"))?;
    page.ours("</style>\n</head>\n<body>\n<header>\n<h1 dir=\"auto\">")?;
    page.text(session.title())?;
    page.ours("</h1>\n<dl>\n")?;
    let mut facts = session.facts(entries.clone());
    facts.extend(session.family(started));
    for (name, value) in facts {
        page.ours("<div><dt>")?;
        page.ours(name)?;
        page.ours("</dt><dd>")?;
        write_value(&value, &mut page)?;
        page.ours("</dd></div>\n")?;
    }
    page.ours("</dl>\n</header>\n")?;
    if let Some(entries) = entries {
        write_entries(entries, kinds, &mut page)?;
    }
    page.ours("</body>\n</html>\n")
}

fn write_value(value: &Value<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    match value {
        Value::Ours(words) => page.words(words),
        Value::Text(text) => page.line(text),
        Value::Commits(commits) if commits.is_empty() => page.ours("none"),
        Value::Commits(commits) => {
            page.ours("<ul>")?;
            for commit in commits {
                page.ours("<li>")?;
                page.line(commit.as_str())?;
                page.ours("</li>")?;
            }
            page.ours("</ul>")
        }
    }
}

fn write_entries(
    entries: impl Iterator<Item = Entry>,
    kinds: Kinds,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    page.ours("<main>\n")?;
    if let Some(note) = kinds.note() {
        page.ours("<p>")?;
        page.ours(note)?;
        page.ours(WHOLE_SESSION)?;
        page.ours("</p>\n")?;
    }
    // A rule of the style sheet for each box hides the entries of its kind.
    page.ours("<div class=\"filter\">\n")?;
    for (kind, name) in [
        (Kind::Prompt, "Prompts"),
        (Kind::Tool, "Tool calls"),
        (Kind::Response, "Responses"),
    ] {
        if kinds.contains(kind) {
            page.ours("<label><input type=\"checkbox\" id=\"show-")?;
            page.ours(kind.as_str())?;
            page.ours("\" checked> ")?;
            page.ours(name)?;
            page.ours("</label>\n")?;
        }
    }
    page.ours("</div>\n<div class=\"entries\">\n")?;
    let mut is_empty = true;
    for (number, entry) in numbered(entries, kinds) {
        is_empty = false;
        let args = entry.tool.as_ref().and_then(|tool| tool.args.as_ref());
        let args = args.map(visible::json);
        let number = Words::number(number);
        write_entry(&number, &entry, args.as_deref(), &mut Plain, page)?;
    }
    if is_empty {
        page.ours("<p>")?;
        page.ours(NO_ENTRIES)?;
        page.ours("</p>\n")?;
    }
    page.ours("</div>\n</main>\n")
}

/// How the texts of an entry are written, in the order in which they stand on the page.
trait Texts {
    /// Writes a text inside a line.
    fn line(&mut self, text: &str, page: &mut Page<'_, impl Write>) -> fmt::Result;

    /// Writes a text with its spaces and line ends.
    fn block(&mut self, text: &str, page: &mut Page<'_, impl Write>) -> fmt::Result;

    /// Whether a part that can be folded shows this text at once.
    fn is_open(&self, text: &str) -> bool;
}

/// Writes each text as it is.
struct Plain;

impl Texts for Plain {
    fn line(&mut self, text: &str, page: &mut Page<'_, impl Write>) -> fmt::Result {
        page.line(text)
    }

    fn block(&mut self, text: &str, page: &mut Page<'_, impl Write>) -> fmt::Result {
        page.block(text)
    }

    fn is_open(&self, _: &str) -> bool {
        false
    }
}

/// Writes an entry, with `args` for the arguments of a tool call.
fn write_entry(
    number: &Words,
    entry: &Entry,
    args: Option<&str>,
    texts: &mut impl Texts,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    page.ours("<article class=\"")?;
    page.ours(entry.kind.as_str())?;
    page.ours("\" id=\"e")?;
    page.words(number)?;
    page.ours("\">\n<h2><a href=\"#e")?;
    page.words(number)?;
    page.ours("\">")?;
    page.words(number)?;
    page.ours(". ")?;
    page.ours(label(entry.kind))?;
    page.ours("</a>")?;
    let tool = entry.tool.as_ref();
    if let Some(name) = tool.and_then(|tool| tool.name.as_ref()) {
        page.ours(" ")?;
        texts.line(name, page)?;
    }
    page.ours("</h2>\n<p class=\"about\">")?;
    if let Some(tool) = tool {
        page.ours("<span class=\"")?;
        page.ours(tool.status.as_str())?;
        page.ours("\">")?;
        page.ours(tool.status.as_str())?;
        page.ours("</span>, ")?;
    }
    if let Some(at) = entry.at {
        page.ours("<time datetime=\"")?;
        page.words(&Words::rfc3339(at))?;
        page.ours("\">")?;
        page.words(&Words::time(at))?;
        page.ours("</time>, ")?;
    }
    match &entry.id {
        Some(id) => {
            page.ours("ID ")?;
            texts.line(id, page)?;
        }
        None => {
            page.ours("line ")?;
            page.words(&Words::number(entry.line))?;
        }
    }
    page.ours("</p>\n")?;
    match &entry.text {
        Some(text) => texts.block(text, page)?,
        None if entry.kind == Kind::Tool => {}
        None => {
            page.ours("<p>")?;
            page.ours(NO_TEXT)?;
            page.ours("</p>\n")?;
        }
    }
    if let Some(summary) = tool.and_then(|tool| tool.summary.as_ref()) {
        page.ours("<p>")?;
        texts.line(summary, page)?;
        page.ours("</p>\n")?;
    }
    if !entry.files.is_empty() {
        page.ours("<p>Files written:</p>\n<ul>\n")?;
        for path in &entry.files {
            page.ours("<li>")?;
            texts.line(path, page)?;
            page.ours("</li>\n")?;
        }
        page.ours("</ul>\n")?;
    }
    if let Some(tool) = tool {
        write_tool(args, tool.result.as_deref(), texts, page)?;
    }
    page.ours("</article>\n")
}

/// Writes what went into a tool call and what came out, folded.
fn write_tool(
    args: Option<&str>,
    result: Option<&str>,
    texts: &mut impl Texts,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    for (name, text) in [("Arguments", args), ("Result", result)] {
        let Some(text) = text else {
            continue;
        };
        page.ours(if texts.is_open(text) {
            "<details open><summary>"
        } else {
            "<details><summary>"
        })?;
        page.ours(name)?;
        page.ours("</summary>\n")?;
        texts.block(text, page)?;
        page.ours("</details>\n")?;
    }
    Ok(())
}
