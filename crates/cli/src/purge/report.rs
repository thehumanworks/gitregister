//! What `purge` says: the document (FORMATS section 8, `purge`) and the text form. No title and no prompt is in either.

use register_core::json::Json;
use register_core::sync::purge::Ending;
use register_core::sync::transport::{Remote, shown_url};
use register_render::terminal::Safe;

use super::here::Left;
use super::{Done, Visited};
use crate::fetch::fail;
use crate::output::{Answer, integer, object};
use crate::view::text;
use crate::words::{size, things};

/// What is said of a remote, in both forms.
pub(crate) struct Row<'a> {
    remote: &'a str,
    place: Option<&'a Remote>,
    /// None in a dry run.
    ending: Option<Ending>,
    problem: Option<&'a str>,
    /// What the remote or Git said.
    words: Option<&'a str>,
}

impl Visited {
    pub(crate) fn row(&self) -> Row<'_> {
        match self {
            Visited::Tried(removed) => {
                let received = &removed.done.received;
                Row {
                    remote: received.remote.as_str(),
                    place: removed.done.place.as_ref(),
                    ending: Some(removed.ending),
                    problem: received.problem.as_deref(),
                    words: received.words.as_deref(),
                }
            }
            Visited::Would(remote, (place, problem)) => Row {
                remote: remote.as_str(),
                place: place.as_ref(),
                ending: None,
                problem: problem.as_deref(),
                words: None,
            },
            Visited::GivenUp(remote) => Row {
                remote: remote.as_str(),
                place: None,
                ending: Some(Ending::GivenUp),
                problem: None,
                words: None,
            },
        }
    }
}

/// The answer in both forms.
pub(super) fn answer(done: &Done, is_dry: bool, program: &str) -> Answer {
    let rows: Vec<Row<'_>> = done.remotes.iter().map(Visited::row).collect();
    let here = &done.here;
    let key = done.session.as_str();
    let mut removed = vec![
        ("snapshots", integer(here.snapshots)),
        ("bytes", integer(here.bytes)),
    ];
    // Of what would be done nothing is known yet.
    removed.extend((!is_dry).then_some(("isRemoved", Json::Bool(here.left == Left::Nothing))));
    let mut json = vec![
        (
            "session",
            object([("key", text(key)), ("id", text(done.session.id().as_str()))]),
        ),
        ("isDryRun", Json::Bool(is_dry)),
        ("wasKnown", Json::Bool(here.was_known)),
        ("here", members(removed)),
        (
            "remotes",
            Json::Array(rows.iter().map(|row| member(row, is_dry)).collect()),
        ),
    ];
    json.extend(here.source.as_ref().map(|path| ("sourceFile", text(path))));

    let mut lines = vec![of_this_clone(done, is_dry)];
    for row in &rows {
        lines.extend(of_remote(row, is_dry));
    }
    lines.extend(here.source.as_ref().map(|path| {
        format!("The agent's own file of the session is {path}. It stays as it is; delete it if the text must not be on this machine.")
    }));
    let json = json.into_iter();
    let mut answer = Answer {
        json: json
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
        ..Answer::done(lines.iter().map(|line| Safe::escape(line)).collect())
    };
    let merged = done.remotes.iter().filter_map(|one| match one {
        Visited::Tried(removed) => removed.done.received.merge.as_ref(),
        Visited::Would(..) | Visited::GivenUp(_) => None,
    });
    let notes = merged.flat_map(|merge| merge.notes.clone());
    answer.notes.extend(notes);
    if !is_dry {
        add_problems(&mut answer, done, &rows, program);
    }
    answer
}

