//! The AgentSession v1 view (FORMATS section 5.2): one session as the JSON that viewers read.

use std::collections::BTreeSet;
use std::fmt::{self, Write};
use std::iter::Empty;

use register_core::ids::{CommitId, SessionKey, Time};
use register_core::json::{self, Json};
use register_core::record::{Manifest, Provider, SessionBody, Stats};

use crate::{Entry, Moment, Tool};

/// The commits that a session is linked to, by a link that is not void, and whether these are all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Links<'a> {
    /// All of them.
    Whole(&'a [CommitId]),
    /// Those that could be read. A link or a withdrawal of a newer format can add one or take one away.
    Part(&'a [CommitId]),
    /// They could not be read.
    NotRead,
}

/// The longest gap that counts as activity, in milliseconds.
const MAX_GAP: u64 = 300_000;

/// Writes the view of a stored snapshot to `out`, as compact JSON.
///
/// `links` has the commits that the session is linked to, by a link that is not void. The view has each once, in
/// the order of the IDs, however they are passed. `entries` are those of the stored transcript, or `None` when it
/// is not local; then the view is a summary. They are read twice, because the active time stands before the
/// transcript, and each is written before the next is read.
///
/// Arguments of a tool call come out two levels deeper than they were in their line, so the view can have 66
/// levels where a line of a transcript has 64. A reader of views must not use the limit for transcript lines.
pub fn write_view<I>(
    manifest: &Manifest,
    links: &[CommitId],
    entries: Option<I>,
    out: &mut impl Write,
) -> fmt::Result
where
    I: Iterator<Item = Entry> + Clone,
{
    write_filtered_view(manifest, Links::Whole(links), entries, |_| true, out)
}

/// Writes the view as `write_view` does, with only the entries for which `is_shown` says so. Everything else in it is
/// that of the whole session, so `entries` are all of them here too. When `links` are not known to be all, the view says so.
pub fn write_filtered_view<I>(
    manifest: &Manifest,
    links: Links<'_>,
    entries: Option<I>,
    is_shown: impl Fn(&Entry) -> bool,
    out: &mut impl Write,
) -> fmt::Result
where
    I: Iterator<Item = Entry> + Clone,
{
    let body = manifest.body();
    let known = Known {
        session: body.session(),
        body: Some(body),
        title: manifest.title(),
    };
    write_known(&known, links, entries, is_shown, out)
}

/// Writes the view of a session of which no transcript is local. `body` is that of its entry in the ledger. A session that
/// was only linked, or was purged, has none, and what only an entry says is not known then.
pub fn write_summary(
    session: &SessionKey,
    body: Option<&SessionBody>,
    links: Links<'_>,
    out: &mut impl Write,
) -> fmt::Result {
    let known = Known {
        session,
        body,
        // The ledger has no title.
        title: None,
    };
    write_known(&known, links, None::<Empty<Entry>>, |_| true, out)
}

/// What there is to say of a session beside its transcript.
struct Known<'a> {
    session: &'a SessionKey,
    body: Option<&'a SessionBody>,
    title: Option<&'a str>,
}

