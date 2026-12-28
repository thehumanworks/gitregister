//! What the commands say of a session, in words and as JSON, in one place, so that they agree.

use register_adapters::Moment;
use register_core::ids::{SessionKey, SnapshotId, Time};
use register_core::json::Json;
use register_core::query::{Current, SessionFacts, Standing};
use register_core::record::{Provider, SessionBody};
use register_render::shown::{self, NO_SUBJECT, NOT_IN_CLONE, NOT_LOOKED_UP, UNREAD};
pub use register_render::shown::{NEWER_RECORDS, State, UNKNOWN_CLASSES, reasons};

use crate::code::{Commit, Known};
use crate::content::Content;
use crate::named::short;
use crate::output::{integer, object};
use crate::words::{duration, minute, things};

/// A session with what the store holds of it.
pub struct Shown<'a> {
    pub facts: &'a SessionFacts,
    pub content: &'a Content,
    /// Whether a link or a withdrawal of a newer format is about a commit that the session is shown for.
    pub is_touched: bool,
    /// How many sessions it started. None when not every session of the ledger was read, so that a count would be too low.
    pub started: Option<u64>,
}

impl<'a> Shown<'a> {
    /// The same for the rules that every reader has.
    fn shared(&self) -> shown::Shown<'a> {
        shown::Shown {
            facts: self.facts,
            content: self.content.borrowed(),
        }
    }

    pub fn state(&self) -> State {
        self.shared().state()
    }

    /// The state in a line, with what follows from it.
    pub fn state_line(&self, program: &str) -> String {
        let state = self.state();
        match self.facts.standing {
            Standing::Purged { at } => format!("{} at {}", state.as_str(), minute(at)),
            _ => state.in_words(program),
        }
    }

    /// The current snapshots, when there are any.
    pub fn current(&self) -> Option<&'a Current> {
        self.shared().current()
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
        self.shared().body()
    }

    /// The session that started this one.
    pub fn parent(&self) -> Option<&'a SessionKey> {
        self.shared().parent()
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
        self.shared().manifest()?.title()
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
        let older = self.shared().older();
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
            (
                "olderSnapshot",
                older.map(|older| text(older.snapshot_id().as_str())),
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

/// The first digits of a commit and its subject line, or that it is not here.
pub fn commit_line(commit: &Commit) -> String {
    let id = short(commit.id.as_str());
    match &commit.known {
        Known::Here { subject } if subject.text().is_empty() => format!("{id}  {NO_SUBJECT}"),
        Known::Here { subject } => format!("{id}  {}", subject.as_ref()),
        Known::Unread => format!("{id}  {UNREAD}"),
        Known::Absent => format!("{id}  {NOT_IN_CLONE}"),
        Known::NotAsked => format!("{id}  {NOT_LOOKED_UP}"),
    }
}

/// The members of a commit in every JSON document.
pub fn commit_json(commit: &Commit) -> Vec<(String, Json)> {
    let is_here = match &commit.known {
        Known::NotAsked => None,
        known => Some(Json::Bool(known.is_here())),
    };
    let [subject, is_cut] = subject_json(commit);
    present([
        ("id", Some(text(commit.id.as_str()))),
        subject,
        is_cut,
        ("isHere", is_here),
    ])
}

/// The members of the subject of a commit in every JSON document: what is kept of it, and that this is not all.
pub fn subject_json(commit: &Commit) -> [(&'static str, Option<Json>); 2] {
    let subject = match &commit.known {
        Known::Here { subject } => Some(subject),
        Known::Unread | Known::Absent | Known::NotAsked => None,
    };
    let is_cut = subject.filter(|subject| subject.is_cut());
    [
        ("subject", subject.map(|subject| text(subject.text()))),
        ("subjectIsCut", is_cut.map(|_| Json::Bool(true))),
    ]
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
