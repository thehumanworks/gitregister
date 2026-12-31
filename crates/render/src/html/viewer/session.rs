//! The page of a session: what is known of it, then its log.

mod metadata;

use std::fmt::{self, Write};
use std::num::NonZeroUsize;

use register_adapters::{Entry, Kind, Links};
use register_core::http::View;
use register_core::ids::SessionKey;
use register_core::query::SessionFacts;
use register_core::record::derive_title;

use super::bound::Bounded;
use super::search::{MOST_MATCHES, Marks, Place, Survey};
use super::shown::Content;
use super::{Directories, Page, Register, attribute, count, end, start, start_link};
use crate::Kinds;
use crate::session::{NO_ENTRIES, numbered};
use crate::shown::{NEWER_RECORDS, Shown, State, short};
use crate::words::Words;

/// A title can fill the entire phone screen. Keep its full text in the tab and the details.
const HEADING_CHARS: usize = 72;

/// What the page of a session is made of, without its entries.
#[derive(Clone, Copy)]
pub struct SessionPage<'a> {
    pub facts: &'a SessionFacts,
    pub content: Content<'a>,
    /// The commits that the session is linked to.
    pub links: Links<'a>,
    /// How many sessions it started. None when the register is too large to count them.
    pub started: Option<u64>,
    /// What to show of the log.
    pub view: &'a View,
    pub register: Register,
}

/// Writes the page of a session.
///
/// `entries` are those of the stored transcript, or none when it is not here. They are read several times: for the active
/// time, to count, and to write those of one page. When the ledger says that the session was purged or that no snapshot of
/// it is left, no entry is shown.
pub fn session_page(
    session: &SessionPage<'_>,
    entries: Option<impl Iterator<Item = Entry> + Clone>,
    out: &mut impl Write,
) -> fmt::Result {
    let mut page = Page::below(Directories::Two, out);
    let shown = Shown {
        facts: session.facts,
        content: session.content,
    };
    let key = &session.facts.key;
    let title = shown.manifest().and_then(|manifest| {
        manifest
            .title()
            .filter(|title| !title.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| derive_title(manifest.prompt()?.start()))
    });
    let entries = entries.filter(|_| shown.manifest().is_some());
    start(title.as_deref().unwrap_or(key.as_str()), &mut page)?;
    page.ours("<h1><bdi>")?;
    let full_title = if let Some(title) = title.as_deref() {
        if let Some(prefix) = heading_prefix(title) {
            page.text(prefix)?;
            page.ours("…")?;
            Some(title)
        } else {
            page.text(title)?;
            None
        }
    } else {
        page.ours("Session ")?;
        page.text(short(key.id().as_str()))?;
        None
    };
    page.ours("</bdi></h1>\n")?;
    page.ours(if entries.is_some() {
        "<div class=\"reader\">\n<header>\n"
    } else {
        "<div class=\"reader summary\">\n<header>\n"
    })?;
    metadata::facts(session, &shown, entries.clone(), full_title, &mut page)?;
    if session.facts.newer_format {
        page.ours("<p>")?;
        page.ours(NEWER_RECORDS)?;
        page.ours("</p>\n")?;
    }
    if matches!(shown.state(), State::NotHere | State::Older) {
        page.ours(
            "<p>To get the current transcript from a remote that has it, run <code>git register transcript --fetch ",
        )?;
        page.text(key.as_str())?;
        page.ours("</code>. The viewer fetches nothing.</p>\n")?;
    }
    page.ours("</header>\n")?;
    if let Some(entries) = entries {
        log(key, session.view, entries, &mut page)?;
    }
    page.ours("</div>\n")?;
    end(session.register, &mut page)
}

/// A long title ends at a word boundary unless that would lose most of the heading.
fn heading_prefix(title: &str) -> Option<&str> {
    let (end, next) = title.char_indices().nth(HEADING_CHARS)?;
    let prefix = title.get(..end)?;
    let whole_words = prefix
        .rsplit_once(char::is_whitespace)
        .map(|(start, _)| start)
        .filter(|start| !next.is_whitespace() && start.chars().count() >= HEADING_CHARS / 2);
    Some(whole_words.unwrap_or(prefix).trim_end())
}

