//! What the text of gitregister's comment on a request shows of sessions, read again from its lines (ARCHITECTURE section 5.11,
//! "The protocol"; DECISIONS D91 point 5 and D95).

use std::collections::{BTreeMap, BTreeSet};

use super::comments::Listed;
use super::mark::Mark;
use crate::ids::SessionKey;
use crate::record::LinkKind;

/// How many digits stand for the ID of a commit, a session or a capture in the comment.
const DIGITS: usize = 12;

/// A link as the comment shows it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShownLink {
    /// The first digits of the commit.
    pub commit: String,
    /// The first digits of the session.
    pub session: String,
    /// The words of the link: its kind and its time.
    pub words: String,
}

/// The capture that the line of a session was made from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShownCapture {
    /// The first digits of the session.
    pub session: String,
    /// The first digits of the snapshot.
    pub capture: String,
}

/// The links and captures that a text shows, or those that it would show of some records. The provider and the name of the AI
/// model say nothing of who wrote a text, so they are not among it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shown {
    pub links: BTreeSet<ShownLink>,
    pub captures: BTreeSet<ShownCapture>,
}

impl Shown {
    /// Whether both have a link or a capture.
    pub fn has_any_of(&self, other: &Shown) -> bool {
        !self.links.is_disjoint(&other.links) || !self.captures.is_disjoint(&other.captures)
    }

    /// The first digits of the sessions of which it has a link or a capture. One can come more than once.
    pub fn sessions(&self) -> impl Iterator<Item = &str> {
        let of_links = self.links.iter().map(|link| link.session.as_str());
        of_links.chain(self.captures.iter().map(|one| one.session.as_str()))
    }
}

/// What the text of a comment shows. It reads the lines that gitregister writes: one for a commit begins with `` - ` `` and its
/// digits, one for a session below it has `` , session ` `` and its digits, and then the capture and each link after a comma. A
/// line that only names a session has no link, and one with the digits alone has nothing.
pub fn shown_in(text: &str) -> Shown {
    let mut shown = Shown::default();
    let mut commit = "";
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("- `") {
            commit = rest.split('`').next().unwrap_or_default();
            continue;
        }
        // The agent and the model stand before the digits, and only words of ours after them.
        let session = line
            .strip_prefix("  - ")
            .and_then(|line| line.rsplit_once(", session `"));
        let Some((session, rest)) = session.and_then(|(_, rest)| rest.split_once('`')) else {
            continue;
        };
        let rest = rest.split(": `").next().unwrap_or_default();
        let rest = rest.split("; ").next().unwrap_or_default();
        for words in rest.split(", ") {
            if is_link(words) {
                shown.links.insert(ShownLink {
                    commit: commit.to_string(),
                    session: session.to_string(),
                    words: words.to_string(),
                });
            } else if let Some(capture) = capture_in(words) {
                shown.captures.insert(ShownCapture {
                    session: session.to_string(),
                    capture: capture.to_string(),
                });
            }
        }
    }
    shown
}

const KINDS: [LinkKind; 5] = [
    LinkKind::Agent,
    LinkKind::Assisted,
    LinkKind::Rewritten,
    LinkKind::Derived,
    LinkKind::Manual,
];

/// Whether these are the words of a link: its kind, `link`, and mostly a time.
fn is_link(words: &str) -> bool {
    let Some((kind, rest)) = words.split_once(" link") else {
        return false;
    };
    let is_kind = KINDS.iter().any(|one| one.as_str() == kind);
    is_kind && (rest.is_empty() || rest.starts_with(" of "))
}

/// The digits of a capture in `` capture `<digits>` ``.
fn capture_in(words: &str) -> Option<&str> {
    let digits = words.strip_prefix("capture `")?.strip_suffix('`')?;
    (!digits.is_empty()).then_some(digits)
}

/// What the comments of its own that are there name. It can be more than what this clone knows of the commits that the request
/// has now: a push took a commit away, another clone wrote the text, or a person changed it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Named<'t> {
    texts: Vec<&'t str>,
    shown: Shown,
    /// Whether a person changed one of the texts, so that its lines can say anything.
    is_changed: bool,
}

impl<'t> Named<'t> {
    /// Nobody knows here what a text of a newer format says, so nothing of it is among this.
    pub fn in_texts(texts: impl Iterator<Item = &'t str>) -> Named<'t> {
        let mut named = Named::default();
        for text in texts {
            let mark = Mark::read(text);
            if mark.is_of_newer_format() {
                continue;
            }
            named.texts.push(text);
            named.is_changed |= mark.is_changed();
            let shown = shown_in(text);
            named.shown.links.extend(shown.links);
            named.shown.captures.extend(shown.captures);
        }
        named
    }

    /// Whether the records about these commits and sessions are not enough to say what of the texts only this clone can have
    /// written.
    pub fn is_beyond(&self, commits: &[Listed], sessions: &BTreeSet<SessionKey>) -> bool {
        let commits: BTreeSet<&str> = commits.iter().map(|one| first(one.id.as_str())).collect();
        let sessions: BTreeSet<&str> = sessions
            .iter()
            .map(|one| first(one.id().as_str()))
            .collect();
        let mut links = self.shown.links.iter();
        self.is_changed
            || links.any(|link| !commits.contains(link.commit.as_str()))
            || self.shown.sessions().any(|one| !sessions.contains(one))
    }

    /// Those of the sessions whose first digits are anywhere in the texts.
    pub fn among<'k>(
        &self,
        sessions: impl Iterator<Item = &'k SessionKey>,
    ) -> BTreeSet<&'k SessionKey> {
        let mut by_digits: BTreeMap<&str, BTreeSet<&SessionKey>> = BTreeMap::new();
        for session in sessions {
            let digits = first(session.id().as_str());
            by_digits.entry(digits).or_default().insert(session);
        }
        let is_digit = |one: char| matches!(one, '0'..='9' | 'a'..='f');
        let runs = self
            .texts
            .iter()
            .flat_map(|text| text.split(move |one| !is_digit(one)));
        let digits = runs.flat_map(|run| {
            let last = run.len().checked_sub(DIGITS);
            let starts = last.into_iter().flat_map(|last| 0..=last);
            starts.filter_map(|start| run.get(start..start.saturating_add(DIGITS)))
        });
        let named = digits.filter_map(|digits| by_digits.get(digits));
        named.flatten().copied().collect()
    }
}

fn first(id: &str) -> &str {
    id.get(..DIGITS).unwrap_or(id)
}
