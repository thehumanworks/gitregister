//! The pages of commits with their sessions, which say what `show` says.

mod summary;

use std::fmt::{self, Write};

use register_adapters::Moment;
use register_core::http::List;
use register_core::ids::CommitId;
use register_core::query::{LinkedSession, NamedSession};

use super::shown::Content;
use super::{
    Directories, Page, Register, count, end, end_fact, moment, start, start_fact, start_link,
};
use crate::shown::{
    self, NAMES_MORE, NEWER_RECORDS, NO_SUBJECT, NOT_IN_CLONE, NOT_LOOKED_UP, ONLY_NAMED, UNREAD,
    short,
};
use crate::visible::blank_word;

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
    page.ours("<header class=\"history\">\n<h1>Commits</h1>\n")?;
    if let Some(rev) = list.rev() {
        page.ours("<p>From ")?;
        page.line(&String::from_utf8_lossy(rev))?;
        page.ours("</p>\n")?;
    }
    page.ours("<p class=\"scope\">")?;
    if list.all() {
        list_link(&list.with_all(false), &mut page)?;
        page.ours("With sessions</a> / <span>All commits</span>")?;
    } else {
        page.ours("<span>With sessions</span> / ")?;
        list_link(&list.with_all(true), &mut page)?;
        page.ours("All commits</a>")?;
    }
    page.ours("</p>\n</header>\n<main>\n")?;
    for commit in commits.commits {
        page.ours("<article class=\"commit\">\n")?;
        if let Some(author) = commit.author {
            byline(author, &mut page)?;
        }
        page.ours("<h2>")?;
        start_link("view/commit/", &[commit.id.as_str()], &mut page)?;
        subject(commit, &mut page)?;
        page.ours(" <code>")?;
        page.text(short(commit.id.as_str()))?;
        page.ours("</code></a></h2>\n")?;
        about(commit, &mut page)?;
        page.ours("</article>\n")?;
    }
    if commits.commits.is_empty() {
        page.ours(match (list.after(), list.all()) {
            (Some(_), _) => "<p>No more commits.</p>\n",
            (None, true) => "<p>No commits.</p>\n",
            (None, false) => concat!(
                "<p>No commit has a session.</p>\n",
                "<p>Run <code>git register sessions</code> to see recordings, including those without a commit.</p>\n",
            ),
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
    page.ours("<header class=\"revision\">\n<h1>")?;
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

/// The list needs only the author's name and day. The commit page has the full identity and time.
fn byline(author: Author<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("<div class=\"byline\">")?;
    if let Some(at) = author.at {
        let stamp = at.to_rfc3339();
        let day = stamp.split_once('T').map_or(stamp.as_str(), |(day, _)| day);
        page.ours("<time datetime=\"")?;
        page.text(&stamp)?;
        page.ours("\">")?;
        page.text(day)?;
        page.ours("</time>")?;
    }
    let name = author
        .name
        .strip_suffix('>')
        .and_then(|s| s.rsplit_once(" <"))
        .map_or(author.name, |(name, _)| name);
    if blank_word(name).is_none() {
        page.ours("<bdi>")?;
        page.text(name)?;
        page.ours("</bdi>")?;
    }
    page.ours("</div>\n")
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
        summary::session(one, page)?;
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
