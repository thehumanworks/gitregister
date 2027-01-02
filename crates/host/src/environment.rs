//! The environment and the options that a child process gets. Nothing is inherited: every child is
//! given a list built here (ARCHITECTURE section 7.1, DECISIONS D27).

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use register_core::ids::Time;
use register_core::sync::sign::writer;
use register_core::sync::transport::Operation;

use crate::Layout;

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

/// Set for every Git that this program starts. The hooks of gitregister do nothing when they find it: what such a Git does
/// is gitregister's own doing.
pub const OWN_GIT: &str = "GITREGISTER_OWN_GIT";

/// A setting for every command on a repository (ARCHITECTURE section 7.1): no monitor of the file system. A Git that loads
/// the index would run the program that the user has set for it, or start a daemon of its own, which stays. The names of
/// these variables end in the place of the setting among those that are counted.
const NO_MONITOR: [(&str, &str); 3] = [
    ("GIT_CONFIG_COUNT", "1"),
    ("GIT_CONFIG_KEY_0", "core.fsmonitor"),
    ("GIT_CONFIG_VALUE_0", "false"),
];

/// How the variables begin that hold the settings which `GIT_CONFIG_COUNT` counts.
const COUNTED: [&str; 2] = ["GIT_CONFIG_KEY_", "GIT_CONFIG_VALUE_"];

/// A file that is always empty, and a directory that never has a hook in it.
const NULL_DEVICE: &str = "/dev/null";

/// Variables with which the user gives every path of a command another meaning. gitregister says of each path what it means, and with
/// some of these Git refuses to look into a tree.
const PATHS_MEAN: [&str; 4] = [
    "GIT_LITERAL_PATHSPECS",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
];

/// What a program gets in [`Mode::Background`], so that nothing asks a person (ARCHITECTURE section 5.5, "Auto"). Git asks the
/// program of `GIT_ASKPASS` before the one of the configuration, also when the terminal is forbidden, and `false` fails without a
/// word. OpenSSH takes `SSH_ASKPASS` in the place of a terminal only when it is told to.
const ASKS_NOBODY: [(&str, &str); 5] = [
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_ASKPASS", "false"),
    ("SSH_ASKPASS", "false"),
    ("SSH_ASKPASS_REQUIRE", "force"),
    ("GCM_INTERACTIVE", "never"),
];

/// The command for ssh with which that one asks nothing either.
const SSH_ASKS_NOBODY: &str = "ssh -o BatchMode=yes";

/// Names the directory in which Git has its objects.
const OBJECTS: &str = "GIT_OBJECT_DIRECTORY";

