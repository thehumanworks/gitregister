//! Where the transcripts of the sessions lie that a session started (ARCHITECTURE section 5.3).
//!
//! - Claude Code: below the directory named after the session, beside the session's file: `subagents/agent-*.jsonl` and
//!   `subagents/workflows/<name>/agent-*.jsonl`. The sub-agents of a sub-agent lie beside its file in the same way.
//! - Codex: a rollout file like any other, in the directory of the day on which the thread began. Its first line names
//!   the session that started it, and nothing in its name does.
//! - Antigravity: none are known (FORMATS section 5.5).

use register_core::ids::SessionKey;

use crate::codex::{DAY, names_of_day};
use crate::{Candidate, Format, Moment, Name};

/// The most days whose directories are looked in, from that of the session's own file on.
const MAX_DAYS: usize = 1000;

/// The places of the sessions that the session with the file `transcript` can have started. Of `today` only the day counts,
/// in UTC. What is in a file decides whether the session started it.
pub fn sub_sessions(format: Format, transcript: &str, today: Moment) -> Vec<Candidate> {
    match format {
        Format::ClaudeCodeJsonl => beside(transcript),
        Format::CodexJsonl => since(transcript, today),
        // A Pi fork can copy history from another session. It is not a sub-agent.
        Format::GenericJsonl | Format::AntigravityJsonl | Format::PiJsonl => Vec::new(),
    }
}

/// The session that the file `name` in a place of a sub-session of `session` should hold, where the name says it.
pub fn sub_session(format: Format, session: &SessionKey, name: &str) -> Option<SessionKey> {
    if format != Format::ClaudeCodeJsonl {
        return None;
    }
    let agent = name.strip_prefix("agent-")?.strip_suffix(".jsonl")?;
    SessionKey::new(&[session.as_str(), ".", agent].concat())
}

fn beside(transcript: &str) -> Vec<Candidate> {
    let Some(directory) = transcript.strip_suffix(".jsonl") else {
        return Vec::new();
    };
    let exact = |name: &str| Name::Exact(name.to_string());
    let candidate = |names: &[Name]| Candidate {
        directory: directory.to_string(),
        names: [names, &[pattern("agent-", ".jsonl")]].concat(),
    };
    let workflow = [exact("subagents"), exact("workflows"), pattern("", "")];
    vec![candidate(&workflow[..1]), candidate(&workflow)]
}

fn since(transcript: &str, today: Moment) -> Vec<Candidate> {
    let Some((own, _)) = transcript.rsplit_once('/') else {
        return Vec::new();
    };
    let file = pattern("rollout-", ".jsonl");
    let Some((sessions, first)) = day_of(own) else {
        // Somebody has moved the file. Those that it started can have been moved with it.
        return vec![Candidate {
            directory: own.to_string(),
            names: vec![file],
        }];
    };
    // The program takes the day of the machine's time zone, which can be one ahead.
    let today = today.seconds() / DAY;
    let last = today.saturating_add(1).max(first);
    let days = (first..=last).take(MAX_DAYS).filter_map(names_of_day);
    let candidate = |day: [Name; 3]| Candidate {
        directory: sessions.to_string(),
        names: day.into_iter().chain([file.clone()]).collect(),
    };
    days.map(candidate).collect()
}

/// The directory that has the years, and the day since 1970, of a path that ends with `<year>/<month>/<day>`.
fn day_of(directory: &str) -> Option<(&str, u64)> {
    let (rest, day) = directory.rsplit_once('/')?;
    let (rest, month) = rest.rsplit_once('/')?;
    let (sessions, year) = rest.rsplit_once('/')?;
    let date = Moment::parse(&[year, "-", month, "-", day, "T00:00:00Z"].concat())?;
    Some((sessions, date.seconds() / DAY))
}

fn pattern(prefix: &str, suffix: &str) -> Name {
    Name::Pattern {
        prefix: prefix.to_string(),
        suffix: suffix.to_string(),
    }
}
