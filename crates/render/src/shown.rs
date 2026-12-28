//! What there is to show of a commit's sessions, and the words for it. The command line and the pages of the viewer both
//! take them from here, so that they say the same (ARCHITECTURE section 7.5).

use register_core::ids::SessionKey;
use register_core::ledger::LogicalLink;
use register_core::query::{Current, SessionFacts, Standing};
use register_core::record::{Evidence, Forge, LinkKind, Manifest, Prompt, Rewrite, SessionBody};

use crate::words::Words;

/// Stands beside a commit or a session about which a newer version recorded something that this version cannot read.
pub const NEWER_RECORDS: &str = "also recorded by a newer gitregister: update to see everything";

/// Stands for a class of records that this version does not know. It cannot tell what they are about.
pub const UNKNOWN_CLASSES: &str = "The register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything.";

/// Stands for the subject line of a commit that has none.
pub const NO_SUBJECT: &str = "(no subject line)";
/// Stands for the subject line of a commit whose message no command can read.
pub const UNREAD: &str = "(its message is too large to be read)";
/// Stands for the subject line of a commit that the repository does not have.
pub const NOT_IN_CLONE: &str = "(not in this clone)";
/// Stands for the subject line of a commit that was not looked up.
pub const NOT_LOOKED_UP: &str =
    "(not looked up: this Git would fetch it if it is not in this clone)";

/// Stands beside a session that the message of a commit names and no link records.
pub const ONLY_NAMED: &str = "named in the message, not recorded";
/// Stands beside a commit whose message names more sessions than are read.
pub const NAMES_MORE: &str = "the message names more sessions than are read";

/// The most of a prompt that is shown.
const PROMPT_LINES: usize = 3;
const PROMPT_BYTES: usize = 240;

/// The largest number of files that evidence states. It also stands for more.
const MOST_FILES: u32 = 99_999;

/// How many digits of an ID stand for it.
const DIGITS: usize = 12;

/// What this clone holds of the snapshot of a session that a reader shows. `M` is how its manifest is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content<M> {
    /// Its manifest and its transcript.
    Here(M),
    /// Nothing of it, but an older state of the session that this clone captured itself, with this manifest (FORMATS section
    /// 3.3). It describes nothing that is current.
    Older(M),
    /// Nothing.
    NotHere,
    /// Something that a newer version wrote, and that this version cannot read.
    Newer,
    /// Something else than what the ledger or its own manifest describes.
    Damaged,
}

impl Content<Box<Manifest>> {
    /// The same, with the manifest borrowed.
    pub fn borrowed(&self) -> Content<&Manifest> {
        match self {
            Content::Here(manifest) => Content::Here(manifest),
            Content::Older(manifest) => Content::Older(manifest),
            Content::NotHere => Content::NotHere,
            Content::Newer => Content::Newer,
            Content::Damaged => Content::Damaged,
        }
    }
}

/// What the repository says about a commit. `S` is how its subject line is held, which is untrusted text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known<S> {
    /// It is here, with this subject line.
    Here { subject: S },
    /// It is here, and its message is too large to be read. What it says is not known.
    Unread,
    /// The repository does not have it, as a shallow clone does not have the older ones.
    Absent,
    /// It was not looked up, because Git could have fetched it.
    NotAsked,
}

impl<S: AsRef<str>> Known<S> {
    /// The same, with the subject line borrowed.
    pub fn borrowed(&self) -> Known<&str> {
        match self {
            Known::Here { subject } => Known::Here {
                subject: subject.as_ref(),
            },
            Known::Unread => Known::Unread,
            Known::Absent => Known::Absent,
            Known::NotAsked => Known::NotAsked,
        }
    }
}

impl<S> Known<S> {
    /// Whether the repository has it, as far as it was looked up.
    pub fn is_here(&self) -> bool {
        matches!(self, Known::Here { .. } | Known::Unread)
    }
}

/// Whether there is a transcript to read, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Here,
    /// The current state is not here, and an older one is.
    Older,
    NotHere,
    NeverCaptured,
    /// A newer version described the session, or wrote its content, and this version cannot read that.
    Newer,
    Purged,
    Scrubbed,
    Damaged,
}

