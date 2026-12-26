//! What the commands say of a session, in words and as JSON, in one place, so that they agree.

use register_adapters::Moment;
use register_core::ids::{SessionKey, SnapshotId, Time};
use register_core::json::Json;
use register_core::ledger::LogicalLink;
use register_core::query::{Current, SessionFacts, Standing};
use register_core::record::{Evidence, Forge, LinkKind, Provider, Rewrite, SessionBody};

use crate::code::{Commit, Known};
use crate::content::Content;
use crate::named::short;
use crate::output::{integer, object};
use crate::words::{digits, duration, minute, things};

/// What stands for records that this version cannot read, beside the commit or the session that they are about.
pub const NEWER_RECORDS: &str = "also recorded by a newer gitregister: update to see everything";

/// What stands for a class of records that this version does not know. It cannot tell what they are about.
pub const UNKNOWN_CLASSES: &str = "The register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything.";

/// The largest number of files that evidence states. It also stands for more.
const MOST_FILES: u32 = 99_999;

/// A session with what the store holds of it.
pub struct Shown<'a> {
    pub facts: &'a SessionFacts,
    pub content: &'a Content,
    /// Whether a link or a withdrawal of a newer format is about a commit that the session is shown for.
    pub is_touched: bool,
    /// How many sessions it started. None when not every session of the ledger was read, so that a count would be too low.
    pub started: Option<u64>,
}

/// Whether there is a transcript to read, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Here,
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
            State::NotHere => "not here",
            State::NeverCaptured => "never captured",
            State::Newer => "newer format",
            State::Purged => "purged",
            State::Scrubbed => "scrubbed",
            State::Damaged => "damaged",
        }
    }
}

impl<'a> Shown<'a> {
    pub fn state(&self) -> State {
        match (&self.facts.standing, self.content) {
            (Standing::NeverCaptured, _) if self.facts.newer_format => State::Newer,
            (Standing::NeverCaptured, _) => State::NeverCaptured,
            (Standing::Purged { .. }, _) => State::Purged,
            (Standing::NoSnapshot { .. }, _) => State::Scrubbed,
            (Standing::Current(_), Content::Here(_)) => State::Here,
            (Standing::Current(_), Content::NotHere) => State::NotHere,
            (Standing::Current(_), Content::Newer) => State::Newer,
            (Standing::Current(_), Content::Damaged) => State::Damaged,
        }
    }

    /// The state in a line, with what follows from it.
    pub fn state_line(&self, program: &str) -> String {
        let state = self.state();
        let more = match (state, &self.facts.standing) {
            (State::Purged, Standing::Purged { at }) => {
                return format!("purged at {}", minute(*at));
            }
            (State::NotHere, _) => "this clone does not have it",
            (State::Newer, _) => "update gitregister to read it",
            (State::Scrubbed, _) => "no capture of it is left",
            (State::Damaged, _) => return format!("damaged: run '{program} doctor'"),
            _ => return state.as_str().to_string(),
        };
        format!("{}: {more}", state.as_str())
    }

