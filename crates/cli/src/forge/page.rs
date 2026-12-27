//! What `forge sync` prints. Nothing of an answer is among it but numbers and commit IDs.

use std::collections::BTreeSet;

use register_core::forge::name;
use register_core::ids::{CommitId, SessionKey};
use register_core::json::Json;
use register_core::record::{Evidence, Forge};
use register_core::resolve::{LeftOut, Written};
use register_render::terminal::Safe;

use super::Asked;
use super::ask::{Merged, Said};
use super::sync::{Found, One};
use crate::named::short;
use crate::output::{integer, object};
use crate::view::{NEWER_RECORDS, UNKNOWN_CLASSES, commit_line, present, text};
use crate::words::{digits, things};

/// The words in `notes` (FORMATS section 8).
const CUT: &str = "commit list was cut";
const GONE: &str = "commit list is gone";
const REBASE: &str = "merged by rebase";
const UNCLEAR: &str = "way of merging is not known";

pub fn lines(found: &Found, asked: &Asked<'_>, program: &str) -> Vec<Safe> {
    let mut lines: Vec<String> = Vec::new();
    for one in &found.commits {
        if let Said::Merged(merged) = &one.said {
            lines.extend(of_request(one, merged, found, asked, program));
            lines.push(String::new());
        }
    }
    lines.extend(summary(found, asked, program));
    lines.iter().map(|line| Safe::escape(line)).collect()
}

/// What is said of a commit that a request made.
fn of_request(
    one: &One,
    merged: &Merged,
    found: &Found,
    asked: &Asked<'_>,
    program: &str,
) -> Vec<String> {
    let kind = match found.project.forge() {
        Forge::GitHub => "pull request",
        Forge::GitLab => "merge request",
    };
    let mut lines = vec![
        commit_line(&one.commit),
        // As a person types it, without the commas of a count.
        format!("  {kind} {} of {}", merged.number, found.project),
    ];
    let new = match asked.is_dry {
        true => "not recorded yet",
        false => "recorded",
    };
    lines.extend(one.resolution.written.iter().map(|one| {
        let origin = from(one.origin.as_ref());
        format!("  {}  from {origin}: {new}", one.session.as_str())
    }));
    lines.extend(one.resolution.left_out.iter().map(|one| {
        let session = one.session.as_ref();
        let session = session.map_or("no session", SessionKey::as_str);
        let origin = from(one.origin.as_ref());
        let reason = one.reason.as_str();
        format!("  {session}  from {origin}: left out, {reason}")
    }));
    if merged.is_gone {
        lines.push(format!(
            "  {GONE}: the forge does not say any more which commits the request had"
        ));
    }
    if merged.is_cut {
        lines.push(format!(
            "  {CUT}: the request has more commits than the forge lists"
        ));
    }
    if merged.is_rebase {
        lines.push(format!(
            "  {REBASE}: only its last commit is the origin of this one. '{program} resolve <range>' looks for those of the others"
        ));
    }
    if merged.is_unclear {
        lines.push(format!(
            "  {UNCLEAR}: the forge does not have the commit before this one, which would tell a rebase from a squash, so nothing is recorded for it. Run the command again later"
        ));
    }
    if one.resolution.may_be_incomplete {
        lines.push(format!("  {NEWER_RECORDS}"));
    }
    lines
}

/// The first digits of an origin. Every link through a request has one.
fn from(origin: Option<&CommitId>) -> &str {
    origin.map_or("", |id| short(id.as_str()))
}

/// How many commits are of a kind. One with several requests is one commit.
fn count(found: &Found, is: fn(&Said) -> bool) -> usize {
    let commits = found.commits.iter().filter(|one| is(&one.said));
    let ids: BTreeSet<&CommitId> = commits.map(|one| &one.commit.id).collect();
    ids.len()
}

fn is_not_there(said: &Said) -> bool {
    matches!(said, Said::NotThere)
}

/// Whether the commit is left to `resolve`.
fn is_in_request(said: &Said) -> bool {
    matches!(said, Said::InRequest)
}

