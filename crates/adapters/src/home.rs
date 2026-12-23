//! Where an agent keeps its own files.

use crate::Format;

/// The own directory of the agent that writes `format`: its settings, its transcripts, and what it notes for itself, such
/// as plans, memory and task lists. `variable` gives a variable of the environment.
///
/// None for a format that no single agent writes, and when the variables do not lead to an absolute path. A variable that
/// is empty counts as one that is not there.
pub fn own_directory(format: Format, variable: impl Fn(&str) -> Option<String>) -> Option<String> {
    let (moved, usual) = match format {
        Format::ClaudeCodeJsonl => ("CLAUDE_CONFIG_DIR", ".claude"),
        Format::CodexJsonl => ("CODEX_HOME", ".codex"),
        Format::GenericJsonl => return None,
    };
    let variable = |name| variable(name).filter(|value| !value.is_empty());
    let directory = match variable(moved) {
        Some(directory) => directory,
        None => [variable("HOME")?.trim_end_matches('/'), "/", usual].concat(),
    };
    directory.starts_with('/').then_some(directory)
}
