//! Which Git commands may run on the user's repository (ARCHITECTURE section 7.1): a closed list of commands that
//! read, so that REQ-STORE-004 does not rest on each caller. And which commands write to the store, because those are
//! given its lock (DECISIONS D31).
//!
//! The transport commands of ARCHITECTURE section 5.5 are the ones that reach a remote. They run in exactly the forms that
//! the core builds, which write nothing to that repository.
//!
//! `log` reads too, and is not on the list: it runs in the one form that prints a reflog.
//!
//! `blame` is no plumbing command and runs in one form alone, which is built to write nothing (section 5.7). `diff-tree`
//! for `resolve` runs in two forms, and in one each for `stats` and `export`.
//!
//! The published commit is signed, and its signature is checked, by the user's own Git, so those two commands run here too, each
//! in one exact form (section 5.5, "Signing", and section 5.8). The only place for objects is a directory of the run's own for the
//! first, and the store for the second.
//!
//! There are two exceptions to reading, both in the configuration of the repository: `init` and `uninstall` set and remove
//! the four hooks of gitregister (ARCHITECTURE section 5.9), and `share` and `fetch` set what gitregister does with a remote
//! (section 5.5): the keys `share`, `fetch` and `commits` below `register.<remote>`. Nothing else in it is written.

use register_core::event::RemoteName;
use register_core::ids::{CommitId, Time};
use register_core::install::git::Hook;
use register_core::plan::Run;
use register_core::sync::Level;
use register_core::sync::sign::{ToSign, parse_place, place};
use register_core::sync::transport::{Command, Operation};

use crate::reader::{CONTENT, FACTS};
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

/// Asks Git whether it runs hooks that the configuration defines: it lists the hook that these options define, or does not
/// know the command. Nothing is run.
pub const HOOK_PROBE: [&str; 7] = [
    "-c",
    "hook.gitregister-probe.event=post-commit",
    "-c",
    "hook.gitregister-probe.command=true",
    "hook",
    "list",
    "post-commit",
];

/// How many entries of a reflog a command can ask for.
const MAX_REFLOG: u32 = 10_000;

/// Whether a command prints the reflog of the `HEAD` of a worktree, newest entry first, with the commit and the message of each,
/// and for a scan the committer time of the commit between the two. No command for programs prints the messages: `rev-list -g`
/// leaves them empty. `log` is for people and reads much of the configuration, so only these exact arguments run, with which it
/// starts no program. It opens the file of `mailmap.file` though it prints no name, unless it is told not to, and waits for ever
/// when that is a pipe (ARCHITECTURE section 7.1).
fn reads_reflog(args: &[&str]) -> bool {
    let [
        "log",
        "-g",
        "--no-show-signature",
        "--no-mailmap",
        "-s",
        "--format=%H %gs" | "--format=%H %ct %gs",
        count,
        head,
        "--",
    ] = args
    else {
        return false;
    };
    let count = count.strip_prefix("--max-count=");
    // Digits only: a number can also be read with a sign before it.
    let count = count.filter(|count| count.bytes().all(|one| one.is_ascii_digit()));
    let count = count.and_then(|count| count.parse::<u32>().ok());
    count.is_some_and(|count| count <= MAX_REFLOG) && is_head(head)
}

/// Whether this names the `HEAD` of a worktree and nothing else: the one of this worktree, the main one, or a linked one by its ID.
fn is_head(name: &str) -> bool {
    if ["HEAD", "main-worktree/HEAD"].contains(&name) {
        return true;
    }
    let id = name.strip_prefix("worktrees/");
    let id = id.and_then(|rest| rest.strip_suffix("/HEAD"));
    // What a name of a ref cannot have, so that Git reads no revision into it.
    let is_special = |one: char| one.is_ascii_control() || " /~^:?*[\\".contains(one);
    id.is_some_and(|id| {
        !id.is_empty() && !id.contains("..") && !id.contains("@{") && !id.contains(is_special)
    })
}