impl State {
    /// The word for it, in every output.
    pub fn as_str(self) -> &'static str {
        match self {
            State::Here => "here",
            State::Older => "older",
            State::NotHere => "not here",
            State::NeverCaptured => "never captured",
            State::Newer => "newer format",
            State::Purged => "purged",
            State::Scrubbed => "scrubbed",
            State::Damaged => "damaged",
        }
    }

    /// The word with what follows from it. `program` is the name that this program is called by. When a session was purged
    /// stands in its facts alone, and each output writes a time in its own form.
    pub fn in_words(self, program: &str) -> String {
        let word = self.as_str();
        let more = match self {
            State::Older => "this clone has an older state of it and not the current one",
            State::NotHere => "this clone does not have it",
            State::Newer => "update gitregister to read it",
            State::Scrubbed => "no capture of it is left",
            State::Damaged => return format!("{word}: run '{program} doctor'"),
            State::Here | State::NeverCaptured | State::Purged => return word.to_string(),
        };
        format!("{word}: {more}")
    }
}

/// A session with what this clone holds of it. What the ledger says of the session comes first: when it was purged, or no
/// snapshot of it is left, nothing of the content is shown, whatever is still here.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub facts: &'a SessionFacts,
    pub content: Content<&'a Manifest>,
}

impl<'a> Shown<'a> {
    /// Whether there is a transcript to read, and if not, why.
    pub fn state(&self) -> State {
        match (&self.facts.standing, self.content) {
            (Standing::NeverCaptured, _) if self.facts.newer_format => State::Newer,
            (Standing::NeverCaptured, _) => State::NeverCaptured,
            (Standing::Purged { .. }, _) => State::Purged,
            (Standing::NoSnapshot { .. }, _) => State::Scrubbed,
            (Standing::Current(_), Content::Here(_)) => State::Here,
            (Standing::Current(_), Content::Older(_)) => State::Older,
            (Standing::Current(_), Content::NotHere) => State::NotHere,
            (Standing::Current(_), Content::Newer) => State::Newer,
            (Standing::Current(_), Content::Damaged) => State::Damaged,
        }
    }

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

    /// The manifest of the older state that is here in the place of the current one. Nothing in it is said of the session.
    pub fn older(&self) -> Option<&'a Manifest> {
        match (self.current(), self.content) {
            (Some(_), Content::Older(manifest)) => Some(manifest),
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

    /// The session that started this one. A manifest that is here says it for certain.
    pub fn parent(&self) -> Option<&'a SessionKey> {
        match self.body() {
            Some(body) => body.parent(),
            None => self.facts.parent.as_ref(),
        }
    }
}

/// The start of a prompt.
#[derive(Clone, PartialEq, Eq)]
pub struct Start {
    /// Whole characters, without the spaces at the end.
    pub text: String,
    /// How many bytes of the prompt are not in the text.
    pub left_out: u64,
}

/// The start of a prompt that is not longer than what is shown of one.
pub fn start_of(prompt: &Prompt) -> Start {
    let start = prompt.start();
    let mut lines = start.char_indices().filter(|(_, c)| *c == '\n');
    let end = lines.nth(PROMPT_LINES.saturating_sub(1));
    let end = end.map_or(start.len(), |(end, _)| end);
    let end = start.floor_char_boundary(end.min(PROMPT_BYTES));
    let text = start.get(..end).unwrap_or(start).trim_end();
    let shown = u64::try_from(text.len()).unwrap_or(u64::MAX);
    Start {
        text: text.to_string(),
        left_out: prompt.bytes().saturating_sub(shown),
    }
}

/// Why a link is there: a sentence for each piece of evidence, with the tag that the record has.
pub fn reasons(link: &LogicalLink) -> Vec<String> {
    if link.kind() == LinkKind::Manual {
        return vec!["linked by hand".to_string()];
    }
    // Every link that was copied has an origin (FORMATS section 3.1).
    let origin = link.origin().map(|origin| short(origin.as_str()));
    let origin = origin.unwrap_or_default();
    let reasons = link.evidence().iter();
    reasons
        .map(|one| format!("{} ({})", reason(one, origin), one.tag()))
        .collect()
}

