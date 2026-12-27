//! The pages of commits with their sessions, which say what `show` says.

use std::fmt::{self, Write};

use register_adapters::Moment;
use register_core::http::List;
use register_core::ids::CommitId;
use register_core::query::{LinkedSession, NamedSession};
use register_core::record::{SessionBody, derive_title};

use super::shown::{Content, write_state};
use super::{
    Directories, Page, Register, count, end, end_fact, moment, parent, start, start_fact,
    start_link, time,
};
use crate::shown::{
    self, NAMES_MORE, NEWER_RECORDS, NO_SUBJECT, NOT_IN_CLONE, NOT_LOOKED_UP, ONLY_NAMED, Shown,
    UNREAD, reasons, short, start_of,
};
use crate::visible::blank_word;
use crate::words::Words;

/// A commit with its sessions.
#[derive(Clone)]
pub struct Commit<'a> {
    pub id: &'a CommitId,
    pub known: Known<'a>,
    /// None when the repository does not have it, or was not asked.
    pub author: Option<Author<'a>>,
    /// Those with a link that counts, and the withdrawn ones when they were asked for.
    pub sessions: Vec<Linked<'a>>,
    /// How many sessions somebody withdrew from it, whether they are among `sessions` or not.
    pub withdrawn: usize,
    /// The sessions that its message names and that no link records.
    pub named: &'a [NamedSession],
    /// Whether its message names more sessions than were read.
    pub names_more: bool,
    /// Whether a record about the commit is of a format that this version does not know.
    pub newer_format: bool,
}

/// What the repository says about a commit.
pub type Known<'a> = shown::Known<&'a str>;

/// Who made a commit, and when.
#[derive(Clone, Copy)]
pub struct Author<'a> {
    /// Untrusted text.
    pub name: &'a str,
    /// None before 1970 and after 9999.
    pub at: Option<Moment>,
}

/// A session of a commit, with what this clone holds of it.
#[derive(Clone, Copy)]
pub struct Linked<'a> {
    pub session: &'a LinkedSession,
    pub content: Content<'a>,
}

/// A page of a list of commits.
#[derive(Clone, Copy)]
pub struct Commits<'a> {
    pub list: &'a List,
    /// In the order of the page.
    pub commits: &'a [Commit<'a>],
    /// Whether the list goes on after them.
    pub has_more: bool,
    /// Whether the clone lacks the older commits.
    pub is_cut: bool,
}

/// Writes the page of a list of commits.
pub fn commits_page(
    commits: &Commits<'_>,
    register: Register,
    out: &mut impl Write,
) -> fmt::Result {
    let mut page = Page::below(Directories::None, out);
    let list = commits.list;
    let heading = if list.all() {
        "Commits"
    } else {
        "Commits with sessions"
    };
    start(heading, &mut page)?;
    page.ours("<header>\n<h1>")?;
    page.ours(heading)?;
    page.ours("</h1>\n")?;
    if let Some(rev) = list.rev() {
        page.ours("<p>From ")?;
        page.line(&String::from_utf8_lossy(rev))?;
        page.ours("</p>\n")?;
    }
    page.ours("<p>")?;
    list_link(&list.with_all(!list.all()), &mut page)?;
    page.ours(if list.all() {
        "Leave out the commits without sessions"
    } else {
        "Show the commits without sessions too"
    })?;
    page.ours("</a></p>\n</header>\n<main>\n")?;
    for commit in commits.commits {
        page.ours("<article class=\"commit\">\n<h2>")?;
        start_link("view/commit/", &[commit.id.as_str()], &mut page)?;
        page.text(short(commit.id.as_str()))?;
        page.ours("</a> ")?;
        subject(commit, &mut page)?;
        page.ours("</h2>\n")?;
        about(commit, &mut page)?;
        page.ours("</article>\n")?;
    }
    if commits.commits.is_empty() {
        page.ours(match (list.after(), list.all()) {
            (Some(_), _) => "<p>No more commits.</p>\n",
            (None, true) => "<p>No commits.</p>\n",
            (None, false) => "<p>No commit has a session.</p>\n",
        })?;
    }
    page.ours("</main>\n")?;
    let last = commits.commits.last().filter(|_| commits.has_more);
    if last.is_some() || list.after().is_some() {
        page.ours("<nav class=\"pages\">\n")?;
        if list.after().is_some() {
            list_link(&list.from_start(), &mut page)?;
            page.ours("Newest commits</a>\n")?;
        }
        if let Some(last) = last {
            list_link(&list.after_commit(last.id), &mut page)?;
            page.ours("Older commits</a>\n")?;
        }
        page.ours("</nav>\n")?;
    }
    if commits.is_cut {
        page.ours(
            "<p>This clone is shallow: only those of the commits that are here are listed.</p>\n",
        )?;
    }
    end(register, &mut page)
}

/// Writes the page of one commit.
pub fn commit_page(commit: &Commit<'_>, register: Register, out: &mut impl Write) -> fmt::Result {
    let mut page = Page::below(Directories::Two, out);
    let id = commit.id.as_str();
    match commit.known {
        Known::Here { subject } if blank_word(subject).is_none() => start(subject, &mut page)?,
        _ => start(id, &mut page)?,
    }
    page.ours("<header>\n<h1>")?;
    subject(commit, &mut page)?;
    page.ours("</h1>\n<dl>\n")?;
    start_fact("Commit", &mut page)?;
    page.line(id)?;
    end_fact(&mut page)?;
    if let Some(Author { name, at }) = commit.author {
        start_fact("Author", &mut page)?;
        page.line(name)?;
        end_fact(&mut page)?;
        if let Some(at) = at {
            start_fact("Date", &mut page)?;
            moment(at, &mut page)?;
            end_fact(&mut page)?;
        }
    }
    page.ours("</dl>\n</header>\n<main>\n<h2>Sessions</h2>\n")?;
    about(commit, &mut page)?;
    page.ours("</main>\n")?;
    end(register, &mut page)
}

