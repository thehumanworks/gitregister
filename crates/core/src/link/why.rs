//! Why there is no evidence. The reasons of a list are in the order in which its rule asks its questions, so the greatest
//! one of several edits or calls is that of the one that came closest.

/// Why a session has no link to a commit: for each kind of evidence, why it does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoLink {
    pub tool_commit: NoToolCommit,
    pub env: NoEnv,
    pub files: NoFiles,
}

/// Why no shell call of a session is evidence that it made the commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoToolCommit {
    /// The session made no shell call.
    NoCall,
    /// Every call ran in another directory, or does not say where.
    OtherWorktree,
    /// Of the calls in this worktree, none is known to have been running at the time of the commit.
    NotRunning,
    /// Those that were running name no Git command that commits, and their output does not have the commit ID.
    NotGit,
    /// Those that name one say which commits they made, and this one is not among them.
    OtherCommit,
    /// A call qualifies, but so does one of another session, and the commit ID does not single out this one.
    SeveralSessions,
}

/// Why the marker of the committing process does not stand for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoEnv {
    /// A scan does not see the committing process.
    Scan,
    /// The process had no marker of the session's provider.
    NoMarker,
    /// The marker names another session, which is among those of the decision.
    OtherSessionNamed,
    /// Another session started this one, and the marker goes to the root of a family.
    NotRoot,
    /// A session that this one started, directly or not, has `tool-commit`.
    ToolCommitInFamily,
    /// No session of the family was working in this worktree at the time.
    NotWorking,
    /// Another family of the provider was working here too.
    SeveralFamilies,
}

/// Why no edit of a session is evidence that it worked on the commit's files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoFiles {
    /// The session edited no file.
    NoEdit,
    /// Every edit was outside this worktree, or its path does not say where.
    OtherWorktree,
    /// The commit does not change any of the files that were edited here.
    OtherFiles,
    /// The transcript does not say when a file of the commit was edited.
    NoTime,
    /// The files of the commit were edited only after it.
    AfterCommit,
    /// The files of the commit were edited only before an earlier commit that has them too.
    BeforePrevious,
}