/// The words for the tags of FORMATS section 3.1: what was observed, and no more. `origin` has the first digits of the commit
/// that the link was copied from.
fn reason(evidence: &Evidence, origin: &str) -> String {
    let files = |count: u32, more: &str| {
        let count = Words::count(count.into());
        format!(
            "the session edited {}{more} files of the commit",
            count.as_str()
        )
    };
    match evidence {
        Evidence::Env(_) => "the committing process had the agent's marker".to_string(),
        // `echo git commit` names such a command too (ARCHITECTURE section 5.2).
        Evidence::ToolCommit => {
            "heuristic: a shell command of the session ran when the commit was made, and names a committing Git command or printed the ID"
                .to_string()
        }
        Evidence::Files(1) => "the session edited 1 file of the commit".to_string(),
        Evidence::Files(MOST_FILES) => files(MOST_FILES, " or more"),
        Evidence::Files(count) => files(*count, ""),
        Evidence::Scan => "found afterwards by a scan".to_string(),
        Evidence::Trailer => "the commit message names the session".to_string(),
        Evidence::Rewrite(Rewrite::Amend) => format!("copied from {origin}, which was amended"),
        Evidence::Rewrite(Rewrite::Rebase) => format!("copied from {origin}, which was rebased"),
        Evidence::Forge(Forge::GitHub, number) => {
            format!("copied from {origin} through pull request {number} on GitHub")
        }
        Evidence::Forge(Forge::GitLab, number) => {
            format!("copied from {origin} through merge request {number} on GitLab")
        }
        Evidence::PatchId => format!("copied from {origin}, which has an equal patch"),
        Evidence::Range => {
            format!("copied from {origin}, one of the commits that a person named")
        }
    }
}

/// The first digits of an ID.
pub(crate) fn short(id: &str) -> &str {
    id.get(..DIGITS).unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-LINK-006, REQ-QUERY-001: words for each tag of FORMATS section 3.1.
    #[test]
    fn every_tag_has_words() {
        let cases = [
            ("env:codex", "the committing process had the agent's marker"),
            (
                "tool-commit",
                "heuristic: a shell command of the session ran when the commit was made, and names a committing Git command or printed the ID",
            ),
            ("files:1", "the session edited 1 file of the commit"),
            (
                "files:12345",
                "the session edited 12,345 files of the commit",
            ),
            (
                "files:99999",
                "the session edited 99,999 or more files of the commit",
            ),
            ("scan", "found afterwards by a scan"),
            ("trailer", "the commit message names the session"),
            ("rewrite:amend", "copied from abc, which was amended"),
            ("rewrite:rebase", "copied from abc, which was rebased"),
            (
                "forge:github:7",
                "copied from abc through pull request 7 on GitHub",
            ),
            (
                "forge:gitlab:7",
                "copied from abc through merge request 7 on GitLab",
            ),
            ("patch-id", "copied from abc, which has an equal patch"),
            (
                "range",
                "copied from abc, one of the commits that a person named",
            ),
        ];
        for (tag, words) in cases {
            let evidence = Evidence::parse(tag).unwrap();
            assert_eq!(evidence.tag(), tag);
            assert_eq!(reason(&evidence, "abc"), words);
        }
    }

    // REQ-QUERY-001, REQ-SERVE-001: words for each state, in every output.
    #[test]
    fn every_state_has_words() {
        for (state, word, more) in [
            (State::Here, "here", ""),
            (
                State::Older,
                "older",
                ": this clone has an older state of it and not the current one",
            ),
            (State::NotHere, "not here", ": this clone does not have it"),
            (State::NeverCaptured, "never captured", ""),
            (
                State::Newer,
                "newer format",
                ": update gitregister to read it",
            ),
            (State::Purged, "purged", ""),
            (State::Scrubbed, "scrubbed", ": no capture of it is left"),
            (State::Damaged, "damaged", ": run 'a-name doctor'"),
        ] {
            assert_eq!(state.as_str(), word);
            assert_eq!(state.in_words("a-name"), format!("{word}{more}"));
        }
    }
}
