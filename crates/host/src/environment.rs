//! The environment and the options that a child process gets. Nothing is inherited: every child is
//! given a list built here (ARCHITECTURE section 7.1, DECISIONS D27).

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What `git rev-parse --local-env-vars` prints: the variables that tie a Git command to one repository,
/// which Git sets for its hooks. A test compares the list with the Git in use.
pub const LOCAL_ENV_VARS: [&str; 15] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
];

/// A file that is always empty, and a directory that never has a hook in it.
const NULL_DEVICE: &str = "/dev/null";

/// Whether somebody is there to answer a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// A command that a person started.
    Foreground,
    /// A hook, the drain or an automatic sync. Git must not ask for a password.
    Background,
}

/// The variables this program was started with.
#[derive(Debug, Clone)]
pub(crate) struct Environment {
    given: BTreeMap<OsString, OsString>,
    mode: Mode,
}

impl Environment {
    pub(crate) fn new(given: Vec<(OsString, OsString)>, mode: Mode) -> Environment {
        Environment {
            given: given.into_iter().collect(),
            mode,
        }
    }

    pub(crate) fn get(&self, name: &str) -> Option<&OsStr> {
        self.given.get(OsStr::new(name)).map(OsString::as_os_str)
    }

    /// For finding the repository: as given, because inside a hook `GIT_DIR` is how Git names it. Only
    /// the language is fixed, because the reason for a refusal is in Git's message.
    pub(crate) fn as_given(&self, command: &mut Command) {
        command.env_clear().envs(&self.given).env("LC_ALL", "C");
    }

    /// For the code repository, for other programs and for this binary in the background: as given,
    /// without what ties it to a repository.
    pub(crate) fn without_repository(&self, command: &mut Command) {
        let kept = |name: &OsStr| !LOCAL_ENV_VARS.iter().any(|local| name == *local);
        self.fill(command, kept);
    }

    /// For the store: also without every other variable of Git, and without the configuration of the
    /// system and the user. `GIT_EXEC_PATH` stays, because it says where Git itself is installed.
    pub(crate) fn for_store(&self, command: &mut Command) {
        let kept =
            |name: &OsStr| name == "GIT_EXEC_PATH" || !name.as_encoded_bytes().starts_with(b"GIT_");
        self.fill(command, kept);
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", NULL_DEVICE);
    }

    fn fill(&self, command: &mut Command, kept: impl Fn(&OsStr) -> bool) {
        command
            .env_clear()
            .envs(self.given.iter().filter(|(name, _)| kept(name)))
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_NO_LAZY_FETCH", "1");
        if self.mode == Mode::Background {
            command.env("GIT_TERMINAL_PROMPT", "0");
        }
    }

    /// The file that `program` names: a path from `cwd` when it has a slash, otherwise the first match
    /// on `PATH`. Relative entries of `PATH` are skipped, because they would run a program out of the
    /// repository that the command was started in.
    pub(crate) fn find_program(&self, program: &str, cwd: &Path) -> Option<PathBuf> {
        if program.contains('/') {
            return Some(cwd.join(program)).filter(|path| is_executable(path));
        }
        std::env::split_paths(self.get("PATH")?)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(program))
            .find(|path| is_executable(path))
    }
}

/// The options that every command on the store starts with.
pub(crate) fn store_options(store: &str) -> [String; 9] {
    [
        "-c".to_string(),
        "maintenance.auto=false".to_string(),
        "-c".to_string(),
        "gc.auto=0".to_string(),
        "-c".to_string(),
        format!("core.hooksPath={NULL_DEVICE}"),
        "-c".to_string(),
        format!("safe.directory={store}"),
        git_dir_option(store),
    ]
}

/// The option that names a repository.
pub(crate) fn git_dir_option(git_dir: &str) -> String {
    format!("--git-dir={git_dir}")
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}
