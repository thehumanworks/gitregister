//! `show`: the sessions of commits, with the evidence for each link (REQ-QUERY-001).

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::json::Json;
use register_core::ledger::{Ledger, LogicalLink};
use register_core::query::{CommitAnswer, LinkedSession, SessionFacts, commit_sessions};
use register_core::record::derive_title;
use register_host::{Host, Layout, StoreError};
use register_render::terminal::{Colour, Safe};

use crate::advice;
use crate::code::{Code, Commit};
use crate::content::{Content, contents, first_prompts, has_moved, sessions_of};
use crate::machine::Machine;
use crate::named::short;
use crate::output::{Answer, integer};
use crate::place::{enter_store, open};
use crate::view::{
    NEWER_RECORDS, Shown, State, UNKNOWN_CLASSES, agent, commit_json, commit_line, present,
    reasons, steps_in_time, text, time,
};
use crate::words::{digits, minute, things};

/// The most commits of one range.
const MAX_COMMITS: usize = 1_000;

/// How often the store is read again when somebody wrote meanwhile.
const MAX_RESTARTS: usize = 3;

/// The most of a prompt that is shown.
const PROMPT_LINES: usize = 3;
const PROMPT_BYTES: usize = 240;

/// The arguments.
pub struct Asked<'a> {
    /// The commits and ranges.
    pub names: Vec<&'a str>,
    /// Whether withdrawn links are shown too.
    pub with_withdrawn: bool,
    pub has_colour: bool,
}

/// What the store holds of a session, and how it began.
struct Read {
    content: Content,
    prompt: Option<Start>,
    /// Whether the title is the first prompt once more.
    is_title_of_prompt: bool,
}

/// The start of a prompt.
struct Start {
    text: String,
    left_out: usize,
}

/// Everything that `show` says.
struct Found {
    commits: Vec<(Commit, CommitAnswer)>,
    sessions: BTreeMap<SessionKey, Read>,
    has_unknown_classes: bool,
    /// Whether a range was asked for in a clone that may lack a part of it.
    is_cut: bool,
}

/// The answer of `gitregister show`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    match find(machine, asked, program) {
        Ok(found) => Answer {
            json: json(&found),
            ..Answer::done(lines(&found, asked.has_colour, program))
        },
        Err(problem) => Answer::failed(problem),
    }
}

