//! The words and the JSON of `verify`.

use register_core::json::Json;
use register_core::verify::{Outcome, Problem, Problems, Reason};
use register_render::terminal::Safe;

use super::{Report, Since, Why, signatures};
use crate::output::{Answer, Status, integer};
use crate::words::{digits, things};

/// The most problems of a result that the text has. The JSON has all that were kept.
const SHOWN: usize = 50;

/// One of the four results.
struct Row<'r> {
    name: &'static str,
    outcome: Outcome,
    /// What was checked.
    detail: String,
    problems: Option<&'r Problems>,
    /// The lines about what is wrong, for a result that has no such problems.
    below: Vec<String>,
    /// What the JSON has beside that.
    facts: Vec<(&'static str, Json)>,
}

pub fn answer(report: &Report<'_>) -> Answer {
    let rows = [
        structure(report),
        history(report),
        Row {
            name: "signatures",
            outcome: report.signatures.found.outcome(),
            detail: signatures::detail(report.signatures),
            problems: None,
            below: signatures::below(report.signatures, report.layout),
            facts: signatures::facts(report.signatures),
        },
        content(report),
    ];
    let mut lines: Vec<Safe> = rows
        .iter()
        .map(|row| {
            let word = word(row.outcome);
            Safe::escape(&format!("{:<10}  {word:<11}  {}", row.name, row.detail))
        })
        .collect();
    lines.extend(rows.iter().flat_map(problems));
    let is_wrong = rows.iter().any(|row| row.outcome == Outcome::Fail);
    // What is wrong is an answer, and it counts before what could not be found out.
    let problem = report.problem.clone().filter(|_| !is_wrong);
    Answer {
        lines,
        json: rows.into_iter().map(json).collect(),
        page: None,
        warning: None,
        notes: Vec::new(),
        git: Vec::new(),
        status: match problem {
            _ if is_wrong => Status::No,
            Some(_) => Status::Failed,
            None => Status::Done,
        },
        problem,
    }
}

fn word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Pass => "pass",
        Outcome::Fail => "fail",
        Outcome::NotChecked(_) => "not checked",
    }
}

fn structure<'r>(report: &Report<'r>) -> Row<'r> {
    let structure = report.structure;
    let records = things(structure.records(), "record");
    let records = covered(report.since, structure.records(), records);
    let detail = match (structure.without(), structure.newer()) {
        (Some(reason), _) => reason.to_string(),
        (None, 0) => records,
        (None, newer) => format!("{records}, {} of a newer format", digits(newer)),
    };
    let mut facts = vec![
        ("records", integer(structure.records())),
        ("newerFormat", integer(structure.newer())),
    ];
    if structure.without().is_none() {
        facts.extend(coverage(report.since));
    }
    Row {
        name: "structure",
        outcome: structure.outcome(),
        detail,
        below: Vec::new(),
        problems: Some(structure.problems()),
        facts,
    }
}

fn history<'r>(report: &Report<'r>) -> Row<'r> {
    let history = report.history;
    let outcome = history.outcome();
    let commits = things(history.commits(), "commit");
    let commits = covered(report.since, history.commits(), commits);
    let mut detail = match outcome {
        Outcome::NotChecked(reason) => reason.to_string(),
        Outcome::Pass | Outcome::Fail => format!("local ledger, {commits}"),
    };
    if !report.is_noted {
        detail
            .push_str("; how far that went could not be noted, so the next run looks at it again");
    }
    let mut facts = vec![
        ("ledger", Json::String("local".to_string())),
        ("commits", integer(history.commits())),
    ];
    if !matches!(outcome, Outcome::NotChecked(_)) {
        facts.extend(coverage(report.since));
    }
    Row {
        name: "history",
        outcome,
        detail,
        below: Vec::new(),
        problems: Some(history.problems()),
        facts,
    }
}

/// The things that were looked at, in the words that say how many those are of all there are.
fn covered(since: &Since, count: u64, things: String) -> String {
    match since {
        Since::Last(_) if count == 0 => Reason::NothingNew.to_string(),
        Since::Last(_) => format!("{things} since the last check"),
        Since::Start(why) => format!("{}: {things}", all(*why)),
    }
}

fn all(why: Why) -> String {
    format!("all of it ({})", reason(why))
}