/// What is said of all of them.
fn summary(found: &Found, asked: &Asked<'_>, program: &str) -> Vec<String> {
    let merged = count(found, |said| matches!(said, Said::Merged(_)));
    let not_there = count(found, is_not_there);
    let in_request = count(found, is_in_request);
    let commits = |count: usize| things(count as u64, "commit");
    let of_one = |count: usize, one, more| if count == 1 { one } else { more };
    let project = &found.project;
    let mut lines = vec![format!(
        "{} was asked about {}: a merged request made {}.",
        name(project.forge()),
        commits(found.asked),
        digits(merged as u64),
    )];
    if not_there > 0 {
        lines.push(format!(
            "{} {} not on {}. Push first, then ask again.",
            commits(not_there),
            of_one(not_there, "is", "are"),
            project.host()
        ));
    }
    if in_request > 0 {
        lines.push(format!(
            "{} {} to a merged request that names another commit as its own, so nothing was recorded for {}. '{program} resolve <range>' looks for what such a commit was made from, and records it with --write --accept-candidates.",
            commits(in_request),
            of_one(in_request, "belongs", "belong"),
            of_one(in_request, "it", "them"),
        ));
    }
    if found.linked > 0 {
        lines.push(format!(
            "{} {} a link already and {}.",
            commits(found.linked),
            of_one(found.linked, "has", "have"),
            of_one(found.linked, "stays as it is", "stay as they are"),
        ));
    }
    let has_new = found
        .commits
        .iter()
        .any(|one| !one.resolution.written.is_empty());
    if asked.is_dry && has_new {
        lines.push(
            "None of these links was recorded. The same command without --dry-run records what is new."
                .to_string(),
        );
    }
    lines.extend(found.cut.map(str::to_string));
    if found.has_unknown_classes {
        lines.push(UNKNOWN_CLASSES.to_string());
    }
    lines
}

pub fn json(found: &Found, asked: &Asked<'_>) -> Vec<(String, Json)> {
    let forge = match found.project.forge() {
        Forge::GitHub => "github",
        Forge::GitLab => "gitlab",
    };
    let commits = found.commits.iter().map(|one| commit(one, found));
    let is_incomplete = found
        .commits
        .iter()
        .any(|one| one.resolution.may_be_incomplete);
    let number = |count: usize| Some(integer(count as u64));
    present([
        ("forge", Some(text(forge))),
        ("project", Some(text(found.project.path()))),
        ("isDryRun", Some(Json::Bool(asked.is_dry))),
        ("commits", Some(Json::Array(commits.collect()))),
        ("notOnForge", number(count(found, is_not_there))),
        ("leftToResolve", number(count(found, is_in_request))),
        ("alreadyLinked", number(found.linked)),
        ("rangeIsCut", Some(Json::Bool(found.cut.is_some()))),
        (
            "mayBeIncomplete",
            Some(Json::Bool(is_incomplete || found.has_unknown_classes)),
        ),
    ])
}

fn commit(one: &One, found: &Found) -> Json {
    let (mut request, mut notes) = (None, Vec::new());
    if let Said::Merged(merged) = &one.said {
        request = Some(integer(merged.number));
        let all = [
            (merged.is_cut, CUT),
            (merged.is_gone, GONE),
            (merged.is_rebase, REBASE),
            (merged.is_unclear, UNCLEAR),
        ];
        let said = all.into_iter().filter(|(is_so, _)| *is_so);
        notes.extend(said.map(|(_, note)| text(note)));
    }
    let resolution = &one.resolution;
    Json::Object(present([
        ("id", Some(text(one.commit.id.as_str()))),
        ("request", request),
        (
            "written",
            Some(Json::Array(
                resolution.written.iter().map(written).collect(),
            )),
        ),
        (
            "leftOut",
            Some(Json::Array(
                resolution.left_out.iter().map(left_out).collect(),
            )),
        ),
        ("notes", Some(Json::Array(notes))),
        (
            "mayBeIncomplete",
            Some(Json::Bool(
                resolution.may_be_incomplete || found.has_unknown_classes,
            )),
        ),
    ]))
}

fn written(one: &Written) -> Json {
    Json::Object(present(link(
        Some(&one.session),
        &one.evidence,
        one.origin.as_ref(),
    )))
}

fn left_out(one: &LeftOut) -> Json {
    let link = link(one.session.as_ref(), &one.evidence, one.origin.as_ref());
    let reason = ("reason", Some(text(one.reason.as_str())));
    let [session, evidence, origin] = link;
    Json::Object(present([session, evidence, origin, reason]))
}

/// The members that `resolve` has for a link too.
fn link(
    session: Option<&SessionKey>,
    evidence: &Evidence,
    origin: Option<&CommitId>,
) -> [(&'static str, Option<Json>); 3] {
    let session =
        session.map(|key| object([("key", text(key.as_str())), ("id", text(key.id().as_str()))]));
    [
        ("session", session),
        ("evidence", Some(text(&evidence.tag()))),
        ("origin", origin.map(|id| text(id.as_str()))),
    ]
}