/// Writes the log: the filter with the search, and the entries of one page.
fn log(
    key: &SessionKey,
    view: &View,
    entries: impl Iterator<Item = Entry> + Clone,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    let words = view.kinds().iter();
    let kinds: Vec<Kind> = words.filter_map(|word| Kind::parse(word)).collect();
    let kinds = Kinds::new(&kinds).unwrap_or(Kinds::ALL);
    let survey = numbered(entries.clone(), kinds).map(|(_, entry)| entry);
    let survey = Survey::of(survey, view.find())?;
    let place = survey.place(view);
    let id = key.id().as_str();

    page.ours("<main>\n<div class=\"bar\">\n")?;
    form(id, view, kinds, page)?;
    if view.find().is_some() {
        matches(id, view, &survey, &place, page)?;
    }
    page.ours("</div>\n")?;
    if let Some(note) = kinds.note() {
        page.ours("<p>")?;
        page.ours(note)?;
        page.ours(" Totals cover the whole session.</p>\n")?;
    }
    pages(id, view, &survey, &place, page)?;
    let mut marks = Marks::new(view.find(), place.before, place.active);
    let on_page = numbered(entries, kinds)
        .skip(place.entries_before)
        .take(place.entries);
    for (number, entry) in on_page {
        let entry = Bounded::new(entry);
        entry.write(&Words::number(number), &mut marks, page)?;
        entry.write_left_out(key.as_str(), page)?;
    }
    if survey.entries == 0 {
        page.ours("<p>")?;
        page.ours(NO_ENTRIES)?;
        page.ours("</p>\n")?;
    }
    pages(id, view, &survey, &place, page)?;
    page.ours("</main>\n")
}

/// Writes the form that asks for the same session with other kinds or another search.
fn form(id: &str, view: &View, kinds: Kinds, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("<form action=\"")?;
    page.root()?;
    page.ours("view/session/")?;
    page.text(id)?;
    page.ours("#match\">\n")?;
    for (kind, name) in [
        (Kind::Prompt, " Prompts"),
        (Kind::Tool, " Tool calls"),
        (Kind::Response, " Responses"),
    ] {
        page.ours("<label><input type=\"checkbox\" name=\"kind\" value=\"")?;
        page.ours(kind.as_str())?;
        page.ours(if kinds.contains(kind) {
            "\" checked>"
        } else {
            "\">"
        })?;
        page.ours(name)?;
        page.ours("</label>\n")?;
    }
    page.ours("<label>Find <input type=\"search\" name=\"find\" maxlength=\"200\" value=\"")?;
    attribute(view.find().unwrap_or_default(), page)?;
    page.ours("\"></label>\n<button>Apply</button>\n</form>\n")
}

/// Writes which match is the active one, with links to its neighbours.
fn matches(
    id: &str,
    view: &View,
    survey: &Survey,
    place: &Place,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    let to = |number: Option<NonZeroUsize>| number.map(|number| view.at_match(number));
    page.ours("<p class=\"matches\">")?;
    if let Some(before) = to(place.match_before()) {
        view_link(id, &before, "#match", page)?;
        page.ours("Match before</a> ")?;
    }
    match place.active {
        _ if place.matches == 0 => page.ours("no match")?,
        Some(active) => {
            page.words(&count(active))?;
            page.ours(" of ")?;
            page.words(&count(place.matches))?;
        }
        None => {
            page.ours("none on this page, of ")?;
            page.words(&count(place.matches))?;
        }
    }
    if survey.is_cut {
        page.ours(" (there are more: only the first ")?;
        page.words(&count(MOST_MATCHES))?;
        page.ours(" are counted and marked, so narrow the search)")?;
    }
    match survey.cut_entries {
        0 => {}
        1 => page.ours(" (1 entry is cut, and what is left out of it was not searched)")?,
        more => {
            page.ours(" (")?;
            page.words(&count(more))?;
            page.ours(" entries are cut, and what is left out of them was not searched)")?;
        }
    }
    if let Some(after) = to(place.match_after()) {
        page.ours(" ")?;
        view_link(id, &after, "#match", page)?;
        page.ours("Match after</a>")?;
    }
    page.ours("</p>\n")
}

/// Writes which entries the page has, with links to its neighbours, when there is more than one page.
fn pages(
    id: &str,
    view: &View,
    survey: &Survey,
    place: &Place,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    if place.pages < 2 {
        return Ok(());
    }
    let to = |number: Option<NonZeroUsize>| number.map(|number| view.on_page(number));
    page.ours("<nav class=\"pages\">\n")?;
    if let Some(before) = to(place.page_before()) {
        view_link(id, &before, "", page)?;
        page.ours("Page before</a>\n")?;
    }
    page.ours("<span>Page ")?;
    page.words(&count(place.page.get()))?;
    page.ours(" of ")?;
    page.words(&count(place.pages))?;
    page.ours(": entries ")?;
    page.words(&count(place.entries_before.saturating_add(1)))?;
    page.ours(" to ")?;
    page.words(&count(place.entries_before.saturating_add(place.entries)))?;
    page.ours(" of ")?;
    page.words(&count(survey.entries))?;
    page.ours("</span>\n")?;
    if let Some(after) = to(place.page_after()) {
        view_link(id, &after, "", page)?;
        page.ours("Page after</a>\n")?;
    }
    page.ours("</nav>\n")
}

fn view_link(
    id: &str,
    view: &View,
    anchor: &'static str,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    start_link("view/session/", &[id, "?", &view.to_query(), anchor], page)
}
