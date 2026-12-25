//! The page of a session: what is known of it, then its log.

use std::borrow::Cow;
use std::fmt::{self, Write};
use std::num::NonZeroUsize;

use register_adapters::{Entry, Kind, Links};
use register_core::http::View;
use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::query::{SessionFacts, Standing};
use register_core::record::Manifest;

use super::super::write_value;
use super::bound::Bounded;
use super::search::{MOST_MATCHES, Marks, Place, Survey};
use super::shown::{Content, Shown};
use super::{
    NEWER_RECORDS, Page, Register, attribute, count, end, end_fact, start, start_fact, start_link,
};
use crate::session::{NO_ENTRIES, Value, WHOLE_SESSION, numbered};
use crate::words::Words;
use crate::{Kinds, Session};

/// What the page of a session is made of, without its entries.
#[derive(Clone, Copy)]
pub struct SessionPage<'a> {
    pub facts: &'a SessionFacts,
    pub content: Content<'a>,
    /// The commits that the session is linked to.
    pub links: Links<'a>,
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
    let mut page = Page::new(out);
    let shown = Shown {
        facts: session.facts,
        content: session.content,
    };
    let key = &session.facts.key;
    let title = shown.manifest().and_then(Manifest::title);
    let title = title.unwrap_or(key.as_str());
    let entries = entries.filter(|_| shown.manifest().is_some());
    start(title, &mut page)?;
    page.ours("<header>\n<h1><bdi>")?;
    page.text(title)?;
    page.ours("</bdi></h1>\n<dl>\n")?;
    facts(session, &shown, entries.clone(), &mut page)?;
    page.ours("</dl>\n")?;
    if session.facts.newer_format {
        page.ours("<p>")?;
        page.ours(NEWER_RECORDS)?;
        page.ours("</p>\n")?;
    }
    if shown.is_elsewhere() {
        page.ours("<p>The transcript is not in this clone. To get it from a remote that has it, run <code>git register transcript --fetch ")?;
        page.text(key.as_str())?;
        page.ours("</code>. The viewer fetches nothing.</p>\n")?;
    }
    page.ours("</header>\n")?;
    if let Some(entries) = entries {
        log(key, session.view, entries, &mut page)?;
    }
    end(session.register, &mut page)
}

/// Writes the facts that the pages of `transcript` have, and what the ledger says about the snapshots.
fn facts(
    session: &SessionPage<'_>,
    shown: &Shown<'_>,
    entries: Option<impl Iterator<Item = Entry>>,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    // Without a manifest the entry of the ledger says the same, but for the title.
    let manifest = match shown.manifest() {
        Some(manifest) => Some(Cow::Borrowed(manifest)),
        None => {
            let manifest = shown.body().map(|body| Manifest::new(body.clone(), None));
            manifest.and_then(Result::ok).map(Cow::Owned)
        }
    };
    match &manifest {
        Some(manifest) => {
            let known = Session {
                manifest,
                links: session.links,
            };
            for (name, value) in known.facts(entries) {
                // It is said below, with the reason when there is none.
                if name != "Transcript" {
                    fact(name, &value, page)?;
                }
            }
        }
        None => {
            let key = &session.facts.key;
            let (links, unread) = links(session.links);
            fact("Linked commits", &links, page)?;
            if let Some(unread) = unread {
                fact("Unread links", &unread, page)?;
            }
            fact("Session", &Value::Text(key.as_str()), page)?;
            fact("Session ID", &Value::Text(key.id().as_str()), page)?;
        }
    }
    start_fact("Transcript", page)?;
    shown.write_state(page)?;
    end_fact(page)?;
    let (current, scrubbed) = match &session.facts.standing {
        Standing::Current(current) => (Some(current), current.scrubbed.as_slice()),
        Standing::NoSnapshot { scrubbed } => (None, scrubbed.as_slice()),
        Standing::NeverCaptured | Standing::Purged { .. } => (None, &[][..]),
    };
    if let Some(current) = current {
        snapshots("Snapshot", std::slice::from_ref(&current.shown), page)?;
        snapshots("Other current snapshots (diverged)", &current.others, page)?;
    }
    snapshots("Scrubbed snapshots", scrubbed, page)
}

/// What is known of the links of a session that nothing describes, in the words of [`Session::facts`].
fn links(links: Links<'_>) -> (Value<'_>, Option<Value<'_>>) {
    let ours = |words| Value::Ours(Words::fixed(words));
    let newer = "some records of links are of a newer format and may be about this session: update gitregister to read them";
    match links {
        Links::Whole(links) => (Value::Commits(links.iter().collect()), None),
        Links::Part([]) => (ours("none that this version can read"), Some(ours(newer))),
        Links::Part(links) => (Value::Commits(links.iter().collect()), Some(ours(newer))),
        Links::NotRead => (ours("not read, because the register is too large"), None),
    }
}

fn fact(name: &'static str, value: &Value<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    start_fact(name, page)?;
    match value {
        Value::Commits(commits) if !commits.is_empty() => {
            page.ours("<ul>")?;
            for commit in commits {
                page.ours("<li>")?;
                commit_link(commit, page)?;
                page.ours("</li>")?;
            }
            page.ours("</ul>")?;
        }
        _ => write_value(value, page)?,
    }
    end_fact(page)
}

fn commit_link(commit: &CommitId, page: &mut Page<'_, impl Write>) -> fmt::Result {
    start_link("/view/commit/", &[commit.as_str()], page)?;
    page.line(commit.as_str())?;
    page.ours("</a>")
}

fn snapshots(
    name: &'static str,
    ids: &[SnapshotId],
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    if ids.is_empty() {
        return Ok(());
    }
    start_fact(name, page)?;
    page.ours("<ul>")?;
    for id in ids {
        page.ours("<li>")?;
        page.line(id.as_str())?;
        page.ours("</li>")?;
    }
    page.ours("</ul>")?;
    end_fact(page)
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
        page.ours(WHOLE_SESSION)?;
        page.ours("</p>\n")?;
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
    page.ours("<form action=\"/view/session/")?;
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
    page.ours("\"></label>\n<button>Show</button>\n</form>\n")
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
    start_link("/view/session/", &[id, "?", &view.to_query(), anchor], page)
}
