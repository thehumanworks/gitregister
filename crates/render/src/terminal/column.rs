//! The sessions of a commit in a column of `log`.

use super::Safe;

/// How many characters the column has. Two sessions of the agents that are known by name fit, and the subject still has most
/// of a line of 80.
const WIDTH: usize = 22;

/// What stands for the end of the kinds when they do not fit.
const CUT: char = '…';

/// What the column says of a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sessions<'a> {
    /// How many sessions are linked to it.
    pub linked: usize,
    /// The kinds of their agents, each once. None when no session is linked.
    pub kinds: &'a [&'a str],
    /// How many sessions its message names and no link records.
    pub named: usize,
    /// Whether there can be more than these.
    pub may_be_incomplete: bool,
}

/// The column: `2 claude-code, codex`, `1 codex ~2` with two sessions that are only named, `-` for none, and `?` at the end
/// when there can be more. The numbers and the marks are always whole, so only numbers of many digits make it wider.
pub fn sessions_column(sessions: &Sessions<'_>) -> Safe {
    let mut start = String::new();
    if sessions.linked > 0 {
        start = sessions.linked.to_string();
    } else if sessions.named == 0 && !sessions.may_be_incomplete {
        start.push('-');
    }
    let mut marks = Vec::new();
    if sessions.named > 0 {
        marks.push(format!("~{}", sessions.named));
    }
    if sessions.may_be_incomplete {
        marks.push("?".to_string());
    }
    let marks = marks.join(" ");
    // The marks have one space before them when something else does.
    let taken = start.len().saturating_add(marks.len());
    let gap = usize::from(!start.is_empty() && !marks.is_empty());
    let room = WIDTH.saturating_sub(taken.saturating_add(gap));
    start.push_str(&fitting(&sessions.kinds.join(", "), room));
    if gap > 0 {
        start.push(' ');
    }
    start.push_str(&marks);
    Safe::escape(&format!("{start:WIDTH$}"))
}

/// A space and the kinds, or as much of them as there is room for.
fn fitting(kinds: &str, room: usize) -> String {
    let room = room.saturating_sub(1);
    if kinds.is_empty() || room < 2 {
        return String::new();
    }
    if kinds.chars().count() <= room {
        return format!(" {kinds}");
    }
    let start: String = kinds.chars().take(room.saturating_sub(1)).collect();
    format!(" {start}{CUT}")
}