/// Whether a command sets a key of one of the four hooks of gitregister, or removes one, or the section of one.
fn changes_own_hook(args: &[&str]) -> bool {
    let is_own = |section: &str| Hook::ALL.iter().any(|hook| hook.section() == section);
    match args {
        ["config", "--local", "--remove-section", section] => is_own(section),
        ["config", "--local", "--unset-all", key] => {
            let key = key.rsplit_once('.');
            let is_key = |(section, name)| {
                is_own(section) && ["command", "event", "enabled"].contains(&name)
            };
            key.is_some_and(is_key)
        }
        ["config", "--local", key, value] => {
            let key = key.rsplit_once('.');
            let is_key = |(section, name)| is_own(section) && ["command", "event"].contains(&name);
            key.is_some_and(is_key) && !value.starts_with('-')
        }
        _ => false,
    }
}

/// Whether a command sets what gitregister does with a remote: to one of the values that the key can have.
fn sets_own_remote(args: &[&str]) -> bool {
    let ["config", "--local", key, value] = args else {
        return false;
    };
    let key = key.strip_prefix("register.");
    let Some((remote, name)) = key.and_then(|key| key.rsplit_once('.')) else {
        return false;
    };
    let is_value = match name {
        "share" => Level::parse(value).is_ok(),
        "fetch" => ["true", "false"].contains(value),
        // The name of a remote can start like an option.
        "commits" => RemoteName::new(value).is_some() && !value.starts_with('-'),
        _ => false,
    };
    is_value && RemoteName::new(remote).is_some()
}

/// How a blame starts (ARCHITECTURE section 5.7). It is no plumbing command: without these settings it can start the
/// file-system daemon or a program that the configuration names, wait for a pipe, and write objects and a ref.
const BLAME: [&str; 9] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "mailmap.file=",
    "-c",
    "mailmap.blob=",
    "blame",
    "--porcelain",
    "--no-textconv",
];

/// Whether a command is a blame of one file, of which only the lines, the commit and the path are free.
pub(crate) fn is_blame(args: &[&str]) -> bool {
    let Some(mut rest) = args.strip_prefix(&BLAME[..]) else {
        return false;
    };
    while let ["-L", lines, after @ ..] = rest {
        let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        let ends = lines.split_once(',');
        if !ends.is_some_and(|(start, end)| is_number(start) && is_number(end)) {
            return false;
        }
        rest = after;
    }
    match rest {
        ["--", _] => true,
        [commit, "--", _] => CommitId::new(commit).is_some(),
        _ => false,
    }
}

/// Whether a command lists the objects of a path in the history of a commit, with those that are not here. It says what a
/// blame in a partial clone lacks, and nothing else lists the objects of the user's repository.
fn lists_missing(args: &[&str]) -> bool {
    match args {
        ["rev-list", "--objects", "--missing=print", commit, "--", _] => {
            CommitId::new(commit).is_some()
        }
        _ => false,
    }
}

/// How the files that each commit on standard input changes are listed for `resolve` (ARCHITECTURE sections 5.7 and 7.1).
/// `diff-tree` reads the index, and with it the program or the daemon that `core.fsmonitor` asks for.
const CHANGED_FILES: [&str; 9] = [
    "-c",
    "core.fsmonitor=false",
    "diff-tree",
    "--stdin",
    "--root",
    "-r",
    "-z",
    "--no-renames",
    "--ignore-submodules=none",
];

/// How the patches of the commits on standard input are made for `patch-id`. `patch-id` counts the lines of a change by
/// their first character, which `diff.suppressBlankEmpty` takes from an empty one.
const PATCHES: [&str; 14] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "diff.suppressBlankEmpty=false",
    "diff-tree",
    "--stdin",
    "--root",
    "-r",
    "-p",
    "--no-ext-diff",
    "--no-textconv",
    "--no-renames",
    "--full-index",
    "--ignore-submodules=none",
];

