//! Records of the Agent Trace format, version 0.1.0 (FORMATS section 9, REQ-QUERY-007).
//!
//! A record says of the lines that a commit adds which session wrote them, as far as that can be told. It names sessions by
//! their keys and IDs and lines by their hashes: no text of a transcript goes into it (REQ-PRIV-005).

mod search;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use register_kernel::{hex, sha256};

use crate::ids::{CommitId, SessionId, SessionKey, Time};
use crate::json::{self, Json};
use crate::ledger::LogicalLink;
use crate::patch::{Added, Run};
use crate::record::Provider;

pub use search::{MOST_WORK, Questions, Search, Writers};

/// The version of the format.
const VERSION: &str = "0.1.0";

/// The vendors of the models of the agents that are known by name.
const VENDORS: [(&str, &str); 2] = [("claude-code", "anthropic"), ("codex", "openai")];

/// A session whose calls are looked at for the commit.
#[derive(Debug, Clone, Copy)]
pub struct Session<'a> {
    pub key: &'a SessionKey,
    pub tie: Tie<'a>,
    /// What its entry says of the agent. None when it has no entry.
    pub provider: Option<&'a Provider>,
}

/// What a session has to do with the commit.
#[derive(Debug, Clone, Copy)]
pub enum Tie<'a> {
    /// It has these links that count.
    Links(&'a [LogicalLink]),
    /// It has none, and this session started it.
    StartedBy(&'a SessionKey),
}

impl<'a> Session<'a> {
    fn links(&self) -> &'a [LogicalLink] {
        match self.tie {
            Tie::Links(links) => links,
            Tie::StartedBy(_) => &[],
        }
    }
}

/// What a record says.
#[derive(Debug, Clone, Copy)]
pub struct Record<'a> {
    pub commit: &'a CommitId,
    /// The time of [`first_link`] in the form of RFC 3339.
    pub timestamp: &'a str,
    /// The version of this program.
    pub program_version: &'a str,
    pub sessions: &'a [Session<'a>],
    /// The files, and for each of their runs the place in `sessions` of the session that wrote it. None when the lines of the
    /// commit could not be read.
    pub files: Option<(&'a [Added<'a>], &'a Writers)>,
}

/// When the first of these links was recorded.
pub fn first_link(sessions: &[Session<'_>]) -> Option<Time> {
    let links = sessions.iter().flat_map(Session::links);
    links.map(LogicalLink::at).min()
}

impl Record<'_> {
    /// Writes the record as JSON on one line, without a line end. A commit can add a million runs of lines, so each file is written
    /// as it is come to.
    pub fn write(&self, out: &mut impl fmt::Write) -> fmt::Result {
        let vcs = object([
            ("type", text("git")),
            ("revision", text(self.commit.as_str())),
        ]);
        let mut members = vec![
            ("version", text(VERSION)),
            ("id", text(&uuid(self.commit))),
            ("timestamp", text(self.timestamp)),
            ("vcs", vcs),
        ];
        members.extend(self.tool().map(|tool| ("tool", tool)));
        out.write_str(&open(members, "files"))?;
        if let Some((files, writers)) = self.files {
            let mut writers = writers.iter();
            let mut between = "";
            for file in files {
                out.write_str(between)?;
                between = ",";
                let path = text(&String::from_utf8_lossy(&file.path));
                out.write_str(&open([("path", path)], "conversations"))?;
                let writers = writers.next().map(Vec::as_slice).unwrap_or_default();
                self.conversations(file, writers, out)?;
                out.write_str("]}")?;
            }
        }
        out.write_str("],\"metadata\":")?;
        out.write_str(&json::write(&object([("gitregister", self.metadata())])))?;
        out.write_str("}")
    }

    /// The agent program, when all linked sessions say the same of it.
    fn tool(&self) -> Option<Json> {
        let linked = self.sessions.iter();
        let linked = linked.filter(|one| matches!(one.tie, Tie::Links(_)));
        let mut tools = linked.map(|one| {
            let name = one.provider.and_then(Provider::agent);
            (
                name.unwrap_or(one.key.provider()),
                one.provider.and_then(Provider::version),
            )
        });
        let (name, version) = tools.next()?;
        if !tools.all(|other| other == (name, version)) {
            return None;
        }
        let version = version.map(|version| ("version", text(version)));
        Some(object([("name", text(name))].into_iter().chain(version)))
    }

    /// Writes who wrote the lines of a file: the sessions in the order of their IDs, and then nobody that is known.
    fn conversations(
        &self,
        file: &Added<'_>,
        writers: &[Option<usize>],
        out: &mut impl fmt::Write,
    ) -> fmt::Result {
        let mut of_sessions: BTreeMap<&str, (&Session<'_>, Vec<&Run<'_>>)> = BTreeMap::new();
        let mut unknown = Vec::new();
        let mut writers = writers.iter();
        for run in &file.runs {
            let writer = writers.next().copied().flatten();
            match writer.and_then(|at| self.sessions.get(at)) {
                Some(one) => {
                    let of = of_sessions.entry(one.key.id().as_str());
                    of.or_insert((one, Vec::new())).1.push(run);
                }
                None => unknown.push(run),
            }
        }
        let mut between = "";
        for (id, (one, runs)) in of_sessions {
            let model = model(one).map(|model| ("model_id", Json::String(model)));
            let contributor = object([("type", text("ai"))].into_iter().chain(model));
            let url = Json::String(format!("urn:gitregister:session:{id}"));
            let members = [("url", url), ("contributor", contributor)];
            out.write_str(between)?;
            out.write_str(&open(members, "ranges"))?;
            ranges(&runs, out)?;
            between = ",";
        }
        if !unknown.is_empty() {
            let contributor = object([("type", text("unknown"))]);
            out.write_str(between)?;
            out.write_str(&open([("contributor", contributor)], "ranges"))?;
            ranges(&unknown, out)?;
        }
        Ok(())
    }

    /// Every session that the record names.
    pub fn named(&self) -> BTreeSet<&SessionKey> {
        let linked = self.sessions.iter().filter(|one| !one.links().is_empty());
        let started = self.started();
        let started = started.values().flat_map(|(key, parent)| [*key, *parent]);
        linked.map(|one| one.key).chain(started).collect()
    }

    /// The sessions with a conversation that have no link, by their IDs, each with the one that started it.
    fn started(&self) -> BTreeMap<&SessionId, (&SessionKey, &SessionKey)> {
        let writers = self.files.iter().flat_map(|(_, writers)| *writers);
        let writers: BTreeSet<usize> = writers.flatten().copied().flatten().collect();
        let sessions = writers.into_iter().filter_map(|at| self.sessions.get(at));
        let started = sessions.filter_map(|one| match one.tie {
            Tie::StartedBy(parent) => Some((one.key.id(), (one.key, parent))),
            Tie::Links(_) => None,
        });
        started.collect()
    }

    /// The links, in the order of the sessions' IDs, and what the record does not have as the commit has it.
    fn metadata(&self) -> Json {
        let mut linked: Vec<&Session<'_>> = self.sessions.iter().collect();
        linked.sort_by_key(|one| one.key.id());
        let links = linked.into_iter().flat_map(|one| {
            let links = one.links().iter();
            links.map(|link| {
                let evidence = link.evidence().iter().map(|one| Json::String(one.tag()));
                let origin = link
                    .origin()
                    .map(|origin| ("origin", text(origin.as_str())));
                let members = [
                    ("session", named(one.key)),
                    ("kind", text(link.kind().as_str())),
                    ("evidence", Json::Array(evidence.collect())),
                ];
                object(members.into_iter().chain(origin))
            })
        });
        let mut members = vec![
            ("version", text(self.program_version)),
            ("links", Json::Array(links.collect())),
        ];
        let started = self.started().into_values().map(|(key, parent)| {
            object([("session", named(key)), ("of", text(parent.id().as_str()))])
        });
        let started: Vec<Json> = started.collect();
        if !started.is_empty() {
            members.push(("startedSessions", Json::Array(started)));
        }
        let is_no_text = |file: &Added<'_>| std::str::from_utf8(&file.path).is_err();
        match self.files {
            None => members.push(("patchNotRead", Json::Bool(true))),
            Some((files, _)) if files.iter().any(is_no_text) => {
                members.push(("pathNotUtf8", Json::Bool(true)));
            }
            Some(_) => {}
        }
        object(members)
    }
}