fn list_link(list: &List, page: &mut Page<'_, impl Write>) -> fmt::Result {
    match list.to_query().as_str() {
        "" => start_link("", &[], page),
        query => start_link("?", &[query], page),
    }
}

/// Writes the subject line of a commit, or why there is none.
fn subject(commit: &Commit<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    match commit.known {
        Known::Here { subject } if blank_word(subject).is_some() => page.ours(NO_SUBJECT),
        Known::Here { subject } => {
            // The element keeps text that runs from right to left from moving what stands beside it.
            page.ours("<bdi>")?;
            page.text(subject)?;
            page.ours("</bdi>")
        }
        Known::Unread => page.ours(UNREAD),
        Known::Absent => page.ours(NOT_IN_CLONE),
        Known::NotAsked => page.ours(NOT_LOOKED_UP),
    }
}

/// Writes the sessions of a commit.
fn about(commit: &Commit<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    for one in &commit.sessions {
        session(one, page)?;
    }
    if commit.sessions.is_empty() {
        page.ours("<p>no sessions linked")?;
        match commit.withdrawn {
            0 => {}
            1 => page.ours(": 1 was withdrawn, and 'git register show --all' shows it")?,
            more => {
                page.ours(": ")?;
                page.words(&count(more))?;
                page.ours(" were withdrawn, and 'git register show --all' shows them")?;
            }
        }
        page.ours("</p>\n")?;
    }
    named(commit, page)?;
    if commit.newer_format {
        newer_records(page)?;
    }
    Ok(())
}

/// Writes the sessions that only the message of a commit names, and which command records them.
fn named(commit: &Commit<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    for one in commit.named {
        page.ours("<p>")?;
        // There is no page of one without an entry.
        if one.has_entry {
            start_link("view/session/", &[one.key.id().as_str()], page)?;
        }
        page.text(one.key.as_str())?;
        if one.has_entry {
            page.ours("</a>")?;
        }
        page.ours(": ")?;
        page.ours(ONLY_NAMED)?;
        page.ours("</p>\n")?;
    }
    if !commit.named.is_empty() {
        page.ours("<p>'git register resolve ")?;
        page.text(commit.id.as_str())?;
        page.ours(match commit.named {
            [_] => " --write' records it</p>\n",
            _ => " --write' records them</p>\n",
        })?;
    }
    if commit.names_more {
        page.ours("<p>")?;
        page.ours(NAMES_MORE)?;
        page.ours("</p>\n")?;
    }
    Ok(())
}

fn newer_records(page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("<p>")?;
    page.ours(NEWER_RECORDS)?;
    page.ours("</p>\n")
}

fn session(linked: &Linked<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    let session = linked.session;
    let shown = Shown {
        facts: &session.facts,
        content: linked.content,
    };
    let key = &session.facts.key;
    page.ours("<section>\n<h3>")?;
    start_link("view/session/", &[key.id().as_str()], page)?;
    page.text(key.as_str())?;
    page.ours("</a></h3>\n")?;
    if let Some(body) = shown.body() {
        agent_and_steps(body, page)?;
    }
    page.ours("<dl>\n")?;
    parent(&shown, page)?;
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
    start_fact("Transcript", page)?;
    write_state(&shown, page)?;
    end_fact(page)?;
    if let Some(current) = shown.current().filter(|current| current.diverged()) {
        start_fact("Diverged", page)?;
        page.words(&count(current.others.len().saturating_add(1)))?;
        page.ours(" current captures; this is ")?;
        page.line(short(current.shown.as_str()))?;
        end_fact(page)?;
    }
    if let Some(manifest) = shown.manifest() {
        let prompt = manifest.prompt();
        // A title that was made from the prompt says nothing beside it.
        let of_prompt = prompt.and_then(|prompt| derive_title(prompt.start()));
        if let Some(title) = manifest
            .title()
            .filter(|_| of_prompt.as_deref() != manifest.title())
        {
            start_fact("Title", page)?;
            page.line(title)?;
            end_fact(page)?;
        }
        if let Some(prompt) = prompt {
            let start = start_of(prompt);
            start_fact("Prompt", page)?;
            page.block(&start.text)?;
            if start.left_out > 0 {
                page.words(&Words::left_out(
                    usize::try_from(start.left_out).unwrap_or(usize::MAX),
                ))?;
            }
            end_fact(page)?;
        }
    }
    page.ours("</dl>\n")?;
    if session.facts.newer_format {
        newer_records(page)?;
    }
    page.ours("</section>\n")
}

/// Writes which agent it was, when it ended, and how many steps it took in which time.
fn agent_and_steps(body: &SessionBody, page: &mut Page<'_, impl Write>) -> fmt::Result {
    let (provider, stats) = (body.provider(), body.stats());
    page.ours("<p class=\"about\">")?;
    page.line(provider.agent().unwrap_or(provider.kind()))?;
    if let Some(model) = provider.model() {
        page.ours(" ")?;
        page.line(model)?;
    }
    page.ours(", ended ")?;
    time(body.ended(), page)?;
    page.ours(", steps: ")?;
    page.words(&Words::steps(
        stats.prompts(),
        stats.tools(),
        stats.responses(),
    ))?;
    if let Some(started) = body.started() {
        let seconds = body.ended().seconds().saturating_sub(started.seconds());
        page.ours(" in ")?;
        page.words(&Words::duration(seconds.saturating_mul(1000)))?;
    }
    page.ours("</p>\n")
}
