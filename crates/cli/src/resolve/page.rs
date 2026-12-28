//! What `resolve` prints of what was found.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SessionKey};
use register_core::json::Json;
use register_core::record::Evidence;
use register_core::resolve::{LeftOut, Origin, Reason, Written};
use register_render::terminal::Safe;

use super::{Asked, Decided, Found};
use crate::code::{Known, Told};
use crate::link::PURGED;
use crate::named::short;
use crate::output::object;
use crate::view::{NEWER_RECORDS, UNKNOWN_CLASSES, commit_line, present, subject_json, text};
use crate::words::{digits, things};

/// What stands below candidates (REQ-LINEAGE-003).
const NO_PROOF: &str = "Equal patches do not prove that one commit was made from the other.";

/// What stands below links that were recorded from messages, when candidates were asked for: a commit with such a link can be one
/// for another commit, and was none when this run looked.
const LOOK_AGAIN: &str = "Links were recorded from messages. Another run can now find these commits as candidates for others.";

/// The signs that no shell gives a meaning in the middle of a word, beside letters and digits. A brace has one: `m{1..1}` is
/// `m1` to a shell.
const PLAIN: &str = "._/~^@-";

pub fn lines(found: &Found, asked: &Asked<'_>, program: &str) -> Vec<Safe> {
    let mut lines: Vec<String> = Vec::new();
    for (told, decided) in found.question.commits.iter().zip(&found.decision.commits) {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(commit_line(&told.commit));
        lines.extend(observations(decided, &found.decision.purged, asked));
        lines.extend(nothing(told, decided, found));
        lines.extend(commands(&told.commit.id, decided, asked, program));
        lines.extend(one_commit(found, asked));
        lines.extend(doubts(told, decided, found));
    }
    let mut last: Vec<String> = Vec::new();
    last.extend(
        found
            .decision
            .not_searched
            .iter()
            .map(|why| format!("{why}.")),
    );
    last.extend(look_again(found, asked).map(str::to_string));
    last.extend(found.cut.map(str::to_string));
    if found.decision.has_unknown_classes {
        last.push(UNKNOWN_CLASSES.to_string());
    }
    if !last.is_empty() && !lines.is_empty() {
        lines.push(String::new());
    }
    lines.extend(last);
    lines.iter().map(|line| Safe::escape(line)).collect()
}

