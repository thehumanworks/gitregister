//! Where an agent keeps its own files.

use crate::Format;

/// The own directory of the agent that writes `format`: its settings, its transcripts, and what it notes for itself, such
/// as plans, memory and task lists. `variable` gives a variable of the environment.
///
/// None for a format that no single agent writes, for Antigravity, whose own directory no rule names yet, and when the
/// variables do not lead to an absolute path. A variable that is empty counts as one that is not there.
pub fn own_directory(format: Format, variable: impl Fn(&str) -> Option<String>) -> Option<String> {
    let (moved, usual) = match format {
        Format::ClaudeCodeJsonl => ("CLAUDE_CONFIG_DIR", ".claude"),
        Format::CodexJsonl => ("CODEX_HOME", ".codex"),
        Format::PiJsonl => ("PI_CODING_AGENT_DIR", ".pi/agent"),
        Format::GenericJsonl | Format::AntigravityJsonl => return None,
    };
    let variable = |name: &str| variable(name).filter(|value| !value.is_empty());
    let directory = match variable(moved) {
        Some(directory) if format == Format::PiJsonl => pi_path(directory, variable)?,
        Some(directory) => directory,
        None => below_home(variable("HOME")?, usual),
    };
    directory.starts_with('/').then_some(directory)
}

/// Pi expands a leading tilde in tool arguments and directory settings.
pub fn pi_path(path: String, variable: impl Fn(&str) -> Option<String>) -> Option<String> {
    match path.strip_prefix("~/") {
        Some(name) => Some(below_home(variable("HOME")?, name)),
        None if path == "~" => variable("HOME"),
        None => Some(path),
    }
}

/// Pi can keep session files directly in a separate directory, outside the agent home.
pub fn pi_session_directory(variable: impl Fn(&str) -> Option<String>) -> Option<String> {
    let variable = |name: &str| variable(name).filter(|value| !value.is_empty());
    let path = pi_path(variable("PI_CODING_AGENT_SESSION_DIR")?, variable)?;
    path.starts_with('/').then_some(path)
}

fn below_home(home: String, name: &str) -> String {
    [home.trim_end_matches('/'), "/", name].concat()
}

/// Every own directory that the agent can have had here: the one of its variable and the usual one, because a session can
/// have been started with the variable and another one without it. None for a format that no single agent writes.
pub fn own_directories(format: Format, variable: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let moved = own_directory(format, &variable);
    let usual = own_directory(format, |name| variable(name).filter(|_| name == "HOME"));
    let mut directories: Vec<String> = moved.into_iter().chain(usual).collect();
    directories.dedup();
    directories
}

/// The directories in the own directory of the agent that hold transcripts and nothing else (ARCHITECTURE section 7.2).
/// Codex moves the file of a thread that a person archives from the first one to the second. None for Antigravity: nothing in
/// a file of its says where the session worked, so none is looked for (DECISIONS D60).
pub fn transcript_folders(format: Format) -> &'static [&'static str] {
    match format {
        Format::ClaudeCodeJsonl => &["projects"],
        Format::CodexJsonl => &["sessions", "archived_sessions"],
        Format::PiJsonl => &["sessions"],
        Format::GenericJsonl | Format::AntigravityJsonl => &[],
    }
}
