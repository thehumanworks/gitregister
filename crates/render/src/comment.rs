//! The comment on a pull or merge request (ARCHITECTURE sections 5.11 and 7.6).
//!
//! It is made of the forge's list of commits and the ledger, so two clones with one ledger make the same text. Which
//! sessions this clone holds back is the one thing in it that only this clone knows. No title, prompt, path or address is
//! in it, and every text that is not ours stands inside code.

use std::fmt::{self, Write};

use register_adapters::Moment;
use register_core::forge::comments::Listed;
use register_core::forge::held::Holding;
use register_core::forge::keeping::Made;
use register_core::forge::mark::{FIRST_LINE, Stamp};
use register_core::forge::shown::{Shown, ShownCapture, ShownLink};
use register_core::forge::way::InAll;
use register_core::ids::{SessionKey, Time};
use register_core::ledger::{Ledger, LogicalLink};
use register_core::query::{
    SessionFacts, Standing, commit_sessions, named_sessions, session_facts,
};
use register_core::record::{Forge, LinkKind};

use crate::markdown::page::Page;
use crate::shown::{NAMES_MORE, NEWER_RECORDS, ONLY_NAMED, State, short};
use crate::words::Words;

/// The most bytes of a comment. A forge takes a little more.
pub const MAX_BYTES: usize = 60_000;

/// What the comment is made of.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub forge: Forge,
    /// The whole ledger, or the part of it that is about the commits and their sessions.
    pub ledger: &'a Ledger,
    /// The commits of the request, each once, in the order of the forge.
    pub commits: &'a [Listed],
    /// Whether the request has more commits than the forge lists.
    pub is_cut: bool,
    /// The sessions that this clone holds back from every remote, and what the remotes have. Only the digits of such a session
    /// are shown.
    pub holding: Holding<'a>,
}

/// The text of the comment, with what it was made from.
///
/// It has no carriage return, no white space at the end of a line and no line feed at its end, because a forge takes these
/// away.
pub fn comment(facts: &Facts<'_>) -> Made {
    let stamp = Stamp::new(facts.ledger, facts.commits, &facts.holding);
    // The second line has the same length whatever the text is.
    let head = format!("{FIRST_LINE}\n{}\n", stamp.line(""));
    let mut text = written(|page| page.ours(heading(facts.forge)));

    let end = written(|page| write_end(facts, page));
    // The longest that the line about the others can be.
    let reserve = written(|page| write_left_out(facts.commits.len(), page)).len();
    let most = MAX_BYTES.saturating_sub(end.len());
    let (mut size, mut size_with_line) = (head.len().saturating_add(text.len()), None);
    let mut lines: Vec<String> = Vec::new();
    for commit in facts.commits {
        let line = written(|page| write_commit(facts, commit, page));
        size = size.saturating_add(line.len());
        // How many commits there is room for beside the line about the others.
        if size_with_line.is_none() && size.saturating_add(reserve) > most {
            size_with_line = Some(lines.len());
        }
        lines.push(line);
        if size > most {
            break;
        }
    }
    let shown = match size_with_line {
        Some(shown) if size > most => shown,
        _ => lines.len(),
    };
    text.extend(lines.into_iter().take(shown));
    let left_out = facts.commits.len().saturating_sub(shown);
    if left_out > 0 {
        text.push_str(&written(|page| write_left_out(left_out, page)));
    }
    text.push_str(&end);
    let alone = facts.holding.alone(facts.ledger);
    let links = alone.links.into_iter().map(|link| ShownLink {
        commit: short(link.commit().as_str()).to_string(),
        session: digits_of(link.session()).to_string(),
        words: written(|page| write_link(link.kind(), link.at(), page)),
    });
    let captures = alone.entries.into_iter().map(|entry| ShownCapture {
        session: digits_of(entry.body().session()).to_string(),
        capture: short(entry.snapshot().as_str()).to_string(),
    });
    let held = facts.holding.sessions.iter();
    Made {
        body: format!("{FIRST_LINE}\n{}\n{text}", stamp.line(&text)),
        stamp,
        alone: Shown {
            links: links.collect(),
            captures: captures.collect(),
        },
        held: held.map(|id| short(id.as_str()).to_string()).collect(),
        in_all: InAll::new(facts.ledger, facts.commits, &facts.holding),
    }
}

/// What a function writes to a page.
fn written(write: impl FnOnce(&mut Page<'_, String>) -> fmt::Result) -> String {
    let mut text = String::new();
    // A string takes everything, so there is no error to pass on.
    let _ = write(&mut Page::new(&mut text, None));
    text
}

fn heading(forge: Forge) -> &'static str {
    match forge {
        Forge::GitHub => "\n**AI agent sessions of the commits in this pull request**\n\n",
        Forge::GitLab => "\n**AI agent sessions of the commits in this merge request**\n\n",
    }
}

