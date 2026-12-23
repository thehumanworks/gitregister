//! Which repository a command was started in, and which Git there is.

use std::fmt;
use std::path::Path;
use std::process::Command;

use crate::environment::Environment;
use crate::process::capture;
use crate::{HostError, Output};

/// The oldest Git that has everything the program needs (DECISIONS D27).
pub const OLDEST_GIT: GitVersion = GitVersion {
    major: 2,
    minor: 34,
};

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
    /// The Git that answered.
    pub git_version: GitVersion,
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
}

/// Finds the repository of `cwd`, with two runs of the program `git`.
pub(crate) fn discover(
    git: &Path,
    cwd: &Path,
    environment: &Environment,
) -> Result<Layout, HostError> {
    let ask = |args: &[&str]| {
        let mut command = Command::new(git);
        environment.as_given(&mut command);
        command.args(args).current_dir(cwd);
        capture(command, "git", b"")
    };

    let version = ask(&["version"])?;
    let git_version = GitVersion::parse(&version.stdout).ok_or(HostError::GitVersionUnknown)?;
    if git_version < OLDEST_GIT {
        return Err(HostError::GitTooOld(git_version));
    }
    let answer = ask(&[
        "rev-parse",
        "--path-format=absolute",
        "--is-bare-repository",
        "--show-object-format",
        "--git-common-dir",
        "--git-dir",
        "--show-toplevel",
    ])?;
    read_answer(&answer, git_version, &cwd.display().to_string())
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
    let object_format = match format {
        "sha1" => ObjectFormat::Sha1,
        "sha256" => ObjectFormat::Sha256,
        _ => return Err(failed),
    };
    Ok(Layout {
        common_dir: common_dir.to_string(),
        git_dir: git_dir.to_string(),
        worktree: worktree.map(str::to_string),
        is_bare: is_bare == "true",
        object_format,
        git_version,
    })
}