    /// The current snapshots, when there are any.
    pub fn current(&self) -> Option<&'a Current> {
        match &self.facts.standing {
            Standing::Current(current) => Some(current),
            _ => None,
        }
    }

    /// Whether a record of a newer format touches what is shown of it.
    pub fn may_be_incomplete(&self) -> bool {
        self.facts.newer_format || self.is_touched
    }

    pub fn is_diverged(&self) -> bool {
        self.current().is_some_and(Current::diverged)
    }

    /// What describes the snapshot that is shown: its manifest, or else its entry in the ledger.
    pub fn body(&self) -> Option<&'a SessionBody> {
        match self.content {
            Content::Here(held) => Some(held.manifest.body()),
            _ => Some(self.current()?.entry()?.body()),
        }
    }

    /// The session that started this one. A manifest that is here says it for certain.
    pub fn parent(&self) -> Option<&'a SessionKey> {
        match self.body() {
            Some(body) => body.parent(),
            None => self.facts.parent.as_ref(),
        }
    }

    /// Who started it and how many it started, for its own line (REQ-CAPTURE-010). None when it stands alone.
    pub fn family(&self) -> Option<String> {
        let parent = self.parent();
        let parent = parent.map(|key| format!("started by {}", key.as_str()));
        let started = self.started.filter(|count| *count > 0);
        let started = started.map(|count| format!("started {}", things(count, "session")));
        let words = Vec::from_iter(parent.into_iter().chain(started));
        (!words.is_empty()).then(|| words.join(", "))
    }

    /// The title, when the transcript is here.
    pub fn title(&self) -> Option<&'a str> {
        match self.content {
            Content::Here(held) => held.manifest.title(),
            _ => None,
        }
    }

    /// The members of the session in every JSON document.
    pub fn json(&self) -> Vec<(String, Json)> {
        let key = &self.facts.key;
        let body = self.body();
        let provider = body.map(SessionBody::provider);
        let field = |get: fn(&Provider) -> Option<&str>| provider.and_then(get).map(text);
        let agent = [
            ("kind", Some(text(key.provider()))),
            ("agent", field(Provider::agent)),
            ("client", field(Provider::client)),
            ("model", field(Provider::model)),
            ("version", field(Provider::version)),
        ];
        let stats = body.map(SessionBody::stats);
        let steps = stats.map(|stats| {
            object([
                ("prompts", integer(stats.prompts())),
                ("tools", integer(stats.tools())),
                ("responses", integer(stats.responses())),
            ])
        });
        let parent = self.parent().map(|parent| {
            object([
                ("key", text(parent.as_str())),
                ("id", text(parent.id().as_str())),
            ])
        });
        present([
            ("key", Some(text(key.as_str()))),
            ("id", Some(text(key.id().as_str()))),
            ("provider", Some(Json::Object(present(agent)))),
            ("startedAt", body.and_then(SessionBody::started).map(time)),
            ("endedAt", body.map(|body| time(body.ended()))),
            ("steps", steps),
            (
                "tokens",
                stats.and_then(|stats| stats.tokens()).map(integer),
            ),
            ("title", self.title().map(text)),
            ("transcript", Some(self.transcript())),
            ("diverged", Some(Json::Bool(self.is_diverged()))),
            ("parent", parent),
            ("started", self.started.map(integer)),
            (
                "mayBeIncomplete",
                Some(Json::Bool(self.may_be_incomplete())),
            ),
        ])
    }

    /// The member that says whether there is a transcript, and which snapshots the ledger speaks of.
    pub fn transcript(&self) -> Json {
        let current = self.current();
        let about = self.body().map(SessionBody::transcript);
        let purged = match &self.facts.standing {
            Standing::Purged { at } => Some(time(*at)),
            _ => None,
        };
        let scrubbed: &[SnapshotId] = match &self.facts.standing {
            Standing::Current(Current { scrubbed, .. }) | Standing::NoSnapshot { scrubbed } => {
                scrubbed
            }
            _ => &[],
        };
        let others = current.map_or(&[][..], |current| &current.others);
        let ids =
            |ids: &[SnapshotId]| Json::Array(ids.iter().map(|id| text(id.as_str())).collect());
        Json::Object(present([
            ("state", Some(text(self.state().as_str()))),
            (
                "snapshot",
                current.map(|current| text(current.shown.as_str())),
            ),
            ("bytes", about.map(|about| integer(about.bytes()))),
            ("format", about.map(|about| text(about.format()))),
            ("otherSnapshots", Some(ids(others))),
            ("scrubbedSnapshots", Some(ids(scrubbed))),
            ("removedAt", purged),
        ]))
    }
}

/// The agent and its model, as far as they are known.
pub fn agent(body: &SessionBody) -> String {
    let provider = body.provider();
    let agent = provider.agent().unwrap_or(provider.kind());
    match provider.model() {
        Some(model) => format!("{agent} {model}"),
        None => agent.to_string(),
    }
}

/// How many steps a session has.
pub fn steps(body: &SessionBody) -> String {
    let stats = body.stats();
    let steps = stats.prompts().saturating_add(stats.tools());
    things(steps.saturating_add(stats.responses()), "step")
}

