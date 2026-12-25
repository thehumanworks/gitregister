//! What there is to show of a session, in the words of `show` (ARCHITECTURE section 7.5).

use std::fmt::{self, Write};

use register_core::ledger::LogicalLink;
use register_core::query::{Current, SessionFacts, Standing};
use register_core::record::{Evidence, Forge, LinkKind, Manifest, Rewrite, SessionBody};

use super::{Page, short, time};
use crate::words::Words;

/// What this clone holds of the snapshot of a session that a reader shows.
#[derive(Clone, Copy)]
pub enum Content<'a> {
    /// Its manifest and its transcript.
    Here(&'a Manifest),
    /// Nothing.
    NotHere,
    /// Something that a newer version wrote, and that this version cannot read.
    Newer,
    /// Something else than what the ledger describes.
    Damaged,
}

/// A session with what this clone holds of it. What the ledger says of the session comes first: when it was purged, or no
/// snapshot of it is left, nothing of the content is shown, whatever is still here.
#[derive(Clone, Copy)]
pub(super) struct Shown<'a> {
    pub facts: &'a SessionFacts,
    pub content: Content<'a>,
}

impl<'a> Shown<'a> {
    /// The current snapshots, when there are any.
    pub fn current(&self) -> Option<&'a Current> {
        match &self.facts.standing {
            Standing::Current(current) => Some(current),
            Standing::NeverCaptured | Standing::Purged { .. } | Standing::NoSnapshot { .. } => None,
        }
    }

    /// The manifest of the snapshot, when it is here and is to be shown.
    pub fn manifest(&self) -> Option<&'a Manifest> {
        match (self.current(), self.content) {
            (Some(_), Content::Here(manifest)) => Some(manifest),
            _ => None,
        }
    }

    /// What describes the snapshot: its manifest, or else its entry in the ledger.
    pub fn body(&self) -> Option<&'a SessionBody> {
        match self.manifest() {
            Some(manifest) => Some(manifest.body()),
            None => Some(self.current()?.entry()?.body()),
        }
    }

    /// Whether the ledger has a snapshot that this clone lacks.
    pub fn is_elsewhere(&self) -> bool {
        self.current().is_some() && matches!(self.content, Content::NotHere)
    }

    /// Writes whether there is a transcript, and if not, why.
    pub fn write_state(&self, page: &mut Page<'_, impl Write>) -> fmt::Result {
        page.ours(match (&self.facts.standing, self.content) {
            (Standing::Purged { at }, _) => {
                page.ours("purged at ")?;
                return time(*at, page);
            }
            (Standing::NeverCaptured, _) if !self.facts.newer_format => "never captured",
            (Standing::NeverCaptured, _) | (Standing::Current(_), Content::Newer) => {
                "newer format: update gitregister to read it"
            }
            (Standing::NoSnapshot { .. }, _) => "scrubbed: no capture of it is left",
            (Standing::Current(_), Content::Here(_)) => "here",
            (Standing::Current(_), Content::NotHere) => "not here: this clone does not have it",
            (Standing::Current(_), Content::Damaged) => "damaged: run 'git register doctor'",
        })
    }
}

/// Why a link is there: a sentence for each piece of evidence, with the tag that the record has.
pub(super) fn reasons(link: &LogicalLink) -> Vec<String> {
    if link.kind() == LinkKind::Manual {
        return vec!["linked by hand".to_string()];
    }
    let from = match link.origin() {
        Some(origin) => format!("copied from {}", short(origin.as_str())),
        None => "copied".to_string(),
    };
    let reasons = link.evidence().iter();
    reasons
        .map(|one| format!("{} ({})", reason(one, &from), one.tag()))
        .collect()
}

/// What the evidence states, and no more. `from` says which commit the link was copied from.
fn reason(evidence: &Evidence, from: &str) -> String {
    /// It also stands for more.
    const MOST_FILES: u32 = 99_999;
    let files = |count: u32, more: &str| {
        let count = Words::count(count.into());
        format!(
            "the session edited {}{more} files of the commit",
            count.as_str()
        )
    };
    match evidence {
        Evidence::Env(_) => "the committing process had the agent's marker".to_string(),
        Evidence::ToolCommit => {
            "heuristic: a shell command of the session ran when the commit was made, and names a committing Git command or printed the ID"
                .to_string()
        }
        Evidence::Files(1) => "the session edited 1 file of the commit".to_string(),
        Evidence::Files(MOST_FILES) => files(MOST_FILES, " or more"),
        Evidence::Files(count) => files(*count, ""),
        Evidence::Scan => "found afterwards by a scan".to_string(),
        Evidence::Trailer => "the commit message names the session".to_string(),
        Evidence::Rewrite(Rewrite::Amend) => format!("{from}, which was amended"),
        Evidence::Rewrite(Rewrite::Rebase) => format!("{from}, which was rebased"),
        Evidence::Forge(Forge::GitHub, number) => {
            format!("{from} through pull request {number} on GitHub")
        }
        Evidence::Forge(Forge::GitLab, number) => {
            format!("{from} through merge request {number} on GitLab")
        }
        Evidence::PatchId => format!("{from}, which makes the same change"),
        Evidence::Range => format!("{from}, one of the commits that a person named"),
    }
}