/// How a session is named beside its links.
fn named(session: &SessionKey) -> Json {
    object([
        ("key", text(session.as_str())),
        ("id", text(session.id().as_str())),
    ])
}

/// The model of a session as `<vendor>/<model>`, when both are known.
fn model(one: &Session<'_>) -> Option<String> {
    let provider = one.provider?;
    let mut vendors = VENDORS.iter();
    let (_, vendor) = vendors.find(|(kind, _)| *kind == provider.kind())?;
    Some(format!("{vendor}/{}", provider.model()?))
}

/// Writes the runs of a conversation, and the ends of their array and of the conversation.
fn ranges(runs: &[&Run<'_>], out: &mut impl fmt::Write) -> fmt::Result {
    let mut between = "";
    for run in runs {
        let range = object([
            ("start_line", Json::Number(run.start().to_string())),
            ("end_line", Json::Number(run.end().to_string())),
            (
                "content_hash",
                Json::String(format!("sha256:{}", run.hash())),
            ),
        ]);
        out.write_str(between)?;
        out.write_str(&json::write(&range))?;
        between = ",";
    }
    out.write_str("]}")
}

/// The start of an object: these members, and one with this name whose value is an array that is still open.
fn open<'k>(members: impl IntoIterator<Item = (&'k str, Json)>, array: &str) -> String {
    let mut start = json::write(&object(members));
    start.pop();
    start + ",\"" + array + "\":["
}

/// The ID of the record of a commit, a UUID of version 8.
fn uuid(commit: &CommitId) -> String {
    let named = format!("gitregister agent-trace 1\0{}", commit.as_str());
    let mut out = String::new();
    for (at, byte) in sha256::digest(named.as_bytes()).iter().take(16).enumerate() {
        if [4, 6, 8, 10].contains(&at) {
            out.push('-');
        }
        // The first four bits of one are the version, 1000, and the first two of the other the variant, 10.
        out += &hex::encode(&[match at {
            6 => (byte | 0xf0) & 0x8f,
            8 => (byte | 0xc0) & 0xbf,
            _ => *byte,
        }]);
    }
    out
}

fn text(text: &str) -> Json {
    Json::String(text.to_string())
}

fn object<'k>(members: impl IntoIterator<Item = (&'k str, Json)>) -> Json {
    let members = members.into_iter();
    Json::Object(
        members
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
    )
}