/// How many steps in which time: from the first moment of the transcript to the last.
pub fn steps_in_time(body: &SessionBody) -> String {
    match body.started() {
        Some(started) => {
            let seconds = body.ended().seconds().saturating_sub(started.seconds());
            format!("{} in {}", steps(body), duration(seconds))
        }
        None => steps(body),
    }
}

/// Why a link is there: a line for each piece of evidence, with the tag that the record has.
pub fn reasons(link: &LogicalLink) -> Vec<String> {
    let from = match link.origin() {
        Some(origin) => format!(" {}", short(origin.as_str())),
        None => String::new(),
    };
    if link.kind() == LinkKind::Manual {
        return vec!["linked by hand".to_string()];
    }
    let reasons = link.evidence().iter();
    reasons
        .map(|one| format!("{} ({})", reason(one, &from), one.tag()))
        .collect()
}

/// The words for the tags of FORMATS section 3.1. `from` is the commit that the link was copied from.
fn reason(evidence: &Evidence, from: &str) -> String {
    match evidence {
        Evidence::Env(_) => "the committing process had the agent's marker".to_string(),
        // What was observed, and no more: `echo git commit` names such a command too (ARCHITECTURE section 5.2).
        Evidence::ToolCommit => {
            "heuristic: a shell command of the session ran when the commit was made, and names a committing Git command or printed the ID"
                .to_string()
        }
        Evidence::Files(MOST_FILES) => {
            format!(
                "the session edited {} or more files of the commit",
                digits(MOST_FILES.into())
            )
        }
        Evidence::Files(1) => "the session edited 1 file of the commit".to_string(),
        Evidence::Files(count) => {
            format!(
                "the session edited {} files of the commit",
                digits((*count).into())
            )
        }
        Evidence::Scan => "found afterwards by a scan".to_string(),
        Evidence::Trailer => "the commit message names the session".to_string(),
        Evidence::Rewrite(Rewrite::Amend) => format!("copied from{from}, which was amended"),
        Evidence::Rewrite(Rewrite::Rebase) => format!("copied from{from}, which was rebased"),
        Evidence::Forge(Forge::GitHub, number) => {
            format!("copied from{from} through pull request {number} on GitHub")
        }
        Evidence::Forge(Forge::GitLab, number) => {
            format!("copied from{from} through merge request {number} on GitLab")
        }
        Evidence::PatchId => format!("copied from{from}, which has an equal patch"),
        Evidence::Range => format!("copied from{from}, one of the commits that a person named"),
    }
}

/// The first digits of a commit and its subject line, or that it is not here.
pub fn commit_line(commit: &Commit) -> String {
    let id = short(commit.id.as_str());
    match &commit.known {
        Known::Here { subject } if subject.is_empty() => format!("{id}  (no subject line)"),
        Known::Here { subject } => format!("{id}  {subject}"),
        Known::Absent => format!("{id}  (not in this clone)"),
        Known::NotAsked => {
            format!("{id}  (not looked up: this Git would fetch it if it is not in this clone)")
        }
    }
}

/// The members of a commit in every JSON document.
pub fn commit_json(commit: &Commit) -> Vec<(String, Json)> {
    let (subject, is_here) = match &commit.known {
        Known::Here { subject } => (Some(text(subject)), Some(Json::Bool(true))),
        Known::Absent => (None, Some(Json::Bool(false))),
        Known::NotAsked => (None, None),
    };
    present([
        ("id", Some(text(commit.id.as_str()))),
        ("subject", subject),
        ("isHere", is_here),
    ])
}

/// The members that are there. A fact that is not known has no member.
pub fn present<const N: usize>(members: [(&str, Option<Json>); N]) -> Vec<(String, Json)> {
    let members = members.into_iter();
    members
        .filter_map(|(name, value)| Some((name.to_string(), value?)))
        .collect()
}

pub fn text(text: &str) -> Json {
    Json::String(text.to_string())
}

/// A time as RFC 3339.
pub fn time(time: Time) -> Json {
    let moment = Moment::from_seconds(time.seconds());
    // Every time that a record can hold is before the year 9999.
    Json::String(moment.map(Moment::to_rfc3339).unwrap_or_default())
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
            assert_eq!(reason(&evidence, " abc"), words);
        }
    }
}
