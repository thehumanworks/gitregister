//! The trailer that names the session of a commit in its message (ARCHITECTURE section 5.2, REQ-LINK-005).

use std::ffi::OsString;
use std::path::Path;

use register_core::ids::SessionKey;
use register_core::trailer;
use register_host::log::Kind;
use register_host::{EntryKind, HostError, Repo};

use super::{Hook, Problem, markers, within, wrong_call};
use crate::machine::Machine;
use crate::place::there;

/// The largest message that gets a trailer.
const MAX_MESSAGE: u64 = 1024 * 1024;

/// Adds the trailer to the message in the file that Git names, if an agent gave the message on the command line.
pub fn prepare(machine: &mut impl Machine, arguments: &[OsString]) {
    const OPERATION: &str = "hook-prepare-commit-msg";
    let Some((file, more)) = arguments.split_first() else {
        return wrong_call(machine, OPERATION);
    };
    let is_given = more.first().is_some_and(|source| source == "message");
    // Git says so when it will open no editor. With `-e` the source is `message` too.
    if !is_given || machine.env("GIT_EDITOR").as_deref() != Some(":") {
        return;
    }
    let sessions = markers(machine).sessions();
    if sessions.is_empty() {
        return;
    }
    within(machine, OPERATION, None, false, |hook| {
        if is_wanted(hook)? && !is_composed_by_git(hook)? {
            add(hook, file, &sessions)?;
        }
        Ok(())
    });
}

/// Whether `register.trailer` is true.
fn is_wanted(hook: &mut Hook<'_, impl Machine>) -> Result<bool, Problem> {
    let ask = ["config", "--get", "--type=bool", "register.trailer"];
    let answer = hook.machine.git(Repo::Code, &ask, b"")?;
    match answer.status {
        0 => Ok(answer.stdout == b"true\n"),
        // It is not set.
        1 => Ok(false),
        status => Err(Problem::Host(HostError::GitFailed {
            operation: "config",
            status,
        })),
    }
}

/// Whether the message is that of a commit which Git makes again or takes back. A cherry-pick, a revert and a rebase call
/// the hook as `git commit -m` does, but nobody gave their message on a command line, and it can be that of a commit
/// which is not the agent's. Only then Git has put it into this file before.
fn is_composed_by_git(hook: &mut Hook<'_, impl Machine>) -> Result<bool, Problem> {
    let file = format!("{}/MERGE_MSG", hook.place.layout.git_dir);
    Ok(there(hook.machine.metadata(&file))?.is_some())
}

fn add(
    hook: &mut Hook<'_, impl Machine>,
    file: &OsString,
    sessions: &[SessionKey],
) -> Result<(), Problem> {
    let top = hook.place.layout.worktree.as_deref();
    let top = top.ok_or(Problem::Is(Kind::Repository))?;
    let file = Path::new(top).join(file);
    let file = file.to_str().ok_or(Problem::Is(Kind::Repository))?;
    // What a link leads to is not the message of a commit.
    if hook.machine.metadata(file)?.kind != EntryKind::File {
        return Ok(());
    }
    let message = match hook.machine.read_file(file, MAX_MESSAGE) {
        Err(HostError::FileTooLarge { .. }) => return Ok(()),
        message => message?,
    };
    if let Some(message) = trailer::add(&message, sessions) {
        hook.machine.replace_unsynced(file, &message)?;
    }
    Ok(())
}
