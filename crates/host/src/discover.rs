//! Which repository a command was started in, and which Git there is.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use register_core::ids::CommitId;
use register_core::plan::Run;

use crate::environment::Environment;
use crate::process::{capture, capture_each};
use crate::{HostError, Output};

/// The oldest Git that has everything the program needs (DECISIONS D27).
pub const OLDEST_GIT: GitVersion = GitVersion {
    major: 2,
    minor: 34,
};

/// How long Git may take to find the repositories of one hook, all of them together. An agent gives the whole hook the 5
/// seconds that `init` writes into its settings.
pub(crate) const TIME_TO_LOOK: Duration = Duration::from_secs(2);

/// The version of Git, as far as it decides what Git can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GitVersion {
    /// The first number.
    pub major: u32,
    /// The second number.
    pub minor: u32,
}

impl GitVersion {
    /// The version in the output of `git version`, for example `git version 2.39.5 (Apple Git-154)`.
    pub fn parse(output: &[u8]) -> Option<GitVersion> {
        let text = std::str::from_utf8(output).ok()?;
        let (major, rest) = split_number(text.strip_prefix("git version ")?)?;
        let (minor, _) = split_number(rest.strip_prefix('.')?)?;
        Some(GitVersion { major, minor })
    }
}

impl fmt::Display for GitVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// The number that `text` starts with, and what follows it.
fn split_number(text: &str) -> Option<(u32, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, rest) = text.split_at_checked(end)?;
    Some((digits.parse().ok()?, rest))
}

/// The hash function that names the objects of a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectFormat {
    /// 40 hex digits.
    Sha1,
    /// 64 hex digits.
    Sha256,
}

impl ObjectFormat {
    /// The name Git uses for it.
    pub fn as_str(self) -> &'static str {
        match self {
            ObjectFormat::Sha1 => "sha1",
            ObjectFormat::Sha256 => "sha256",
        }
    }

    fn parse(name: &str) -> Option<ObjectFormat> {
        match name {
            "sha1" => Some(ObjectFormat::Sha1),
            "sha256" => Some(ObjectFormat::Sha256),
            _ => None,
        }
    }
}

/// Where the parts of a repository are. All paths are absolute, UTF-8 and without a line break.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// The Git directory that all worktrees share.
    pub common_dir: String,
    /// The Git directory of this worktree. The same as `common_dir` in the main worktree.
    pub git_dir: String,
    /// The top directory of this worktree. None in a bare repository and inside a Git directory.
    pub worktree: Option<String>,
    /// Whether the repository is bare.
    pub is_bare: bool,
    /// The hash function of the repository, which the store shares.
    pub object_format: ObjectFormat,
    /// The Git that answered. In the layout of a [`HookPlace`] it is a floor and not a fact: a hook does not ask for the
    /// version, so [`OLDEST_GIT`] is there, whichever Git answered. Nothing that a hook does depends on it.
    pub git_version: GitVersion,
}

/// Where a hook runs, as one run of Git tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookPlace {
    /// The repository. Its `git_version` is only the oldest one that is supported.
    pub layout: Layout,
    /// The commit that `HEAD` names, for a hook that asked for it.
    pub head: Option<CommitId>,
    /// Whether there is a worktree with a path that cannot be recorded. The layout has none then.
    pub has_unsupported_worktree: bool,
}

impl Layout {
    /// The directory that holds everything of gitregister in this repository.
    pub fn register(&self) -> String {
        format!("{}/register", self.common_dir)
    }

    /// The private repository in it.
    pub fn store(&self) -> String {
        format!("{}/register/store.git", self.common_dir)
    }

    /// The file whose lock the one process has that changes the store.
    pub fn lock(&self) -> String {
        format!("{}/register/lock", self.common_dir)
    }

    /// Where the runs that wait for a signature have their directories.
    pub fn signing(&self) -> String {
        format!("{}/register/signing", self.common_dir)
    }

    /// The directory of such a run. It is made as an object directory of Git.
    pub(crate) fn signing_of(&self, run: Run) -> String {
        format!("{}/{}", self.signing(), run.name())
    }
}

/// Finds the repository of `cwd`, with two runs of the program `git`.
pub(crate) fn discover(
    git: &Path,
    cwd: &Path,
    environment: &Environment,
) -> Result<Layout, HostError> {
    let version = ask(git, cwd, environment, &["version"])?;
    let git_version = GitVersion::parse(&version.stdout).ok_or(HostError::GitVersionUnknown)?;
    if git_version < OLDEST_GIT {
        return Err(HostError::GitTooOld(git_version));
    }
    let answer = ask(
        git,
        cwd,
        environment,
        &[&QUESTIONS[..], &[TOP_LEVEL]].concat(),
    )?;
    read_answer(&answer, git_version, &cwd.display().to_string())
}

/// Which repository a hook asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The one that Git works on: the environment can name it.
    OfGit,
    /// The one that a directory is in, whatever the environment says.
    OfDirectory,
}

/// Finds the repository of each of these absolute directories for a hook, with one run of `git` for each, beside each other.
/// One for which there is no answer within `time` has failed, and costs the others nothing.
///
/// The version of Git is not looked at: a hook says nothing about it, and with a Git that does not know the questions there
/// is no answer. The layout has the oldest supported version, which is a floor and not a fact.
pub(crate) fn discover_for_hook(
    git: &Path,
    directories: &[PathBuf],
    environment: &Environment,
    asked: Asked,
    with_head: bool,
    time: Duration,
) -> Vec<Result<HookPlace, HostError>> {
    let head: &[&str] = if with_head { &["HEAD"] } else { &[] };
    let questions = [&QUESTIONS[..], head, &[TOP_LEVEL]].concat();
    let ask = |directory: &PathBuf| {
        let mut command = Command::new(git);
        match asked {
            Asked::OfGit => environment.as_given(&mut command),
            Asked::OfDirectory => environment.for_named_directory(&mut command),
        }
        // Git goes there itself. On a network that is gone this never ends, and whoever starts a program in a directory
        // waits until it is there.
        command.current_dir("/").arg("-C").arg(directory);
        command.args(&questions);
        command
    };
    let answers = capture_each(directories.iter().map(ask).collect(), "git", time);
    let answers = answers.into_iter().zip(directories);
    let read = |(answer, directory): (Result<Output, HostError>, &PathBuf)| {
        read_answer_for_hook(&answer?, with_head, &directory.display().to_string())
    };
    answers.map(read).collect()
}