/// Adds what is not done. Every ending but the good ones has a sentence that says what to do.
fn add_problems(answer: &mut Answer, done: &Done, rows: &[Row<'_>], program: &str) {
    let mut sentences: Vec<String> = Vec::new();
    for problem in &done.problems {
        sentences.push(format!("this clone: {problem}"));
    }
    let left = rows
        .iter()
        .filter(|row| row.ending.is_some_and(|ending| !ending.is_over()));
    let left: Vec<&Row<'_>> = left.collect();
    for row in &left {
        sentences.push(format!(
            "{}: {}",
            row.remote,
            row.problem.unwrap_or_default()
        ));
    }
    if sentences.is_empty() {
        return;
    }
    let mut names: Vec<&str> = left.iter().map(|row| row.remote).collect();
    if !done.problems.is_empty() {
        names.insert(0, "this clone");
    }
    let all = match sentences.as_slice() {
        [one] => one.clone(),
        _ => format!(
            "not done: {}. The error of each says what to do.",
            names.join(", ")
        ),
    };
    sentences.push(format!(
        "the session is hidden already. '{program} purge {}' finishes what is not done.",
        done.session.as_str()
    ));
    fail(answer, sentences, all);
}

fn of_this_clone(done: &Done, is_dry: bool) -> String {
    let here = &done.here;
    let result = match (is_dry, here.was_purged) {
        (true, false) => "would purge",
        (true, true) | (false, true) => "already purged",
        (false, false) => "purged",
    };
    let is_there = here.snapshots > 0;
    let removed = match (is_dry, here.left) {
        (true, _) => "to be removed from this clone",
        (false, Left::Nothing) => "removed from this clone",
        (false, Left::Unknown) => "not known to be gone from this clone",
    };
    let what = match (is_there, here.was_known) {
        (true, _) => format!(
            "{} with {} of transcripts {removed}",
            things(here.snapshots, "snapshot"),
            size(here.bytes)
        ),
        // No ref of the register leads to it any more, so nobody can count it.
        (false, _) if here.left == Left::Unknown => {
            "it is not known that all of its content is gone from this clone".to_string()
        }
        (false, true) => "no transcript was in this clone".to_string(),
        (false, false) if done.remotes.is_empty() => {
            "no record of it was here, so no remote was asked; it is never recorded in this clone from now on"
                .to_string()
        }
        (false, false) => {
            "no record of it was here; it is never recorded in this clone from now on".to_string()
        }
    };
    format!("{result}  {}  ({what})", done.session.as_str())
}

fn shown(urls: &[String]) -> String {
    let urls: Vec<String> = urls.iter().map(|url| shown_url(url)).collect();
    urls.join(" and ")
}

pub(crate) fn of_remote(row: &Row<'_>, is_dry: bool) -> Vec<String> {
    let at = match row.place {
        Some(place) => {
            let (fetch, push) = (shown(place.fetch_urls()), shown(place.push_urls()));
            match fetch == push {
                true => format!("  ({fetch})"),
                false => format!("  (fetch: {fetch}, push: {push})"),
            }
        }
        None => String::new(),
    };
    let mut lines = vec![match (row.ending, row.problem) {
        (None, None) => format!("{}: would be visited{at}", row.remote),
        (None, Some(problem)) => format!("{}: would not be done{at}: {problem}", row.remote),
        (Some(Ending::GivenUp), _) if is_dry => {
            format!(
                "{}: would be given up, and nothing deleted there",
                row.remote
            )
        }
        (Some(Ending::GivenUp), _) => format!(
            "{}: given up. What it holds of the session is not deleted by this command.",
            row.remote
        ),
        (Some(Ending::NothingThere), _) => format!(
            "{}: nothing there{at}. A copy at an earlier URL of that name is not reached.",
            row.remote
        ),
        (Some(ending), _) => format!("{}: {}{at}", row.remote, ending.as_str()),
    }];
    if let Some(words) = row.words {
        let words = words.lines().filter(|line| !line.trim().is_empty());
        lines.extend(words.map(|line| format!("  Git: {line}")));
    }
    lines
}

pub(crate) fn member(row: &Row<'_>, is_dry: bool) -> Json {
    let urls =
        |urls: &[String]| Json::Array(urls.iter().map(|url| text(&shown_url(url))).collect());
    let (fetch, push) = match row.place {
        Some(place) => (place.fetch_urls(), place.push_urls()),
        None => (&[][..], &[][..]),
    };
    let mut row_members = vec![
        ("remote", text(row.remote)),
        (
            "urls",
            object([("fetch", urls(fetch)), ("push", urls(push))]),
        ),
    ];
    let ending = row.ending.filter(|_| !is_dry);
    row_members.extend(ending.map(|ending| ("result", text(ending.as_str()))));
    row_members.extend(row.problem.map(|problem| ("error", text(problem))));
    members(row_members)
}

pub(crate) fn members(members: Vec<(&'static str, Json)>) -> Json {
    let members = members.into_iter();
    Json::Object(
        members
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
    )
}
