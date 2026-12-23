//! What `show` prints of what was found.

use register_core::json::Json;
use register_core::ledger::LogicalLink;
use register_core::query::LinkedSession;
use register_render::terminal::{Colour, Safe};

use super::{Found, Read, Said};
use crate::named::short;
use crate::output::{integer, object};
use crate::view::{
    NEWER_RECORDS, Shown, State, UNKNOWN_CLASSES, agent, commit_json, commit_line, present,
    reasons, steps_in_time, text, time,
};
use crate::words::{digits, minute, things};

/// The two colours of this output, or none.
struct Ink(bool);

impl Ink {
    fn yellow(&self, text: &str) -> Safe {
        let text = Safe::escape(text);
        match self.0 {
            true => text.painted(Colour::Yellow),
            false => text,
        }
    }
}

pub fn lines(found: &Found, has_colour: bool, program: &str) -> Vec<Safe> {
    let ink = Ink(has_colour);
    let mut lines = Vec::new();
    for (commit, Said { answer, withdrawn }) in &found.commits {
        if !lines.is_empty() {
            lines.push(Safe::default());
        }
        let line = commit_line(commit);
        let (id, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let mut heading = ink.yellow(id);
        heading.push(&Safe::escape(&format!(" {rest}")));
        lines.push(heading);
        for session in &answer.sessions {
            if let Some(read) = found.sessions.get(&session.facts.key) {
                let shown = shown(session, read, answer.newer_format);
                lines.extend(about(
                    session,
                    read,
                    &shown,
                    found.with_withdrawn,
                    &ink,
                    program,
                ));
            }
        }
        if answer.sessions.is_empty() {
            let more = match withdrawn {
                0 => String::new(),
                1 => format!(": 1 was withdrawn, and '{program} show --all' shows it"),
                more => format!(
                    ": {} were withdrawn, and '{program} show --all' shows them",
                    digits(*more as u64)
                ),
            };
            lines.push(Safe::escape(&format!("  no sessions linked{more}")));
        }
        if answer.newer_format {
            lines.push(Safe::escape(&format!("  {NEWER_RECORDS}")));
        }
    }
    let mut last = Vec::new();
    if found.is_cut {
        last.push("This clone is shallow: a range has only those of its commits that are here.");
    }
    if found.has_unknown_classes {
        last.push(UNKNOWN_CLASSES);
    }
    if !last.is_empty() && !lines.is_empty() {
        lines.push(Safe::default());
    }
    lines.extend(last.into_iter().map(Safe::escape));
    lines
}

fn shown<'a>(session: &'a LinkedSession, read: &'a Read, is_touched: bool) -> Shown<'a> {
    Shown {
        facts: &session.facts,
        content: &read.content,
        is_touched,
    }
}

/// The block of one session.
fn about(
    session: &LinkedSession,
    read: &Read,
    shown: &Shown<'_>,
    with_withdrawn: bool,
    ink: &Ink,
    program: &str,
) -> Vec<Safe> {
    let mut first = format!("  {}", session.facts.key.as_str());
    if let Some(body) = shown.body() {
        let (ended, steps) = (minute(body.ended()), steps_in_time(body));
        first.push_str(&format!("  {}  {ended}  {steps}", agent(body)));
    }
    let mut lines = vec![Safe::escape(&first)];
    let labelled = |label: &str, text: &Safe| {
        let mut line = Safe::escape(&format!("    {label:12}"));
        line.push(text);
        line
    };
    for one in session.withdrawals.iter().filter(|one| !one.answered) {
        let words = format!("withdrawn at {}", minute(one.at));
        lines.push(labelled("link", &ink.yellow(&words)));
    }
    for link in &session.links {
        let kind = link.kind().as_str();
        for (number, reason) in reasons(link).iter().enumerate() {
            let (label, kind) = if number == 0 {
                ("link", kind)
            } else {
                ("", "")
            };
            lines.push(labelled(
                label,
                &Safe::escape(&format!("{kind:9}  {reason}")),
            ));
        }
    }
    let answered = session.withdrawals.iter().filter(|one| one.answered);
    for one in answered.filter(|_| with_withdrawn) {
        let at = minute(one.at);
        let words = format!("at {at}, and linked again by hand afterwards");
        lines.push(labelled("withdrawn", &Safe::escape(&words)));
    }
    let state = shown.state_line(program);
    let state = match shown.state() {
        State::Here => Safe::escape(&state),
        _ => ink.yellow(&state),
    };
    lines.push(labelled("transcript", &state));
    if let Some(current) = shown.current().filter(|current| current.diverged()) {
        let others: Vec<&str> = current.others.iter().map(|id| short(id.as_str())).collect();
        let all = digits(others.len() as u64 + 1);
        lines.push(labelled(
            "diverged",
            &ink.yellow(&format!("{all} current captures")),
        ));
        let which = format!(
            "this is {}; '{program} transcript {} --snapshot <id>' also prints {}",
            short(current.shown.as_str()),
            session.facts.key.as_str(),
            others.join(", ")
        );
        lines.push(labelled("", &Safe::escape(&which)));
    }
    if let Some(title) = shown.title().filter(|_| !read.is_title_of_prompt) {
        lines.push(labelled("title", &Safe::escape(title)));
    }
    if let Some(prompt) = &read.prompt {
        for (number, line) in prompt.text.lines().enumerate() {
            let label = if number == 0 { "prompt" } else { "" };
            lines.push(labelled(label, &Safe::escape(line)));
        }
        if prompt.left_out > 0 {
            let left_out = things(prompt.left_out as u64, "byte");
            lines.push(labelled(
                "",
                &Safe::escape(&format!("({left_out} left out)")),
            ));
        }
    }
    if session.facts.newer_format {
        lines.push(Safe::escape(&format!("    {NEWER_RECORDS}")));
    }
    lines
}

pub fn json(found: &Found) -> Vec<(String, Json)> {
    let mut answers = found.commits.iter().map(|(_, said)| &said.answer);
    let may_be_incomplete = found.has_unknown_classes
        || answers.any(|answer| {
            let mut sessions = answer.sessions.iter();
            answer.newer_format || sessions.any(|one| one.facts.newer_format)
        });
    let commits = found.commits.iter().map(|(commit, Said { answer, .. })| {
        let sessions = answer.sessions.iter().filter_map(|session| {
            let read = found.sessions.get(&session.facts.key)?;
            let shown = shown(session, read, answer.newer_format);
            Some(session_json(session, read, &shown))
        });
        let mut members = commit_json(commit);
        members.push(("sessions".to_string(), Json::Array(sessions.collect())));
        let newer = Json::Bool(answer.newer_format);
        members.push(("mayBeIncomplete".to_string(), newer));
        Json::Object(members)
    });
    present([
        ("commits", Some(Json::Array(commits.collect()))),
        ("rangeIsCut", Some(Json::Bool(found.is_cut))),
        ("mayBeIncomplete", Some(Json::Bool(may_be_incomplete))),
    ])
}

fn session_json(session: &LinkedSession, read: &Read, shown: &Shown<'_>) -> Json {
    let mut members = shown.json();
    let links = session.links.iter().map(link_json).collect();
    let withdrawals = session
        .withdrawals
        .iter()
        .map(|one| object([("at", time(one.at)), ("answered", Json::Bool(one.answered))]));
    let prompt = read.prompt.as_ref().map(|prompt| {
        Json::Object(present([
            ("text", Some(text(&prompt.text))),
            ("bytesLeftOut", Some(integer(prompt.left_out as u64))),
        ]))
    });
    members.extend(present([
        ("links", Some(Json::Array(links))),
        ("withdrawn", Some(Json::Bool(session.withdrawn.is_some()))),
        ("withdrawnAt", session.withdrawn.map(time)),
        ("withdrawals", Some(Json::Array(withdrawals.collect()))),
        ("firstPrompt", prompt),
    ]));
    Json::Object(members)
}

fn link_json(link: &LogicalLink) -> Json {
    let evidence = link.evidence().iter().map(|one| text(&one.tag()));
    Json::Object(present([
        ("kind", Some(text(link.kind().as_str()))),
        ("evidence", Some(Json::Array(evidence.collect()))),
        ("origin", link.origin().map(|origin| text(origin.as_str()))),
        ("at", Some(time(link.at()))),
        ("observations", Some(integer(link.records() as u64))),
    ]))
}
