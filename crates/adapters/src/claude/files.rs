//! Where Claude Code keeps the file of a session.

use register_kernel::names;

use crate::{Candidate, Name};

/// The longest name of a project's directory that is its path and nothing else.
const PATH_IN_NAME: usize = 200;

/// Where the file of the session `native_id` can lie when it was started in the directory `worktree`, most likely place
/// first. `config_dir` is the program's own directory, `~/.claude` unless `CLAUDE_CONFIG_DIR` names another.
///
/// Nothing when the ID is not one of a session. For a sub-agent, whose ID is `<session>.<agent>`, the caller passes the
/// directory where the main session was started, and not the one that the sub-agent works in: its file lies below that of
/// the main session. There are two places, because the sub-agents of a workflow have a directory of their own.
pub fn claude_transcripts(native_id: &str, worktree: &str, config_dir: &str) -> Vec<Candidate> {
    if !names::is_native_id(native_id) {
        return Vec::new();
    }
    let candidate = |names: &[Name]| Candidate {
        directory: [config_dir.trim_end_matches('/'), "/projects"].concat(),
        names: [&[project(worktree)], names].concat(),
    };
    let exact = |parts: &[&str]| Name::Exact(parts.concat());
    match native_id.split_once('.') {
        None => vec![candidate(&[exact(&[native_id, ".jsonl"])])],
        Some(("", _) | (_, "")) => Vec::new(),
        Some((session, agent)) => {
            let directory = [exact(&[session]), exact(&["subagents"])];
            let file = [exact(&["agent-", agent, ".jsonl"])];
            // The sub-agents of a workflow have a directory for each of its runs.
            let run = Name::Pattern {
                prefix: "wf_".to_string(),
                suffix: String::new(),
            };
            let workflow = [exact(&["workflows"]), run];
            vec![
                candidate(&[&directory[..], &file].concat()),
                candidate(&[&directory[..], &workflow, &file].concat()),
            ]
        }
    }
}

/// The name of the directory for the sessions of a path: each character that is not an ASCII letter or digit is a `-`.
/// A longer one is cut and has a hash of the path after it, which the program's documentation does not specify.
fn project(worktree: &str) -> Name {
    let mut characters = worktree.chars().map(|c| match c {
        c if c.is_ascii_alphanumeric() => c,
        _ => '-',
    });
    let name = characters.by_ref().take(PATH_IN_NAME).collect();
    match characters.next() {
        None => Name::Exact(name),
        Some(_) => Name::Pattern {
            prefix: name,
            suffix: String::new(),
        },
    }
}