/// How the files and directories of the top directory that each commit on standard input changes are listed for `stats`. The
/// letter before each name tells a name from the ID of a commit.
const TOP_PATHS: [&str; 9] = [
    "-c",
    "core.fsmonitor=false",
    "diff-tree",
    "--stdin",
    "--root",
    "-z",
    "--name-status",
    "--no-renames",
    "--ignore-submodules=none",
];

/// Whether a command compares many commits in one of these forms.
fn compares_commits(args: &[&str]) -> bool {
    args == CHANGED_FILES || args == PATCHES || args == TOP_PATHS
}

/// Whether a command is one of those without the settings that belong to it, or makes the patches of many commits in another
/// way.
fn compares_without_settings(args: &[&str]) -> bool {
    let has = |option| args.contains(&option);
    let makes_patches = args.first() == Some(&"diff-tree") && has("--stdin") && has("-p");
    makes_patches || CHANGED_FILES.ends_with(args) || TOP_PATHS.ends_with(args)
}

/// Options with which some of those commands run programs that the configuration of the repository names.
const RUN_PROGRAMS: [&str; 3] = ["--textconv", "--ext-diff", "--filters"];

/// The subcommands that write to the store. A new one has to be added here before it is used.
pub const STORE_WRITERS: [&str; 5] = [
    "fast-import",
    "gc",
    "hash-object",
    "index-pack",
    "update-ref",
];

/// The commands on the store that also see the objects of the code repository. They only read, and nothing but these exact
/// arguments sees both. The first three are to copy what a fetch left out because it is there.
pub(crate) const LIST_FROM_BOTH: [&str; 7] = [
    "-c",
    "core.commitGraph=false",
    "rev-list",
    "--objects",
    "--no-object-names",
    "--missing=print",
    "--stdin",
];
/// The kind and the size of each object.
pub(crate) const MEASURE_FROM_BOTH: [&str; 2] =
    ["cat-file", "--batch-check=%(objecttype) %(objectsize)"];
/// A pack of the objects that standard input names.
pub(crate) const PACK_FROM_BOTH: [&str; 3] = ["pack-objects", "--stdout", "-q"];
/// How the lines that each commit on standard input adds are printed for `export`: without the lines around them. On the store
/// Git reads no attribute and no setting that the user or a commit has, so what a file holds alone says whether it is binary
/// (DECISIONS D97). The first setting is for the attributes of the user, which Git reads without any configuration too. The
/// other is for those of a commit, which some versions read in a repository without a worktree.
const ADDED_LINES: [&str; 23] = [
    "-c",
    "core.attributesFile=/dev/null",
    "-c",
    "attr.tree=",
    "diff-tree",
    "--stdin",
    "--root",
    "-r",
    "-p",
    "--unified=0",
    "--inter-hunk-context=0",
    "--find-renames=50%",
    "-l1000",
    "--diff-algorithm=myers",
    "--indent-heuristic",
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--no-relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--submodule=short",
    "--ignore-submodules=none",
];

/// Where a pack goes in the directory of a run that signs, from the store, in which the command runs.
const PACK_IN_OWN: [&str; 2] = ["../signing/", "/pack/pack"];

/// A command on the store whose objects are in the directory of a run that signs (ARCHITECTURE section 5.5, "Signing").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InOwn {
    /// It copies objects of the store there, and writes nothing else.
    Copy(Run),
    /// It reads a commit that only this directory has.
    Read(Run),
}

/// Copies the objects that standard input names into the directory of a run.
pub(crate) fn copy_to(run: Run) -> [String; 3] {
    let [start, end] = PACK_IN_OWN;
    let pack = format!("{start}{}{end}", run.name());
    ["pack-objects".to_string(), "-q".to_string(), pack]
}

/// Prints a commit that is in the directory of a run.
pub(crate) fn read_in(run: Run, commit: &CommitId) -> [String; 5] {
    let place = place(run);
    ["-c", &place, "cat-file", "commit", commit.as_str()].map(str::to_string)
}