fn write_known<I>(
    known: &Known<'_>,
    links: Links<'_>,
    entries: Option<I>,
    is_shown: impl Fn(&Entry) -> bool,
    out: &mut impl Write,
) -> fmt::Result
where
    I: Iterator<Item = Entry> + Clone,
{
    let body = known.body;
    let provider = body.map(SessionBody::provider);
    let kind = provider.map_or(known.session.provider(), Provider::kind);
    let agent = provider.and_then(Provider::agent);
    let stats = body.map(SessionBody::stats);
    let steps = stats.map(|stats| {
        let steps = stats.prompts().saturating_add(stats.responses());
        steps.saturating_add(stats.tools())
    });
    let is_local = entries.is_some();
    let active = entries.clone().and_then(active_millis);
    let (links, are_links_whole) = match links {
        Links::Whole(links) => (links, true),
        Links::Part(links) => (links, false),
        Links::NotRead => (&[][..], false),
    };
    let links: BTreeSet<&CommitId> = links.iter().collect();

    out.write_char('{')?;
    for (key, value) in [
        ("contractVersion", number(1)),
        ("id", text(known.session.id().as_str())),
        ("title", text_or_null(known.title)),
        ("status", text("finished")),
        ("statusLabel", text("Finished")),
        (
            "provider",
            object([
                ("kind", text(kind)),
                ("label", text(agent.unwrap_or(kind))),
                ("agent", text_or_null(agent)),
                ("model", text_or_null(provider.and_then(Provider::model))),
                ("client", text_or_null(provider.and_then(Provider::client))),
                (
                    "version",
                    text_or_null(provider.and_then(Provider::version)),
                ),
            ]),
        ),
        ("actor", Json::Null),
        (
            "startedAt",
            body.and_then(SessionBody::started).map_or(Json::Null, time),
        ),
        (
            "endedAt",
            body.map_or(Json::Null, |body| time(body.ended())),
        ),
        ("summary", Json::Null),
        ("links", Json::Array(links.into_iter().map(link).collect())),
        (
            "metrics",
            object([
                ("steps", steps.map_or(Json::Null, number)),
                (
                    "tokens",
                    stats.and_then(Stats::tokens).map_or(Json::Null, number),
                ),
                ("costUsd", Json::Null),
                ("activeDurationMs", active.map_or(Json::Null, number)),
            ]),
        ),
    ] {
        write_member(key, &value, out)?;
        out.write_char(',')?;
    }

    out.write_str("\"transcript\":[")?;
    let shown = entries.into_iter().flatten().filter(is_shown);
    for (index, item) in shown.enumerate() {
        if index > 0 {
            out.write_char(',')?;
        }
        out.write_str(&json::write(&entry(item)))?;
    }
    out.write_str("],")?;

    let (level, reason, mut redacted) = if is_local {
        ("full", "local", Vec::new())
    } else {
        ("summary", "not-local", vec![text("transcript")])
    };
    if !are_links_whole {
        redacted.push(text("links"));
    }
    let access = object([
        ("level", text(level)),
        ("reason", text(reason)),
        ("transcriptAvailable", Json::Bool(is_local)),
        ("redacted", Json::Array(redacted)),
    ]);
    write_member("access", &access, out)?;
    out.write_char(',')?;
    let origin = object([
        ("adapter", text("gitregister")),
        ("nativeId", text(known.session.native())),
        ("url", Json::Null),
    ]);
    write_member("origin", &origin, out)?;
    out.write_char('}')
}

fn write_member(key: &str, value: &Json, out: &mut impl Write) -> fmt::Result {
    out.write_str(&json::write(&text(key)))?;
    out.write_char(':')?;
    out.write_str(&json::write(value))
}

fn link(commit: &CommitId) -> Json {
    object([
        ("type", text("commit")),
        ("ref", text(commit.as_str())),
        ("title", Json::Null),
        ("url", Json::Null),
    ])
}

fn entry(entry: Entry) -> Json {
    let id = entry.id.unwrap_or_else(|| entry.line.to_string());
    object([
        ("id", Json::String(id)),
        ("kind", text(entry.kind.as_str())),
        (
            "at",
            entry
                .at
                .map_or(Json::Null, |at| Json::String(at.to_rfc3339())),
        ),
        ("actor", Json::Null),
        // The contract has a text on every entry, an empty one on a tool call.
        ("text", Json::String(entry.text.unwrap_or_default())),
        ("tool", entry.tool.map_or(Json::Null, tool)),
        ("subType", Json::Null),
    ])
}

fn tool(tool: Tool) -> Json {
    let or_null = |text: Option<String>| text.map_or(Json::Null, Json::String);
    object([
        ("name", or_null(tool.name)),
        ("args", tool.args.unwrap_or(Json::Null)),
        ("summary", or_null(tool.summary)),
        ("result", or_null(tool.result)),
        ("status", text(tool.status.as_str())),
    ])
}

/// The time in which the session was at work: the spans of the entries, each moment once, and the gaps of at most
/// 300 seconds before them. `None` when no entry has a time.
pub fn active_millis(entries: impl Iterator<Item = Entry>) -> Option<u64> {
    let mut sum: u64 = 0;
    // The latest end of a span so far.
    let mut latest: Option<u64> = None;
    for entry in entries {
        let Some(start) = entry.at.or(entry.end).map(Moment::total_millis) else {
            continue;
        };
        // An end before the start is none.
        let end = entry.end.map_or(start, Moment::total_millis).max(start);
        let before = latest.unwrap_or(start);
        let gap = start.saturating_sub(before);
        if gap <= MAX_GAP {
            sum = sum.saturating_add(gap);
        }
        sum = sum.saturating_add(end.saturating_sub(start.max(before)));
        latest = Some(end.max(before));
    }
    latest.map(|_| sum)
}

/// A second of a record as RFC 3339. Every time that a record holds is before the year 9999.
fn time(time: Time) -> Json {
    let moment = Moment::from_seconds(time.seconds());
    moment.map_or(Json::Null, |moment| Json::String(moment.to_rfc3339()))
}

fn text(text: &str) -> Json {
    Json::String(text.to_string())
}

fn text_or_null(value: Option<&str>) -> Json {
    value.map_or(Json::Null, text)
}

fn number(value: u64) -> Json {
    Json::Number(value.to_string())
}

fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    let members = members.into_iter();
    Json::Object(
        members
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}
