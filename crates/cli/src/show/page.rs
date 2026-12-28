//! What `show` prints of what was found.

use register_core::json::Json;
use register_core::ledger::LogicalLink;
use register_core::query::LinkedSession;
use register_render::shown::{NAMES_MORE, ONLY_NAMED};
use register_render::terminal::{Colour, Safe};

use super::{Answers, Found, Read, Sessions};
use crate::code::Commit;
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
    for (told, sessions) in found.commits.iter().zip(&found.answers.commits) {
        let (commit, answer) = (&told.commit, &sessions.answer);
        if !lines.is_empty() {
            lines.push(Safe::default());
        }
        let line = commit_line(commit);
        let (id, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let mut heading = ink.yellow(id);
        heading.push(&Safe::escape(&format!(" {rest}")));
        lines.push(heading);
        for session in &answer.sessions {
            if let Some(read) = found.answers.sessions.get(&session.facts.key) {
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
            let more = match sessions.withdrawn {
                0 => String::new(),
                1 => format!(": 1 was withdrawn, and '{program} show --all' shows it"),
                more => format!(
                    ": {} were withdrawn, and '{program} show --all' shows them",
                    digits(more as u64)
                ),
            };
            lines.push(Safe::escape(&format!("  no sessions linked{more}")));
        }
        lines.extend(beside_links(commit, sessions, program));
        if answer.newer_format {
            lines.push(Safe::escape(&format!("  {NEWER_RECORDS}")));
        }
    }
    let mut last = Vec::from_iter(found.cut);
    if found.answers.has_unknown_classes {
        last.push(UNKNOWN_CLASSES);
    }
    if !last.is_empty() && !lines.is_empty() {
        lines.push(Safe::default());
    }
    lines.extend(last.into_iter().map(Safe::escape));
    lines
}

/// The sessions that only the message names, and which command records them or looks for others.
fn beside_links(commit: &Commit, sessions: &Sessions, program: &str) -> Vec<Safe> {
    // The whole ID: a branch can have its first digits for a name.
    let id = commit.id.as_str();
    let named = sessions.named.iter().map(|one| one.key.as_str());
    let mut lines: Vec<String> = named.map(|key| format!("  {key}  {ONLY_NAMED}")).collect();
    match lines.len() {
        0 => {}
        1 => lines.push(format!("    '{program} resolve {id} --write' records it")),
        _ => lines.push(format!("    '{program} resolve {id} --write' records them")),
    }
    if sessions.names_more {
        lines.push(format!("  {NAMES_MORE}"));
    }
    if commit.known.is_here() && lines.is_empty() && sessions.answer.sessions.is_empty() {
        lines.push(format!(
            "  '{program} resolve {id}' looks for commits with an equal patch"
        ));
    }
    lines.iter().map(|line| Safe::escape(line)).collect()
}

fn shown<'a>(session: &'a LinkedSession, read: &'a Read, is_touched: bool) -> Shown<'a> {
    Shown {
        facts: &session.facts,
        content: &read.content,
        is_touched,
        // The entries of the commits asked about are read, and not of every session.
        started: None,
    }
}

/// The block of one session.
fn about(
    session: &LinkedSession,
    read: &Read,
    shown: &Shown<'_>,
    with_all: bool,
    ink: &Ink,
    program: &str,
) -> Vec<Safe> {
    let mut first = format!("  {}", session.facts.key.as_str());
    if let Some(body) = shown.body() {
        let (ended, steps) = (minute(body.ended()), steps_in_time(body));
        first.push_str(&format!("  {}  {ended}  {steps}", agent(body)));
    }
    if let Some(family) = shown.family() {
        first.push_str(&format!("  {family}"));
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
    // They are sorted by kind, the strongest first, and it is the first that says what the session is to the commit. A commit
    // that was decided twice has two (DECISIONS D100).
    let shown_links = match with_all {
        true => session.links.len(),
        false => 1,
    };
    for link in session.links.iter().take(shown_links) {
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
    let left_out = match session.links.len().saturating_sub(shown_links) {
        0 => None,
        1 => Some(format!("1 more link: '{program} show --all' shows it")),
        more => Some(format!(
            "{} more links: '{program} show --all' shows them",
            digits(more as u64)
        )),
    };
    // Under the reasons, whose place is after the kind.
    lines.extend(left_out.map(|words| labelled("", &Safe::escape(&format!("{:9}  {words}", "")))));
    let answered = session.withdrawals.iter().filter(|one| one.answered);
    for one in answered.filter(|_| with_all) {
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
            let left_out = things(prompt.left_out, "byte");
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
    let commits = found.commits.iter().zip(&found.answers.commits);
    let commits =
        commits.map(|(told, sessions)| commit_document(&told.commit, sessions, &found.answers));
    present([
        ("commits", Some(Json::Array(commits.collect()))),
        ("rangeIsCut", Some(Json::Bool(found.cut.is_some()))),
        (
            "mayBeIncomplete",
            Some(Json::Bool(found.answers.may_be_incomplete())),
        ),
    ])
}

impl Answers {
    /// Whether something about one of the commits cannot be read.
    fn may_be_incomplete(&self) -> bool {
        self.has_unknown_classes || self.commits.iter().any(Sessions::may_miss_something)
    }
}

/// A commit with its sessions, which are among those of `answers`.
pub fn commit_document(commit: &Commit, sessions: &Sessions, answers: &Answers) -> Json {
    let answer = &sessions.answer;
    let linked = answer.sessions.iter().filter_map(|session| {
        let read = answers.sessions.get(&session.facts.key)?;
        let shown = shown(session, read, answer.newer_format);
        Some(session_json(session, read, &shown))
    });
    let named = sessions.named.iter().map(|one| {
        object([
            ("key", text(one.key.as_str())),
            ("id", text(one.key.id().as_str())),
            ("hasEntry", Json::Bool(one.has_entry)),
        ])
    });
    let mut members = commit_json(commit);
    members.extend(present([
        ("sessions", Some(Json::Array(linked.collect()))),
        ("named", Some(Json::Array(named.collect()))),
        (
            "mayBeIncomplete",
            Some(Json::Bool(sessions.may_be_incomplete())),
        ),
    ]));
    Json::Object(members)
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
            ("bytesLeftOut", Some(integer(prompt.left_out))),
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
