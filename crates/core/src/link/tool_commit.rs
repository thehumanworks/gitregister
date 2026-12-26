//! The evidence `tool-commit`: a shell call of the session was running in the worktree when the commit was made, and it
//! names a Git command that commits, or shows the ID of the commit. A call that says which commits it made is evidence for
//! no other.

use std::collections::BTreeMap;

use super::place::Place;
use super::{Call, Commit, HexWords, NoToolCommit, Session};
use crate::ids::{CommitId, SessionKey, Time};

/// The words after `git` that make a command one that commits.
const COMMITTING: [&str; 8] = [
    "commit",
    "merge",
    "cherry-pick",
    "revert",
    "rebase",
    "am",
    "pull",
    "stash",
];

/// The calls of one session: `Ok` when one qualifies by itself, with whether the output of such a call has the commit ID.
type Claim = Result<bool, NoToolCommit>;

/// For each session, in the order of the map, whether the evidence holds. It holds for at most one.
pub(super) fn rule(
    commit: &Commit<'_>,
    place: &Place<'_>,
    sessions: &BTreeMap<SessionKey, Session<'_>>,
) -> Vec<Result<(), NoToolCommit>> {
    let claims = sessions.values().map(|session| {
        let calls = session.calls.iter();
        let claims = calls.map(|call| claim(commit, place, call, session.last));
        claims.fold(Err(NoToolCommit::NoCall), closest)
    });
    let claims: Vec<Claim> = claims.collect();
    let is_only = |wanted: fn(&Claim) -> bool| claims.iter().filter(|one| wanted(one)).count() == 1;
    let (is_only_claim, is_only_id) = (is_only(Result::is_ok), is_only(|one| *one == Ok(true)));
    let decided = claims.iter().map(|claim| match claim {
        Ok(has_id) if is_only_claim || (*has_id && is_only_id) => Ok(()),
        Ok(_) => Err(NoToolCommit::SeveralSessions),
        Err(why) => Err(*why),
    });
    decided.collect()
}

/// What two calls of one session say together.
fn closest(one: Claim, other: Claim) -> Claim {
    match (one, other) {
        (Ok(one), Ok(other)) => Ok(one || other),
        (Ok(has_id), Err(_)) | (Err(_), Ok(has_id)) => Ok(has_id),
        (Err(one), Err(other)) => Err(one.max(other)),
    }
}

fn claim(commit: &Commit<'_>, place: &Place<'_>, call: &Call<'_>, last: Option<Time>) -> Claim {
    if call.cwd.and_then(|cwd| place.below(cwd)).is_none() {
        return Err(NoToolCommit::OtherWorktree);
    }
    let is_running = |(start, end)| start <= commit.time && commit.time <= end;
    if !call.span(last).is_some_and(is_running) {
        return Err(NoToolCommit::NotRunning);
    }
    let has_id = call.output.is_some_and(|output| shows(output, &commit.id));
    if has_id {
        Ok(true)
    } else if !call.commits {
        Err(NoToolCommit::NotGit)
    } else if call.output.is_some_and(HexWords::names_commits) {
        Err(NoToolCommit::OtherCommit)
    } else {
        Ok(false)
    }
}

/// Whether the command has the word `git` and, anywhere after it, a word of a Git command that commits.
///
/// This is a heuristic, not a reading of the command. It accepts commands that commit nothing, such as `echo git commit`
/// or `git log --grep commit`: no list of options and quoting rules would be right for every shell and every Git, and
/// such a command only counts when it was running in the worktree in the very second of the commit. When a session that
/// really committed was at work in that second too, both qualify, and then only the commit ID in an output decides. It
/// does not see a commit made by an alias, a script or a Git called by its path; the output often has the ID then.
pub fn commits(command: &str) -> bool {
    let is_separator =
        |c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')' | '\'' | '"' | '`');
    let mut words = command.split(is_separator);
    // The second search goes on where the first one stopped, so one pass is enough.
    words.any(|word| word == "git") && words.any(|word| COMMITTING.contains(&word))
}

/// Whether a word of the output is the start of the commit ID, or all of it.
fn shows(output: &HexWords, commit: &CommitId) -> bool {
    output.iter().any(|word| commit.as_str().starts_with(word))
}
