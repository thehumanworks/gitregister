//! Which sessions a commit is linked to, of which kind and on what evidence (ARCHITECTURE section 5.2).
//!
//! [`decide`] is the only decision there is: the commit hook, the end of a session and a scan call it with the facts
//! that they have. Each kind of evidence has a rule in a file of its own, and a rule that does not hold says why not.

mod env;
mod files;
mod place;
mod tool_commit;
mod why;
mod words;

use std::collections::BTreeMap;
use std::fmt;

use crate::ids::{CommitId, SessionKey, Time};
use crate::record::{Evidence, Link, LinkKind, RecordError};
use env::Marked;
pub(crate) use place::Place;
pub use tool_commit::commits;
pub use why::{NoEnv, NoFiles, NoLink, NoToolCommit};
pub use words::HexWords;

/// A commit, as Git and the hook state it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit<'a> {
    pub id: CommitId,
    /// The committer time.
    pub time: Time,
    /// The absolute path of the worktree that the commit was made in, without symbolic links.
    pub worktree: &'a str,
    /// The absolute paths of the repository's other worktrees, and of other repositories inside this worktree that the
    /// caller knows of. A path belongs to the innermost of them. Those that are not inside `worktree` have no effect.
    pub others: Vec<&'a str>,
    /// The paths that the commit changed against its first parent, from the top of the worktree, as Git has them. With
    /// each the time of the previous commit that changed it, if there is one.
    pub changed: BTreeMap<&'a [u8], Option<Time>>,
}

/// What a session did, as its transcript states it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Session<'a> {
    /// The session that started this one. When it is not among the sessions of the decision this one is a root, so a
    /// caller also passes a parent of which it knows nothing else.
    pub parent: Option<SessionKey>,
    pub edits: Vec<Edit<'a>>,
    /// The tool calls that ran a shell command.
    pub calls: Vec<Call<'a>>,
    /// The latest time in the transcript. A call without an end ran until then.
    pub last: Option<Time>,
}

/// A file that a tool call wrote.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Edit<'a> {
    /// When the call started, or else when it ended.
    pub at: Option<Time>,
    /// The path as the transcript has it. Only an absolute one is evidence.
    pub path: &'a str,
}

/// A tool call that ran a shell command.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Call<'a> {
    pub start: Option<Time>,
    pub end: Option<Time>,
    pub cwd: Option<&'a str>,
    /// Whether its command names a Git command that commits: see [`commits`].
    pub commits: bool,
    /// What there is of its output, when it has any.
    pub output: Option<&'a HexWords>,
}

/// Who looks at the commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observer {
    /// A hook of the committing process, which carried the markers of these providers, each with the native ID of the
    /// session that it names, if it names one (DECISIONS D33).
    Hook {
        markers: BTreeMap<String, Option<String>>,
    },
    /// A scan after the fact, which cannot see the committing process.
    Scan,
}

/// For each session its link to the commit, observed at `at`, or why it has none.
///
/// The answer for a session depends on the others only where §5.2 tells sessions apart: `tool-commit` when several of
/// them qualify, and the marker, which goes to one session. An error means that these rules made evidence that a record
/// does not accept. No input is known to do that, and a caller handles it as any failure to write a record.
pub fn decide(
    commit: &Commit<'_>,
    sessions: &BTreeMap<SessionKey, Session<'_>>,
    observer: &Observer,
    at: Time,
) -> Result<BTreeMap<SessionKey, Result<Link, NoLink>>, RecordError> {
    let place = Place::new(commit.worktree, &commit.others);
    let tool_commits = tool_commit::rule(commit, &place, sessions);
    let marked = Marked::new(observer, commit.time, &place, sessions, &tool_commits);
    let mut decided = BTreeMap::new();
    for ((key, session), tool_commit) in sessions.iter().zip(tool_commits) {
        let env = marked.rule(key, tool_commit);
        let files = files::rule(commit, &place, session);
        let kind = match (env, tool_commit, files) {
            (Err(env), Err(tool_commit), Err(files)) => {
                let no_link = NoLink {
                    tool_commit,
                    env,
                    files,
                };
                decided.insert(key.clone(), Err(no_link));
                continue;
            }
            (Err(_), Err(_), Ok(_)) => LinkKind::Assisted,
            _ => LinkKind::Agent,
        };
        let evidence = [
            env.is_ok()
                .then(|| Evidence::Env(key.provider().to_string())),
            tool_commit.is_ok().then_some(Evidence::ToolCommit),
            files.ok().map(Evidence::Files),
            (*observer == Observer::Scan).then_some(Evidence::Scan),
        ];
        let evidence = evidence.into_iter().flatten().collect();
        let (id, session) = (commit.id.clone(), key.clone());
        let link = Link::new(id, session, kind, evidence, None, Vec::new(), at)?;
        decided.insert(key.clone(), Ok(link));
    }
    Ok(decided)
}

impl Call<'_> {
    /// The first and the last moment at which the call is known to have run, in a transcript that goes on until `last`.
    /// With an end and no start only the end is known, and without any later time only the start is.
    fn span(&self, last: Option<Time>) -> Option<(Time, Time)> {
        let start = self.start.or(self.end)?;
        Some((start, self.end.or(last).unwrap_or(start)))
    }
}

// Paths and output are text of a transcript, which no message may show.

impl fmt::Debug for Edit<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Edit")
            .field("at", &self.at)
            .field("path", &self.path.len())
            .finish()
    }
}

impl fmt::Debug for Call<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("cwd", &self.cwd.map(str::len))
            .field("commits", &self.commits)
            .field("output", &self.output)
            .finish()
    }
}