/// Names directories that Git also looks for objects in.
const ALTERNATES: &str = "GIT_ALTERNATE_OBJECT_DIRECTORIES";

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

    pub(crate) fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    /// Whether ssh could ask a person whom it may not ask, as far as the variables tell: a command that the user names in one is
    /// used as it is.
    pub(crate) fn lets_ssh_ask(&self) -> bool {
        let names = ["GIT_SSH", "GIT_SSH_COMMAND"];
        self.mode == Mode::Background && names.into_iter().all(|name| self.get(name).is_none())
    }

    pub(crate) fn get(&self, name: &str) -> Option<&OsStr> {
        self.given.get(OsStr::new(name)).map(OsString::as_os_str)
    }

    /// For finding the repository: as given, because inside a hook `GIT_DIR` is how Git names it. Only
    /// the language is fixed, because the reason for a refusal is in Git's message. These commands load no index, so no
    /// monitor of the user starts.
    pub(crate) fn as_given(&self, command: &mut Command) {
        command
            .env_clear()
            .envs(&self.given)
            .env("LC_ALL", "C")
            .env(OWN_GIT, "1");
    }

    /// For finding the repository of a directory that somebody named: what ties Git to a repository says where this program
    /// was started, and not where that directory is.
    pub(crate) fn for_named_directory(&self, command: &mut Command) {
        self.as_given(command);
        for name in LOCAL_ENV_VARS {
            command.env_remove(name);
        }
    }

    /// For Git on the code repository: as given, without what ties it to another one.
    pub(crate) fn for_code(&self, command: &mut Command) {
        self.without_repository(command);
        command.envs(NO_MONITOR).env(OWN_GIT, "1");
        // It wins over the options that a patch is asked for with.
        command.env_remove("GIT_DIFF_OPTS");
        for name in PATHS_MEAN {
            command.env_remove(name);
        }
    }

    /// The same for a transport command (ARCHITECTURE section 5.5), which has the objects of the store within reach. The
    /// variables for the object directories are set here, for the commands about a signature and in
    /// [`Environment::for_store_and_code`], and nowhere else, to the two directories of the repository that was found and to that
    /// of a run that signs.
    pub(crate) fn for_transport(
        &self,
        command: &mut Command,
        operation: Operation,
        layout: &Layout,
    ) {
        self.without_traces(command);
        // Why a remote gave no answer is in Git's message.
        command.env("LC_ALL", "C");
        if operation == Operation::Look {
            return;
        }
        // Git reads the objects of both, and writes to the store alone. A push writes none, but for an old Git in a partial
        // clone: it does not know `GIT_NO_LAZY_FETCH`, and fetches what it lacks of the old value of a ref.
        with_objects(command, &store_objects(layout));
        if operation != Operation::FetchAlone {
            command.env(ALTERNATES, one_path(&code_objects(layout)));
        }
    }

    /// For the command that makes the signed commit (ARCHITECTURE section 5.5, "Signing"). Everything that the user's Git
    /// signs with stays: `HOME`, `GNUPGHOME`, `GPG_TTY`, `SSH_AUTH_SOCK`, `SSH_ASKPASS`, `DISPLAY`, the language of a
    /// question, and whatever an agent of the user reads. What goes is what ties Git to a repository. The author and the
    /// committer are fixed, so nothing of the user gets into the commit but the signature. `directory` is that of the run: the
    /// one place where Git finds the tree and the parent, and where the commit goes. Nobody else writes or tidies there, so what
    /// happens in the store while a key waits is no failure of the key (DECISIONS D99).
    pub(crate) fn for_signing(&self, command: &mut Command, directory: &str, at: Time) {
        self.without_traces(command);
        with_objects(command, directory);
        let (name, email) = writer();
        for who in ["AUTHOR", "COMMITTER"] {
            command
                .env(format!("GIT_{who}_NAME"), name)
                .env(format!("GIT_{who}_EMAIL"), email)
                .env(
                    format!("GIT_{who}_DATE"),
                    format!("@{} +0000", at.seconds()),
                );
        }
    }

    /// For the command that checks a signature: the user's keys and trust, and the commits of the store alone.
    pub(crate) fn for_signature_check(&self, command: &mut Command, layout: &Layout) {
        self.without_traces(command);
        with_objects(command, &store_objects(layout));
        // That the program could not be run is in Git's message.
        command.env("LC_ALL", "C");
    }

    /// For a command on the code repository whose standard error is shown, stored or read: like the others there, and without
    /// the traces of Git, which go there too. A trace has the headers of a request in it.
    fn without_traces(&self, command: &mut Command) {
        self.for_code(command);
        let traces = self.given.keys().filter(|name| {
            *name == "GIT_CURL_VERBOSE" || name.as_encoded_bytes().starts_with(b"GIT_TRACE")
        });
        for trace in traces {
            command.env_remove(trace);
        }
        // The configuration can ask for these three, and it is read before the arguments. Only a variable wins over it, and
        // an empty one does not.
        for trace in ["GIT_TRACE2", "GIT_TRACE2_EVENT", "GIT_TRACE2_PERF"] {
            command.env(trace, "0");
        }
    }

    /// For the store, with the objects of the code repository within reach.
    pub(crate) fn for_store_and_code(&self, command: &mut Command, layout: &Layout) {
        self.for_store(command);
        command.env(ALTERNATES, one_path(&code_objects(layout)));
    }

    /// For the store, with the directory of a run that signs as the place for objects. With `from` those of the store are within
    /// reach, to be copied.
    pub(crate) fn for_own(&self, command: &mut Command, directory: &str, from: Option<&Layout>) {
        self.for_store(command);
        command.env(OBJECTS, directory);
        if let Some(layout) = from {
            command.env(ALTERNATES, one_path(&store_objects(layout)));
        }
    }

    /// For other programs and for this binary in the background: as given, without what ties it to a repository and without
    /// the settings that came with it.
    pub(crate) fn without_repository(&self, command: &mut Command) {
        let kept = |name: &OsStr| {
            let is_counted = |start: &str| name.as_encoded_bytes().starts_with(start.as_bytes());
            !LOCAL_ENV_VARS.iter().any(|local| name == *local)
                && !COUNTED.into_iter().any(is_counted)
        };
        self.fill(command, kept);
    }

    /// For the store: also without every other variable of Git, and without the configuration and the attributes of the
    /// system and the configuration of the user. `GIT_EXEC_PATH` stays, because it says where Git itself is installed.
    pub(crate) fn for_store(&self, command: &mut Command) {
        let kept =
            |name: &OsStr| name == "GIT_EXEC_PATH" || !name.as_encoded_bytes().starts_with(b"GIT_");
        self.fill(command, kept);
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", NULL_DEVICE)
            .env("GIT_ATTR_NOSYSTEM", "1")
            .envs(NO_MONITOR)
            .env(OWN_GIT, "1");
    }

    fn fill(&self, command: &mut Command, kept: impl Fn(&OsStr) -> bool) {
        command
            .env_clear()
            .envs(self.given.iter().filter(|(name, _)| kept(name)))
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_NO_LAZY_FETCH", "1");
        if self.mode == Mode::Background {
            command.envs(ASKS_NOBODY);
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

/// Has the ssh that Git starts ask nothing. It is for a user who names no command of their own for it.
pub(crate) fn keep_ssh_quiet(command: &mut Command) {
    command.env("GIT_SSH_COMMAND", SSH_ASKS_NOBODY);
}

/// Has a Git on the code repository read and write its objects in another directory.
fn with_objects(command: &mut Command, directory: &str) {
    command
        .env(OBJECTS, directory)
        // The shallow file of a clone can name a commit of the ledger, when somebody fetched it by hand. Git then takes its
        // history for absent. An empty name stands for no such file.
        .env("GIT_SHALLOW_FILE", "");
}

/// Where the store has its objects.
fn store_objects(layout: &Layout) -> String {
    format!("{}/objects", layout.store())
}

/// Where the code repository has its objects.
fn code_objects(layout: &Layout) -> String {
    format!("{}/objects", layout.common_dir)
}

/// A path as the only one in a list of paths, which are otherwise apart by `:`. Git reads one in quotes as a string of C.
fn one_path(path: &str) -> String {
    let escaped = path.replace('\\', r"\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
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