/// That a second run can find more, if it can.
fn look_again(found: &Found, asked: &Asked<'_>) -> Option<&'static str> {
    let commits = found.decision.commits.iter();
    let mut written = commits.flat_map(|one| &one.resolution.written);
    let is_named = written.any(|one| one.evidence == Evidence::Trailer);
    (asked.write && asked.accept && is_named).then_some(LOOK_AGAIN)
}

/// A line for each reason to link the commit to a session, with what became of it.
fn observations(
    decided: &Decided,
    purged: &BTreeSet<SessionKey>,
    asked: &Asked<'_>,
) -> Vec<String> {
    let resolution = &decided.resolution;
    let new = match asked.write {
        true => "recorded",
        false => "not recorded yet",
    };
    let is_typed = waiting(decided).len() > 1;
    let how = |evidence: &_, session: Option<&_>, origin: Option<&_>| {
        let id = origin.map_or("", |id: &CommitId| match is_typed {
            // The whole ID: a branch can have its first digits for a name.
            true => id.as_str(),
            false => short(id.as_str()),
        });
        how(evidence, id, others(session, &resolution.others))
    };
    let mut lines = Vec::new();
    for evidence in [Evidence::Trailer, Evidence::PatchId, Evidence::Range] {
        let written = resolution.written.iter();
        for one in written.filter(|one| one.evidence == evidence) {
            let how = how(&one.evidence, Some(&one.session), one.origin.as_ref());
            let is_purged = purged.contains(&one.session);
            let purged = if is_purged { PURGED } else { "" };
            lines.push(format!("  {}  {how}: {new}{purged}", one.session.as_str()));
        }
        let left_out = resolution.left_out.iter();
        for one in left_out.filter(|one| one.evidence == evidence) {
            let session = one
                .session
                .as_ref()
                .map_or("no session", SessionKey::as_str);
            let how = how(&one.evidence, one.session.as_ref(), one.origin.as_ref());
            lines.push(format!(
                "  {session}  {how}: left out, {}",
                one.reason.as_str()
            ));
        }
    }
    lines
}

/// How many more commits with an equal patch have a session.
fn others(session: Option<&SessionKey>, others: &BTreeMap<SessionKey, usize>) -> usize {
    let count = session.and_then(|session| others.get(session));
    count.copied().unwrap_or_default()
}

/// The candidates that `--accept-candidates` would take. With several of them a person is told to type the ID of one.
fn waiting(decided: &Decided) -> BTreeSet<&CommitId> {
    let is_waiting = |one: &&LeftOut| one.reason == Reason::CandidateNotAccepted;
    let waiting = decided.resolution.left_out.iter().filter(is_waiting);
    waiting.filter_map(|one| one.origin.as_ref()).collect()
}

/// Where a session was found.
fn how(evidence: &Evidence, origin: &str, others: usize) -> String {
    match evidence {
        Evidence::PatchId => {
            let others = match others {
                0 => String::new(),
                1 => " (1 other has one too)".to_string(),
                more => format!(" ({} others have one too)", digits(more as u64)),
            };
            format!("candidate {origin}, an equal patch{others}")
        }
        Evidence::Range => format!("from {origin}"),
        _ => "named in the message".to_string(),
    }
}

/// The words for a commit of which nothing was found, or for a range that says nothing of it.
fn nothing(told: &Told, decided: &Decided, found: &Found) -> Option<String> {
    let resolution = &decided.resolution;
    let line = if found.question.from.is_some() {
        if !resolution.from.is_empty() {
            return None;
        }
        "no commit of the range has a session"
    } else if !resolution.written.is_empty() || !resolution.left_out.is_empty() {
        return None;
    } else if !told.commit.known.is_here() {
        "neither its message nor its change can be read here"
    } else if !is_read(told) {
        "no session is found in another way than by its message"
    } else if found.decision.not_searched.is_some()
        || decided.obstacle.is_some()
        || !decided.uncompared.is_empty()
    {
        "no session is named in the message"
    } else {
        "no session is named in the message, and no new one is found by an equal patch"
    };
    Some(format!("  {line}"))
}

/// Whether its message was read.
fn is_read(told: &Told) -> bool {
    matches!(told.commit.known, Known::Here { .. })
}

/// What a candidate is worth, and the commands that record what is not recorded.
fn commands(id: &CommitId, decided: &Decided, asked: &Asked<'_>, program: &str) -> Vec<String> {
    let resolution = &decided.resolution;
    // The whole ID: a branch can have its first digits for a name, and they name no commit that is not here.
    let id = id.as_str();
    let mut lines = Vec::new();
    if !resolution.candidates.is_empty() {
        lines.push(format!("    {NO_PROOF}"));
    }
    if !asked.write && !resolution.written.is_empty() {
        let is_plain = |range: &str| {
            let mut signs = range.chars();
            signs.all(|sign| sign.is_ascii_alphanumeric() || PLAIN.contains(sign))
        };
        let command = match asked.from {
            None => format!("'{program} resolve {id} --write'"),
            Some(range) if is_plain(range) => {
                format!("'{program} resolve {id} --from {range} --write'")
            }
            Some(_) => "the same command with --write".to_string(),
        };
        lines.push(format!("    {command} records what is not recorded yet"));
    }
    let origins = waiting(decided);
    if !origins.is_empty() {
        let candidates = if origins.len() == 1 {
            "candidate"
        } else {
            "candidates"
        };
        lines.push(format!(
            "    '{program} resolve {id} --write --accept-candidates' also records the {candidates}"
        ));
        if origins.len() > 1 {
            lines.push("    '--from <candidate>' instead of '--accept-candidates' records the sessions of that one alone".to_string());
        }
    }
    lines
}

/// That a name after `--from`, such as that of a branch, is one commit.
fn one_commit(found: &Found, asked: &Asked<'_>) -> Option<String> {
    asked.from.filter(|name| !name.contains(".."))?;
    let commit = found.question.from.as_ref()?.first()?;
    Some(format!(
        "  --from took one commit, {}. A range such as main..topic takes the commits of a branch.",
        short(commit.as_str())
    ))
}

/// Why there can be more to know of a commit.
fn doubts(told: &Told, decided: &Decided, found: &Found) -> Vec<String> {
    let mut lines = Vec::new();
    if told.said.names_more {
        lines.push("  the message names more sessions than are read".to_string());
    }
    // When nothing was compared, that is said once for all of them.
    if found.decision.not_searched.is_none() {
        lines.extend(decided.obstacle.map(|why| {
            format!(
                "  it could not be compared with other commits: {}",
                why.as_str()
            )
        }));
        lines.extend(decided.uncompared.iter().map(|(why, count)| {
            format!(
                "  {} could not be compared with it: {}",
                things(*count as u64, "linked commit"),
                why.as_str()
            )
        }));
    }
    if decided.has_newer {
        lines.push(format!("  {NEWER_RECORDS}"));
    }
    lines
}

pub fn json(found: &Found, asked: &Asked<'_>) -> Vec<(String, Json)> {
    let commits = found.question.commits.iter().zip(&found.decision.commits);
    let commits = commits.map(|(told, decided)| commit(told, decided, found));
    let not_searched = found.decision.not_searched.is_some();
    present([
        ("commits", Some(Json::Array(commits.collect()))),
        ("rangeIsCut", Some(Json::Bool(found.question.is_cut))),
        ("isWritten", Some(Json::Bool(asked.write))),
        ("candidatesNotSearched", Some(Json::Bool(not_searched))),
    ])
}

fn commit(told: &Told, decided: &Decided, found: &Found) -> Json {
    let resolution = &decided.resolution;
    let [subject, is_cut] = subject_json(&told.commit);
    let named = resolution.named.iter().map(|one| {
        object([
            ("key", text(one.key.as_str())),
            ("id", text(one.key.id().as_str())),
            ("hasEntry", Json::Bool(one.has_entry)),
        ])
    });
    let may_be_incomplete = resolution.may_be_incomplete
        || decided.obstacle.is_some()
        || !decided.uncompared.is_empty()
        || !is_read(told)
        || found.question.is_from_cut
        || found.decision.has_unknown_classes;
    Json::Object(present([
        ("id", Some(text(told.commit.id.as_str()))),
        subject,
        is_cut,
        ("named", Some(Json::Array(named.collect()))),
        ("candidates", Some(origins(&resolution.candidates))),
        ("from", Some(origins(&resolution.from))),
        ("written", Some(list(&resolution.written, written))),
        ("leftOut", Some(list(&resolution.left_out, left_out))),
        ("mayBeIncomplete", Some(Json::Bool(may_be_incomplete))),
    ]))
}

pub fn list<T>(items: &[T], one: fn(&T) -> Json) -> Json {
    Json::Array(items.iter().map(one).collect())
}

fn session(key: &SessionKey) -> Json {
    object([("key", text(key.as_str())), ("id", text(key.id().as_str()))])
}

fn origins(origins: &[Origin]) -> Json {
    list(origins, |one| {
        object([
            ("origin", text(one.commit.as_str())),
            ("sessions", list(&one.sessions, session)),
        ])
    })
}

/// A link that is recorded. `forge sync` shows it with the same members.
pub fn written(one: &Written) -> Json {
    Json::Object(present([
        ("session", Some(session(&one.session))),
        ("evidence", Some(text(&one.evidence.tag()))),
        ("origin", one.origin.as_ref().map(|id| text(id.as_str()))),
    ]))
}

/// A link that is not. `forge sync` shows it with the same members.
pub fn left_out(one: &LeftOut) -> Json {
    Json::Object(present([
        ("session", one.session.as_ref().map(session)),
        ("evidence", Some(text(&one.evidence.tag()))),
        ("origin", one.origin.as_ref().map(|id| text(id.as_str()))),
        ("reason", Some(text(one.reason.as_str()))),
    ]))
}
