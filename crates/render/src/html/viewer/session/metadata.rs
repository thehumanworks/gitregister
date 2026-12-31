//! The session overview and its folded capture details, including when there is no readable transcript.

use std::fmt::{self, Write};

use register_adapters::{Entry, active_millis};
use register_core::ids::SnapshotId;
use register_core::query::Standing;
use register_core::record::SessionBody;

use super::super::super::write_value;
use super::super::shown::write_state;
use super::super::{
    Page, count, elapsed, end_fact, parent, start_fact, start_link, step_counts, time,
};
use super::SessionPage;
use crate::session::{Value, links, sub_sessions};
use crate::shown::{Shown, State, short};
use crate::words::Words;

/// The number of commit links that fit in the overview before they need a disclosure.
const VISIBLE_COMMITS: usize = 4;

/// Describes the whole session before the log, regardless of the kinds and matches shown.
pub(super) fn facts(
    session: &SessionPage<'_>,
    shown: &Shown<'_>,
    entries: Option<impl Iterator<Item = Entry>>,
    full_title: Option<&str>,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    page.ours("<dl>\n")?;
    if let Some(body) = shown.body() {
        overview(body, page)?;
    }
    for (name, value) in links(session.links) {
        fact(name, &value, page)?;
    }
    parent(shown, page)?;
    if let Some((name, value)) = sub_sessions(session.started) {
        fact(name, &value, page)?;
    }
    if shown.state() != State::Here {
        start_fact("Transcript", page)?;
        write_state(shown, page)?;
        end_fact(page)?;
    }
    if let Some(current) = shown.current().filter(|current| current.diverged()) {
        start_fact("Diverged", page)?;
        page.words(&count(current.others.len().saturating_add(1)))?;
        page.ours(" current captures. Selected ")?;
        page.line(short(current.shown.as_str()))?;
        end_fact(page)?;
    }
    page.ours("</dl>\n<details><summary>Session details</summary>\n<dl>\n")?;
    if let Some(title) = full_title {
        fact("Full title", &Value::Text(title), page)?;
    }
    if let Some(body) = shown.body() {
        recording(body, entries.and_then(active_millis), page)?;
    }
    if shown.state() == State::Here {
        start_fact("Transcript", page)?;
        write_state(shown, page)?;
        end_fact(page)?;
    }
    let key = &session.facts.key;
    identifier(
        "Session key",
        key.as_str(),
        "For git register commands",
        page,
    )?;
    identifier("Session ID", key.id().as_str(), "For API lookups", page)?;
    match &session.facts.standing {
        Standing::Current(current) => {
            identifier(
                "Snapshot",
                current.shown.as_str(),
                "Identifies this capture",
                page,
            )?;
            snapshots("Other current snapshots (diverged)", &current.others, page)?;
            snapshots("Scrubbed snapshots", &current.scrubbed, page)?;
        }
        Standing::NoSnapshot { scrubbed } => snapshots("Scrubbed snapshots", scrubbed, page)?,
        Standing::NeverCaptured | Standing::Purged { .. } => {}
    }
    page.ours("</dl>\n</details>\n")
}

fn overview(body: &SessionBody, page: &mut Page<'_, impl Write>) -> fmt::Result {
    let (provider, stats) = (body.provider(), body.stats());
    let agent = provider.agent().unwrap_or(provider.kind());
    fact("Agent", &Value::Text(agent), page)?;
    if let Some(model) = provider.model() {
        fact("Model", &Value::Text(model), page)?;
    }
    if let Some(duration) = elapsed(body) {
        fact("Elapsed", &Value::Ours(duration), page)?;
    }
    let counts = step_counts(stats);
    let total = counts
        .iter()
        .fold(0_u64, |sum, (_, n, _)| sum.saturating_add(*n));
    start_fact("Steps", page)?;
    page.ours("<span>")?;
    page.words(&Words::count(total))?;
    page.ours(" total</span><ul>")?;
    for (_, n, label) in counts {
        page.ours("<li>")?;
        page.words(&Words::count(n))?;
        page.ours(label)?;
        page.ours("</li>")?;
    }
    page.ours("</ul>")?;
    end_fact(page)
}

fn recording(
    body: &SessionBody,
    active: Option<u64>,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    if let Some(client) = body.provider().client() {
        fact("Client", &Value::Text(client), page)?;
    }
    if let Some(version) = body.provider().version() {
        fact("Agent version", &Value::Text(version), page)?;
    }
    if let Some(started) = body.started() {
        start_fact("Started", page)?;
        time(started, page)?;
        end_fact(page)?;
    }
    start_fact("Ended", page)?;
    time(body.ended(), page)?;
    end_fact(page)?;
    if let Some(active) = active {
        start_fact("Active time", page)?;
        page.words(&Words::duration(active))?;
        page.ours(" (excludes gaps over 5 min)")?;
        end_fact(page)?;
    }
    if let Some(tokens) = body.stats().tokens() {
        fact("Tokens", &Value::Ours(Words::count(tokens)), page)?;
    }
    Ok(())
}

fn fact(name: &'static str, value: &Value<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    start_fact(name, page)?;
    match value {
        Value::Commits(commits) if !commits.is_empty() => {
            let fold = commits.len() > VISIBLE_COMMITS;
            if fold {
                page.ours("<details><summary>")?;
                page.words(&count(commits.len()))?;
                page.ours(" commits</summary>")?;
            }
            page.ours("<ul>")?;
            for commit in commits {
                page.ours("<li>")?;
                start_link("view/commit/", &[commit.as_str()], page)?;
                page.line(short(commit.as_str()))?;
                page.ours("</a></li>")?;
            }
            page.ours("</ul>")?;
            if fold {
                page.ours("</details>")?;
            }
        }
        _ => write_value(value, page)?,
    }
    end_fact(page)
}

fn identifier(
    name: &'static str,
    id: &str,
    purpose: &'static str,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    start_fact(name, page)?;
    page.line(id)?;
    page.ours("<span>")?;
    page.ours(purpose)?;
    page.ours("</span>")?;
    end_fact(page)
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