/// The same for the JSON.
fn coverage(since: &Since) -> [(&'static str, Json); 2] {
    let text = |text: &str| Json::String(text.to_string());
    match since {
        Since::Last(last) => [
            ("covered", text("since the last check")),
            ("since", text(last.as_str())),
        ],
        Since::Start(why) => [
            ("covered", text("all of it")),
            ("because", text(reason(*why))),
        ],
    }
}

/// Why everything was looked at.
fn reason(why: Why) -> &'static str {
    match why {
        Why::Asked => "--full asks for it",
        Why::First => "no earlier good check is noted",
        Why::Damaged => "the note about the last check cannot be read",
        Why::Newer => "a newer gitregister wrote the note about the last check",
        Why::Absent => "the store lacks the commit of the last check",
        Why::Elsewhere => "the commit of the last check is not one of this ledger",
        Why::Unreadable => "the ledger of the last check cannot be read",
    }
}

fn content<'r>(report: &Report<'r>) -> Row<'r> {
    let content = report.content;
    let outcome = content.outcome();
    let away = content.without_transcript();
    let is_there = report.structure.without().is_none();
    let mut parts = Vec::new();
    let count = content.transcripts();
    if count > 0 {
        let transcripts = things(count, "transcript");
        parts.push(match is_there {
            true => covered(report.since, count, transcripts),
            false => transcripts,
        });
    }
    match (outcome, report.since) {
        (Outcome::NotChecked(Reason::NoTranscript), Since::Last(_)) => {
            parts.push("no new transcript since the last check".to_string());
        }
        (Outcome::NotChecked(Reason::NoTranscript), Since::Start(why)) => {
            parts.push(format!("{}: no transcript", all(*why)));
        }
        (Outcome::NotChecked(reason), _) => parts.push(reason.to_string()),
        (Outcome::Pass | Outcome::Fail, _) => {}
    }
    if away > 0 {
        let have = if away == 1 { "has" } else { "have" };
        parts.push(format!(
            "{} {have} no transcript here",
            things(away, "session")
        ));
    }
    if content.newer() > 0 {
        let sessions = things(content.newer(), "session");
        parts.push(format!("{sessions} written by a newer gitregister"));
    }
    if parts.is_empty() {
        parts.push("no transcript could be looked at".to_string());
    }
    let mut facts = vec![
        ("transcripts", integer(content.transcripts())),
        ("sessionsWithoutTranscript", integer(away)),
        ("newerFormat", integer(content.newer())),
    ];
    if is_there {
        facts.extend(coverage(report.since));
    }
    Row {
        name: "content",
        outcome,
        detail: parts.join("; "),
        below: Vec::new(),
        problems: Some(content.problems()),
        facts,
    }
}

/// The problems of a result: a line that says of which, and a line for each.
fn problems(row: &Row<'_>) -> Vec<Safe> {
    let Some(problems) = row.problems.filter(|problems| problems.count() > 0) else {
        return row.below.iter().map(|line| Safe::escape(line)).collect();
    };
    let count = problems.count();
    let least = if problems.is_hopeless() {
        "at least "
    } else {
        ""
    };
    let mut lines = vec![format!("{}: {least}{}", row.name, things(count, "problem"))];
    let shown = problems.first().iter().take(SHOWN);
    lines.extend(shown.map(|problem| format!("  {}", line(problem))));
    let more = count.saturating_sub(SHOWN as u64);
    if more > 0 {
        lines.push(format!("  and {} more", digits(more)));
    }
    lines.iter().map(|line| Safe::escape(line)).collect()
}

fn line(problem: &Problem) -> String {
    let mut line = problem.name.clone();
    if let Some(commit) = &problem.commit {
        line.push_str(&format!(" (commit {})", commit.as_str()));
    }
    if let Some(file) = &problem.file {
        line.push_str(&format!(" {file}"));
    }
    format!("{line}: {}", problem.fault)
}

fn json(row: Row<'_>) -> (String, Json) {
    let text = |text: &str| Json::String(text.to_string());
    let mut members = vec![("result", text(word(row.outcome)))];
    if let Outcome::NotChecked(reason) = row.outcome {
        members.push(("reason", text(&reason.to_string())));
    }
    members.extend(row.facts);
    if let Some(problems) = row.problems {
        let kept = problems.first().iter().map(problem).collect();
        members.push(("problemCount", integer(problems.count())));
        members.push(("problems", Json::Array(kept)));
    }
    (row.name.to_string(), json_object(members))
}

fn problem(problem: &Problem) -> Json {
    let text = |text: &str| Json::String(text.to_string());
    let commit = problem.commit.as_ref();
    let mut members = vec![("name", text(&problem.name))];
    members.extend(commit.map(|commit| ("commit", text(commit.as_str()))));
    members.extend(problem.file.as_ref().map(|file| ("file", text(file))));
    members.push(("problem", text(&problem.fault.to_string())));
    json_object(members)
}

fn json_object(members: Vec<(&str, Json)>) -> Json {
    let members = members.into_iter();
    Json::Object(
        members
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
    )
}
