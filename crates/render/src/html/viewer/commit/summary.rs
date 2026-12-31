//! A linked session in the history or on its commit's page.

use std::fmt::{self, Write};

use register_adapters::Format;
use register_core::query::LinkedSession;
use register_core::record::{SessionBody, derive_title};

use super::super::shown::{Content, write_state};
use super::super::{
    Page, count, elapsed, end_fact, parent, start_fact, start_link, step_counts, time,
};
use super::{Linked, newer_records};
use crate::shown::{Shown, State, reasons, short, start_of};
use crate::words::Words;

/// Writes a session with its purpose first and the evidence behind its link in a disclosure.
pub(super) fn session(linked: &Linked<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    let session = linked.session;
    let mut shown = Shown {
        facts: &session.facts,
        content: linked.content,
    };
    // The list reads manifests only. A local capture can still be too new for the log reader.
    if shown
        .manifest()
        .is_some_and(|m| Format::parse(m.body().transcript().format()).is_err())
    {
        shown.content = Content::Newer;
    }
    let key = &session.facts.key;
    let manifest = shown.manifest();
    let prompt = manifest.and_then(|m| m.prompt());
    // A derived title only repeats the prompt. Prefer the prompt's actual words and line breaks.
    let title = manifest
        .and_then(|m| m.title())
        .filter(|title| !title.trim().is_empty())
        .filter(|title| prompt.and_then(|p| derive_title(p.start())).as_deref() != Some(*title));
    let preview = prompt.map(start_of);
    let heading = title.or_else(|| preview.as_ref().map(|start| start.text.as_str()));
    page.ours("<section>\n<h3>")?;
    start_link("view/session/", &[key.id().as_str()], page)?;
    page.ours("<bdi>")?;
    page.text(heading.unwrap_or(key.as_str()))?;
    page.ours("</bdi></a></h3>\n")?;
    if let Some(start) = preview
        .as_ref()
        .filter(|s| title.is_some() || s.left_out > 0)
    {
        page.ours("<div class=\"opening\">")?;
        if title.is_some() {
            page.ours("<span>Opening prompt</span>")?;
            page.block(&start.text)?;
        }
        if start.left_out > 0 {
            page.words(&Words::left_out(
                usize::try_from(start.left_out).unwrap_or(usize::MAX),
            ))?;
        }
        page.ours("</div>\n")?;
    }
    let body = shown.body();
    if let Some(body) = body {
        agent_and_steps(body, manifest.map(|_| key.id().as_str()), page)?;
    }

    page.ours("<details><summary>")?;
    match session.links.as_slice() {
        [] => page.ours("Withdrawn link")?,
        [link] => {
            page.ours("Why linked · ")?;
            page.ours(link.kind().as_str())?;
        }
        _ => page.ours("Why linked")?,
    }
    page.ours("</summary>\n<dl>\n")?;
    if heading.is_some() {
        start_fact("Session key", page)?;
        page.line(key.as_str())?;
        end_fact(page)?;
    }
    if let Some(body) = body {
        start_fact("Ended", page)?;
        time(body.ended(), page)?;
        end_fact(page)?;
    }
    parent(&shown, page)?;
    evidence(session, page)?;
    // An unavailable transcript or a choice of snapshots matters before opening the session.
    let diverged = shown.current().filter(|current| current.diverged());
    let warning = shown.state() != State::Here || diverged.is_some();
    if warning {
        page.ours("</dl>\n</details>\n<dl>\n")?;
    }
    start_fact("Transcript", page)?;
    write_state(&shown, page)?;
    end_fact(page)?;
    if let Some(current) = diverged {
        start_fact("Diverged", page)?;
        page.words(&count(current.others.len().saturating_add(1)))?;
        page.ours(" current captures; this is ")?;
        page.line(short(current.shown.as_str()))?;
        end_fact(page)?;
    }
    page.ours("</dl>\n")?;
    if !warning {
        page.ours("</details>\n")?;
    }
    if session.facts.newer_format {
        newer_records(page)?;
    }
    page.ours("</section>\n")
}

/// A ledger entry suffices for counts and elapsed time. Only a local transcript has a log to filter.
fn agent_and_steps(
    body: &SessionBody,
    local: Option<&str>,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    let (provider, stats) = (body.provider(), body.stats());
    page.ours("<p class=\"agent\"><bdi>")?;
    page.text(provider.agent().unwrap_or(provider.kind()))?;
    page.ours("</bdi>")?;
    if let Some(model) = provider.model() {
        page.ours(" · <bdi>")?;
        page.text(model)?;
        page.ours("</bdi>")?;
    }
    if let Some(duration) = elapsed(body) {
        page.ours(" · <span>")?;
        page.words(&duration)?;
        page.ours(" elapsed</span>")?;
    }
    page.ours("</p>\n<p class=\"counts\">")?;
    for (index, (kind, number, label)) in step_counts(stats).into_iter().enumerate() {
        if index > 0 {
            page.ours(" ")?;
        }
        page.ours("<span>")?;
        let target = local.filter(|_| number > 0);
        if let Some(id) = target {
            start_link("view/session/", &[id, "?kind=", kind.as_str()], page)?;
        }
        page.words(&Words::count(number))?;
        page.ours(label)?;
        if target.is_some() {
            page.ours("</a>")?;
        }
        page.ours("</span>")?;
    }
    page.ours("</p>\n")
}

/// The same observations, in the same order, as the command line.
fn evidence(session: &LinkedSession, page: &mut Page<'_, impl Write>) -> fmt::Result {
    for one in session.withdrawals.iter().filter(|one| !one.answered) {
        start_fact("Link", page)?;
        page.ours("withdrawn at ")?;
        time(one.at, page)?;
        end_fact(page)?;
    }
    for link in &session.links {
        for reason in reasons(link) {
            start_fact("Link", page)?;
            page.ours(link.kind().as_str())?;
            page.ours(": ")?;
            page.text(&reason)?;
            end_fact(page)?;
        }
    }
    for one in session.withdrawals.iter().filter(|one| one.answered) {
        start_fact("Withdrawn", page)?;
        page.ours("at ")?;
        time(one.at, page)?;
        page.ours(", and linked again by hand afterwards")?;
        end_fact(page)?;
    }
    Ok(())
}
