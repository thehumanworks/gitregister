//! What the pages of both formats show of a session, in which order and under which names.

use std::collections::BTreeSet;
use std::iter;

use register_adapters::{Entry, Kind, Links, Moment, active_millis};
use register_core::ids::{CommitId, Time};
use register_core::record::Manifest;

use crate::words::Words;

/// A session, without its entries. It has no `Debug`, because a title is private.
#[derive(Clone, Copy)]
pub struct Session<'a> {
    pub manifest: &'a Manifest,
    /// The commits that the session is linked to. A page has each once, in the order of the IDs, however they are passed,
    /// and says so when they are not known to be all.
    pub links: Links<'a>,
}

/// The kinds of entries to show, at least one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kinds {
    prompt: bool,
    tool: bool,
    response: bool,
}

impl Kinds {
    /// Every kind.
    pub const ALL: Kinds = Kinds {
        prompt: true,
        tool: true,
        response: true,
    };

    /// These kinds, unless there is none.
    pub fn new(kinds: &[Kind]) -> Option<Kinds> {
        (!kinds.is_empty()).then(|| Kinds {
            prompt: kinds.contains(&Kind::Prompt),
            tool: kinds.contains(&Kind::Tool),
            response: kinds.contains(&Kind::Response),
        })
    }

    /// True when entries of this kind are shown.
    pub fn contains(self, kind: Kind) -> bool {
        match kind {
            Kind::Prompt => self.prompt,
            Kind::Tool => self.tool,
            Kind::Response => self.response,
        }
    }

    /// The line that says what is left out, if anything is.
    pub(crate) fn note(self) -> Option<&'static str> {
        match (self.prompt, self.tool, self.response) {
            (true, true, true) => None,
            (true, true, false) => Some("Only prompts and tool calls are shown."),
            (true, false, true) => Some("Only prompts and responses are shown."),
            (false, true, true) => Some("Only tool calls and responses are shown."),
            (true, false, false) => Some("Only prompts are shown."),
            (false, true, false) => Some("Only tool calls are shown."),
            (false, false, true) => Some("Only responses are shown."),
            // `new` gives no such value.
            (false, false, false) => Some("Nothing is shown."),
        }
    }
}

/// Follows a note of `Kinds`.
pub(crate) const WHOLE_SESSION: &str = " The facts above are those of the whole session.";
/// Stands where a transcript has nothing to show.
pub(crate) const NO_ENTRIES: &str = "No entries to show.";
/// Stands under the linked commits when a newer version recorded some of the links or withdrawals.
const NEWER_LINKS: &str = "some records of links are of a newer format and may be about this session: update gitregister to read them";
/// Stands for the text of a prompt or a response that has none.
pub(crate) const NO_TEXT: &str = "(no text)";

/// The name of one entry of this kind.
pub(crate) fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Prompt => "Prompt",
        Kind::Tool => "Tool call",
        Kind::Response => "Response",
    }
}

/// What a fact says.
pub(crate) enum Value<'a> {
    Ours(Words),
    /// Untrusted text.
    Text(&'a str),
    /// The commits, in order, each once.
    Commits(BTreeSet<&'a CommitId>),
}

impl<'a> Session<'a> {
    /// The title, or the session key when there is none: untrusted text.
    pub(crate) fn title(&self) -> &'a str {
        let key = self.manifest.body().session().as_str();
        self.manifest.title().unwrap_or(key)
    }

    /// The facts by name. One that the session does not have is left out. `entries` are those of the whole transcript,
    /// if there is one, for the active time.
    pub(crate) fn facts(
        &self,
        entries: Option<impl Iterator<Item = Entry>>,
    ) -> Vec<(&'static str, Value<'a>)> {
        let body = self.manifest.body();
        let (provider, stats) = (body.provider(), body.stats());
        let agent = provider.agent().unwrap_or(provider.kind());
        let time = |time: Time| {
            let moment = Moment::from_seconds(time.seconds())?;
            Some(Value::Ours(Words::time(moment)))
        };
        let steps = Words::steps(stats.prompts(), stats.tools(), stats.responses());
        let transcript = if entries.is_some() {
            "included"
        } else {
            "not available here, so this is a summary"
        };
        let facts = [
            ("Agent", Some(Value::Text(agent))),
            ("Model", provider.model().map(Value::Text)),
            ("Client", provider.client().map(Value::Text)),
            ("Version", provider.version().map(Value::Text)),
            ("Status", Some(Value::Ours(Words::fixed("Finished")))),
            ("Started", body.started().and_then(time)),
            ("Ended", time(body.ended())),
            (
                "Active time",
                entries
                    .and_then(active_millis)
                    .map(Words::duration)
                    .map(Value::Ours),
            ),
            ("Steps", Some(Value::Ours(steps))),
            ("Tokens", stats.tokens().map(Words::count).map(Value::Ours)),
        ];
        let after_links = [
            ("Transcript", Value::Ours(Words::fixed(transcript))),
            ("Session", Value::Text(body.session().as_str())),
            ("Session ID", Value::Text(body.session().id().as_str())),
        ];
        let facts = facts.into_iter();
        let facts = facts.filter_map(|(name, value)| Some((name, value?)));
        facts.chain(links(self.links)).chain(after_links).collect()
    }

    /// Who started the session and how many it started, by name, for the place below the facts: a session that belongs to
    /// others is not shown as if it stood alone (REQ-CAPTURE-010). `started` is `None` when the register is too large to
    /// count them.
    pub(crate) fn family(&self, started: Option<u64>) -> Vec<(&'static str, Value<'a>)> {
        let parent = self.manifest.body().parent();
        let parent = parent.map(|key| (STARTED_BY, Value::Text(key.as_str())));
        parent.into_iter().chain(sub_sessions(started)).collect()
    }
}

/// The name of the fact that says which session started one.
pub(crate) const STARTED_BY: &str = "Started by";

/// The fact that says how many sessions one started, by name, unless it started none. `started` is as in
/// [`Session::family`].
pub(crate) fn sub_sessions(started: Option<u64>) -> Option<(&'static str, Value<'static>)> {
    let words = match started {
        Some(0) => return None,
        Some(count) => Words::started(count),
        None => Words::fixed("not counted, because the register is too large"),
    };
    Some(("Sub-sessions", Value::Ours(words)))
}

/// The facts about the links of a session, by name.
pub(crate) fn links(links: Links<'_>) -> impl Iterator<Item = (&'static str, Value<'_>)> {
    let ours = |words| Value::Ours(Words::fixed(words));
    let linked = match links {
        Links::Part([]) => ours("none that this version can read"),
        Links::Whole(links) | Links::Part(links) => Value::Commits(links.iter().collect()),
        Links::NotRead => ours("not read, because the register is too large"),
    };
    let unread = matches!(links, Links::Part(_)).then(|| ("Unread links", ours(NEWER_LINKS)));
    iter::once(("Linked commits", linked)).chain(unread)
}

/// The entries of `kinds`, each with its place in the whole transcript, from 1. So an entry has the same number
/// whatever is shown beside it.
pub(crate) fn numbered(
    entries: impl Iterator<Item = Entry>,
    kinds: Kinds,
) -> impl Iterator<Item = (u64, Entry)> {
    (1..)
        .zip(entries)
        .filter(move |(_, entry)| kinds.contains(entry.kind))
}