/// Which of those two this is, if it is one.
pub(crate) fn in_own(args: &[&str]) -> Option<InOwn> {
    match args {
        ["pack-objects", "-q", pack] => {
            let [start, end] = PACK_IN_OWN;
            let run = pack.strip_prefix(start)?.strip_suffix(end)?;
            Run::parse(run).map(InOwn::Copy)
        }
        ["-c", place, "cat-file", "commit", commit] => {
            CommitId::new(commit)?;
            parse_place(place).map(InOwn::Read)
        }
        _ => None,
    }
}

/// Whether a command on the store is one that sees the objects of both repositories.
pub(crate) fn sees_both(args: &[&str]) -> bool {
    args == LIST_FROM_BOTH
        || args == MEASURE_FROM_BOTH
        || args == PACK_FROM_BOTH
        || args == ADDED_LINES
}

/// Which transport command this is, if it is one.
pub(crate) fn transport(repo: Repo, args: &[&str]) -> Option<Operation> {
    let command = Command::parse(args).filter(|_| repo == Repo::Code);
    command.map(|command| command.operation())
}

/// How the signature of a commit is checked, before the ID of the commit. Without `--raw` Git leaves out what tells a
/// program that did not run from a signature that is refused.
pub(crate) const CHECK_SIGNATURE: [&str; 2] = ["verify-commit", "--raw"];

/// A command about the signature of a published commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OfSignature {
    /// It makes the signed commit, whose author and committer have this time, in the directory of this run.
    Make(Time, Run),
    /// It checks the signature of a commit.
    Check,
}

/// Which command about a signature this is, if it is one.
pub(crate) fn of_signature(repo: Repo, args: &[&str]) -> Option<OfSignature> {
    if repo != Repo::Code {
        return None;
    }
    let commit = match args.strip_prefix(&CHECK_SIGNATURE[..]) {
        Some([commit]) => CommitId::new(commit),
        _ => None,
    };
    match commit {
        Some(_) => Some(OfSignature::Check),
        None => ToSign::time_and_place(args).map(|(at, run)| OfSignature::Make(at, run)),
    }
}

/// True for a command that writes to the store. Options of Git itself can stand before the subcommand, so the word
/// counts wherever it is: a command that is given the lock for nothing only loses what it prints as errors.
pub(crate) fn writes(args: &[&str]) -> bool {
    args.iter().any(|arg| STORE_WRITERS.contains(arg))
}

/// Refuses a command on the user's repository that is not known to read only, but for the hooks and the remotes of
/// gitregister in its configuration, for the transport commands and for those about a signature. The subcommand comes first: no option of Git itself, such as `-c`, can
/// stand before it, unless the whole command is one that is built here or in the core.
pub(crate) fn check(repo: Repo, args: &[&str]) -> Result<(), HostError> {
    let command = args.first().copied().unwrap_or_default();
    if matches!(repo, Repo::Loose | Repo::Packs) {
        // Whatever else could write through the links.
        let reads = args == FACTS || args == CONTENT;
        return reads.then_some(()).ok_or(HostError::NotReading {
            command: command.to_string(),
        });
    }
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
    let lists_objects = |arg: &&str| command == "rev-list" && arg.starts_with("--objects");
    let is_refused = |arg: &&str| writes_a_file(arg) || runs_a_program(arg) || lists_objects(arg);
    if repo == Repo::Store
        || args == HOOK_PROBE
        || reads_reflog(args)
        || changes_own_hook(args)
        || sets_own_remote(args)
        || is_blame(args)
        || lists_missing(args)
        || compares_commits(args)
        || transport(repo, args).is_some()
        || of_signature(repo, args).is_some()
        || (reads && !args.iter().any(is_refused) && !compares_without_settings(args))
    {
        return Ok(());
    }
    Err(HostError::NotReading {
        command: command.to_string(),
    })
}