fn write_commit(
    facts: &Facts<'_>,
    commit: &Listed,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    let digits = short(commit.id.as_str());
    page.ours("- ")?;
    page.span(digits)?;
    let answer = commit_sessions(facts.ledger, &commit.id, false);
    let named = named_sessions(facts.ledger, &commit.id, &commit.said);
    if answer.sessions.is_empty() && named.is_empty() {
        page.ours(": no session recorded")?;
    } else {
        page.ours(": ")?;
        page.span(&format!("git register show {digits}"))?;
    }
    if answer.newer_format {
        page.ours("; ")?;
        page.ours(NEWER_RECORDS)?;
    }
    page.ours("\n")?;
    for session in &answer.sessions {
        write_session(facts, &session.facts, Some(&session.links), page)?;
    }
    for session in &named {
        let of_session = session_facts(facts.ledger, &session.key);
        write_session(facts, &of_session, None, page)?;
    }
    if commit.said.names_more {
        page.ours("  - ")?;
        page.ours(NAMES_MORE)?;
        page.ours("\n")?;
    }
    Ok(())
}

/// A session of a commit. `links` are those that count, or none when the message only names it.
fn write_session(
    facts: &Facts<'_>,
    session: &SessionFacts,
    links: Option<&[LogicalLink]>,
    page: &mut Page<'_, impl Write>,
) -> fmt::Result {
    let digits = digits_of(&session.key);
    page.ours("  - ")?;
    if facts.holding.sessions.contains(session.key.id()) {
        page.ours("session ")?;
        page.span(digits)?;
        return page.ours("\n");
    }
    page.span(session.key.provider())?;
    let current = match &session.standing {
        Standing::Current(current) => Some(current),
        Standing::NeverCaptured | Standing::Purged { .. } | Standing::NoSnapshot { .. } => None,
    };
    let entry = current.and_then(|current| current.entry());
    if let Some(model) = entry.and_then(|entry| entry.body().provider().model()) {
        page.ours(", ")?;
        page.span(model)?;
    }
    page.ours(", session ")?;
    page.span(digits)?;
    if let Some(current) = current {
        page.ours(", capture ")?;
        page.span(short(current.shown.as_str()))?;
    }
    match links {
        Some(links) => links.iter().try_for_each(|link| {
            page.ours(", ")?;
            write_link(link.kind(), link.at(), page)
        })?,
        None => {
            page.ours(", ")?;
            page.ours(ONLY_NAMED)?;
        }
    }
    let state = match &session.standing {
        Standing::Current(_) => {
            page.ours(": ")?;
            page.span(&format!("git register transcript {digits}"))?;
            None
        }
        Standing::NeverCaptured if session.newer_format => Some(State::Newer),
        // The words for one that is only named say that already.
        Standing::NeverCaptured => links.map(|_| State::NeverCaptured),
        Standing::Purged { .. } => Some(State::Purged),
        Standing::NoSnapshot { .. } => Some(State::Scrubbed),
    };
    if let Some(state) = state {
        page.ours(", ")?;
        page.ours(state.as_str())?;
    }
    if session.newer_format {
        page.ours("; ")?;
        page.ours(NEWER_RECORDS)?;
    }
    page.ours("\n")
}

/// The words by which [`shown_in`](register_core::forge::shown::shown_in) knows a link in a comment that is there.
fn write_link(kind: LinkKind, at: Time, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours(kind.as_str())?;
    page.ours(" link")?;
    if let Some(moment) = Moment::from_seconds(at.seconds()) {
        page.ours(" of ")?;
        page.words(&Words::time(moment))?;
    }
    Ok(())
}

fn digits_of(session: &SessionKey) -> &str {
    short(session.id().as_str())
}

/// The line about the commits that there is no room for.
fn write_left_out(commits: usize, page: &mut Page<'_, impl Write>) -> fmt::Result {
    page.ours("\n")?;
    page.words(&Words::count(u64::try_from(commits).unwrap_or(u64::MAX)))?;
    page.ours(match commits {
        1 => " more commit is not listed, because a comment has a limit of size.\n",
        _ => " more commits are not listed, because a comment has a limit of size.\n",
    })
}

/// What stands after the list.
fn write_end(facts: &Facts<'_>, page: &mut Page<'_, impl Write>) -> fmt::Result {
    if facts.commits.is_empty() {
        page.ours("The forge lists no commit.\n")?;
    }
    if facts.is_cut {
        let (forge, line) = match facts.forge {
            Forge::GitHub => (
                "GitHub",
                " lists only a part of the commits of this pull request, and the others are not here.\n",
            ),
            Forge::GitLab => (
                "GitLab",
                " lists only a part of the commits of this merge request, and the others are not here.\n",
            ),
        };
        page.ours("\n")?;
        page.ours(forge)?;
        page.ours(line)?;
    }
    page.ours("\ngitregister replaces this comment when it runs again. Changes made to it by hand are lost.")
}