/// What is asked about a repository. Each question has one line as its answer.
const QUESTIONS: [&str; 6] = [
    "rev-parse",
    "--path-format=absolute",
    "--is-bare-repository",
    "--show-object-format",
    "--git-common-dir",
    "--git-dir",
];

/// The last question. Where there is no worktree Git answers the ones before it and then fails.
const TOP_LEVEL: &str = "--show-toplevel";

/// Whether this is an answer to the first question, `--is-bare-repository`. A Git that does not know the option before it
/// repeats that option instead, and then each line would be taken for the answer to another question.
fn is_first_answer(line: &str) -> bool {
    matches!(line, "true" | "false")
}

fn ask(
    git: &Path,
    cwd: &Path,
    environment: &Environment,
    args: &[&str],
) -> Result<Output, HostError> {
    let mut command = Command::new(git);
    environment.as_given(&mut command);
    command.args(args).current_dir(cwd);
    capture(command, "git", b"")
}

/// Reads the answer to the questions of a hook. A worktree at a path that cannot be recorded is told apart from a
/// repository at one: the first has a log that can say so.
fn read_answer_for_hook(
    answer: &Output,
    with_head: bool,
    directory: &str,
) -> Result<HookPlace, HostError> {
    let failed = HostError::GitFailed {
        operation: "rev-parse",
        status: answer.status,
    };
    let unsupported = HostError::UnsupportedPath {
        directory: directory.to_string(),
    };
    let text = answer.stdout.strip_suffix(b"\n").unwrap_or_default();
    let mut lines = text.split(|byte| *byte == b'\n').map(str::from_utf8);
    let mut next = || lines.next().ok_or(failed.clone());
    let (is_bare, format) = (next()?, next()?);
    if !is_bare.is_ok_and(is_first_answer) {
        return Err(failed);
    }
    let (common_dir, git_dir) = (next()?, next()?);
    let head = if with_head { Some(next()?) } else { None };
    let (Ok(common_dir), Ok(git_dir)) = (common_dir, git_dir) else {
        return Err(unsupported);
    };
    let head = match head {
        Some(id) => Some(id.ok().and_then(CommitId::new).ok_or(failed.clone())?),
        None => None,
    };
    let rest: Vec<_> = lines.collect();
    let (worktree, has_unsupported_worktree) = match (answer.status, rest.as_slice()) {
        (0, [Ok(top)]) => (Some(top.to_string()), false),
        (128, []) => (None, false),
        // The line break or the bytes can be in the path of the repository too. Then the two directories do not fit
        // together, because the second is a part of the first path.
        _ if Path::new(git_dir).starts_with(common_dir) => (None, true),
        _ => return Err(unsupported),
    };
    let layout = Layout {
        common_dir: common_dir.to_string(),
        git_dir: git_dir.to_string(),
        worktree,
        is_bare: is_bare == Ok("true"),
        object_format: format.ok().and_then(ObjectFormat::parse).ok_or(failed)?,
        git_version: OLDEST_GIT,
    };
    Ok(HookPlace {
        layout,
        head,
        has_unsupported_worktree,
    })
}

/// Reads what `rev-parse` printed: one line for each question. The last question is the top of the
/// worktree. Where there is none Git answers the others and then fails, which is not a failure here.
fn read_answer(
    answer: &Output,
    git_version: GitVersion,
    directory: &str,
) -> Result<Layout, HostError> {
    let directory = directory.to_string();
    let failed = HostError::GitFailed {
        operation: "rev-parse",
        status: answer.status,
    };
    let Ok(text) = std::str::from_utf8(&answer.stdout) else {
        return Err(HostError::UnsupportedPath { directory });
    };
    let lines: Vec<&str> = text.split_terminator('\n').collect();
    if lines.first().is_some_and(|line| !is_first_answer(line)) {
        return Err(failed);
    }
    let (is_bare, format, common_dir, git_dir, worktree) = match (answer.status, lines.as_slice()) {
        (0, [bare, format, common, git, top]) => (*bare, *format, *common, *git, Some(*top)),
        (128, [bare, format, common, git]) => (*bare, *format, *common, *git, None),
        // More lines than questions: a path has a line break.
        (0, [_, _, _, _, _, ..]) | (128, [_, _, _, _, ..]) => {
            return Err(HostError::UnsupportedPath { directory });
        }
        _ => {
            let message = String::from_utf8_lossy(&answer.stderr);
            let not_there = |line: &str| line.starts_with("fatal: not a git repository");
            return Err(if message.lines().any(not_there) {
                HostError::NotARepository { directory }
            } else if message.contains("safe.directory") {
                HostError::NotTrusted { directory }
            } else {
                failed
            });
        }
    };
    Ok(Layout {
        common_dir: common_dir.to_string(),
        git_dir: git_dir.to_string(),
        worktree: worktree.map(str::to_string),
        is_bare: is_bare == "true",
        object_format: ObjectFormat::parse(format).ok_or(failed)?,
        git_version,
    })
}