fn find(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Result<Found, String> {
    let layout = enter_store(machine, program)?;
    let mut code = Code::new(machine, &layout, program)?;
    let commits = code.all(&asked.names, MAX_COMMITS)?;
    let has_range = asked.names.iter().any(|name| name.contains(".."));
    let is_cut = has_range && code.is_shallow()?;
    let ids: Vec<CommitId> = commits.iter().map(|commit| commit.id.clone()).collect();
    let read = read(machine, &layout, &ids, asked.with_withdrawn);
    let (answers, sessions, has_unknown_classes) =
        read.map_err(|error| advice::of_store(&error, program))?;
    Ok(Found {
        commits: commits.into_iter().zip(answers).collect(),
        sessions,
        has_unknown_classes,
        is_cut,
    })
}

type Answers = (Vec<CommitAnswer>, BTreeMap<SessionKey, Read>, bool);

/// What the ledger says of each commit, and what the store holds of their sessions.
fn read(
    machine: &mut impl Host,
    layout: &Layout,
    commits: &[CommitId],
    with_withdrawn: bool,
) -> Result<Answers, StoreError> {
    let answer = |ledger: &Ledger| -> Vec<CommitAnswer> {
        let commits = commits.iter();
        commits
            .map(|commit| commit_sessions(ledger, commit, with_withdrawn))
            .collect()
    };
    let mut restarts = 0;
    loop {
        let Some(head) = open(machine, layout).ledger_head()? else {
            return Ok((answer(&Ledger::new()), BTreeMap::new(), false));
        };
        let ids: Vec<SessionId> = sessions_of(machine, &head, commits)?.into_iter().collect();
        let part = open(machine, layout).read_ledger_part(&head, commits, &ids)?;
        let answers = answer(&part.ledger);
        let facts = answers.iter().flat_map(|answer| &answer.sessions);
        let facts: BTreeMap<&SessionKey, &SessionFacts> =
            facts.map(|one| (&one.facts.key, &one.facts)).collect();
        let facts: Vec<&SessionFacts> = facts.into_values().collect();
        let found = contents(machine, layout, &facts)?;
        if restarts < MAX_RESTARTS && has_moved(machine, layout, &head, &found)? {
            restarts += 1;
            continue;
        }
        let held = found.iter().filter_map(|content| match content {
            Content::Here(held) => Some(&**held),
            _ => None,
        });
        let prompts = first_prompts(machine, &held.collect::<Vec<_>>())?;
        let mut prompts = prompts.into_iter();
        let mut sessions = BTreeMap::new();
        for (facts, content) in facts.into_iter().zip(found) {
            let (prompt, title) = match &content {
                Content::Here(held) => (prompts.next().flatten(), held.manifest.title()),
                _ => (None, None),
            };
            let read = Read {
                is_title_of_prompt: prompt.as_deref().and_then(derive_title).as_deref() == title,
                prompt: prompt.as_deref().map(start_of),
                content,
            };
            sessions.insert(facts.key.clone(), read);
        }
        return Ok((answers, sessions, part.has_unknown_classes));
    }
}

/// The start of a prompt that is not longer than what is shown of one.
fn start_of(prompt: &str) -> Start {
    let prompt = prompt.trim();
    let mut lines = 0;
    let mut end = prompt.len();
    for (at, c) in prompt.char_indices() {
        lines += usize::from(c == '\n');
        if lines == PROMPT_LINES || at + c.len_utf8() > PROMPT_BYTES {
            end = at;
            break;
        }
    }
    let text = prompt.get(..end).unwrap_or_default().trim_end();
    Start {
        text: text.to_string(),
        left_out: prompt.len() - text.len(),
    }
}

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

fn lines(found: &Found, has_colour: bool, program: &str) -> Vec<Safe> {
    let ink = Ink(has_colour);
    let mut lines = Vec::new();
    for (commit, answer) in &found.commits {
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
                lines.extend(about(session, read, &ink, program));
            }
        }
        if answer.sessions.is_empty() {
            lines.push(Safe::escape("  no sessions linked"));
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

/// The block of one session.
fn about(session: &LinkedSession, read: &Read, ink: &Ink, program: &str) -> Vec<Safe> {
    let shown = Shown {
        facts: &session.facts,
        content: &read.content,
    };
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
    if let Some(at) = session.withdrawn {
        lines.push(labelled(
            "link",
            &ink.yellow(&format!("withdrawn at {}", minute(at))),
        ));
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

fn json(found: &Found) -> Vec<(String, Json)> {
    let commits = found.commits.iter().map(|(commit, answer)| {
        let sessions = answer.sessions.iter().filter_map(|session| {
            let read = found.sessions.get(&session.facts.key)?;
            Some(session_json(session, read))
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
        (
            "mayBeIncomplete",
            Some(Json::Bool(found.has_unknown_classes)),
        ),
    ])
}

fn session_json(session: &LinkedSession, read: &Read) -> Json {
    let shown = Shown {
        facts: &session.facts,
        content: &read.content,
    };
    let mut members = shown.json();
    let links = session.links.iter().map(link_json).collect();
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

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-QUERY-001: at most 3 lines and 240 bytes, never a part of a character, and what is missing is said.
    #[test]
    fn the_start_of_a_prompt() {
        let bytes = |count| "x".repeat(count);
        let cases = [
            (String::new(), String::new(), 0),
            (" \n ".to_string(), String::new(), 0),
            ("a\nb\nc".to_string(), "a\nb\nc".to_string(), 0),
            ("a\nb\nc\n".to_string(), "a\nb\nc".to_string(), 0),
            ("a\nb\nc\nd".to_string(), "a\nb\nc".to_string(), 2),
            (bytes(240), bytes(240), 0),
            (bytes(241), bytes(240), 1),
            (bytes(239) + "é", bytes(239), 2),
            (bytes(238) + "é", bytes(238) + "é", 0),
        ];
        for (prompt, text, left_out) in cases {
            let start = start_of(&prompt);
            assert_eq!((start.text, start.left_out), (text, left_out), "{prompt:?}");
        }
    }
}
