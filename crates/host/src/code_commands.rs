//! Which Git commands may run on the user's repository (ARCHITECTURE section 7.1): a closed list of commands that
//! read, so that REQ-STORE-004 does not rest on each caller. And which commands write to the store, because those are
//! given its lock (DECISIONS D31).

use crate::{HostError, Repo};

/// The subcommands that [`Repo::Code`] accepts. Each only reads; `config` only with one of [`CONFIG_READS`].
pub const CODE_COMMANDS: [&str; 9] = [
    "cat-file",
    "config",
    "diff-tree",
    "for-each-ref",
    "ls-tree",
    "merge-base",
    "patch-id",
    "rev-list",
    "rev-parse",
];

/// What has to follow `config`. Git refuses a second action beside one of these.
pub const CONFIG_READS: [&str; 5] = [
    "--get",
    "--get-all",
    "--get-regexp",
    "--get-urlmatch",
    "--list",
];

/// Options with which some of those commands run programs that the configuration of the repository names.
const RUN_PROGRAMS: [&str; 3] = ["--textconv", "--ext-diff", "--filters"];

/// The subcommands that write to the store. A new one has to be added here before it is used.
pub const STORE_WRITERS: [&str; 3] = ["fast-import", "gc", "update-ref"];

/// True for a command that writes to the store. Options of Git itself can stand before the subcommand, so the word
/// counts wherever it is: a command that is given the lock for nothing only loses what it prints as errors.
pub(crate) fn writes(args: &[&str]) -> bool {
    args.iter().any(|arg| STORE_WRITERS.contains(arg))
}

/// Refuses a command on the user's repository that is not known to read only. The subcommand comes first: no option
/// of Git itself, such as `-c`, can stand before it.
pub(crate) fn check(repo: Repo, args: &[&str]) -> Result<(), HostError> {
    let command = args.first().copied().unwrap_or_default();
    let reads = match command {
        "config" => args
            .get(1)
            .is_some_and(|action| CONFIG_READS.contains(action)),
        _ => CODE_COMMANDS.contains(&command),
    };
    // The commands that know the options of `diff` can write what they print to a file.
    let writes_a_file = |arg: &&str| *arg == "--output" || arg.starts_with("--output=");
    let runs_a_program = |arg: &&str| {
        let name = arg.split_once('=').map_or(*arg, |(name, _)| name);
        // `cat-file` also takes the start of an option for the whole of it.
        let is_short = command == "cat-file" && name.len() > "--".len();
        let is_named = |option: &str| name == option || (is_short && option.starts_with(name));
        RUN_PROGRAMS.into_iter().any(is_named)
    };
    let is_refused = |arg: &&str| writes_a_file(arg) || runs_a_program(arg);
    if repo == Repo::Store || (reads && !args.iter().any(is_refused)) {
        return Ok(());
    }
    Err(HostError::NotReading {
        command: command.to_string(),
    })
}
