//! Which Git commands may run on the user's repository (ARCHITECTURE section 7.1): a closed list of commands that
//! read, so that REQ-STORE-004 does not rest on each caller.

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
    if repo == Repo::Store || (reads && !args.iter().any(writes_a_file)) {
        return Ok(());
    }
    Err(HostError::NotReading {
        command: command.to_string(),
    })
}
