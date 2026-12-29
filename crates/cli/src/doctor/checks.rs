//! The checks: each a function from a fact to an outcome.

use std::fmt::Display;

use register_core::ledger::TreeProblem;
use register_host::{
    BadPacks, Damage, GitVersion, Holds, HostError, Layout, Leftover, Leftovers, Locked,
    OLDEST_GIT, ObjectFormat, ObjectKind, StoreError, Stranger, Unread,
};

use crate::advice;
use crate::shell;

/// What a check found out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Ok(String),
    Warn {
        found: String,
        fix: String,
    },
    Fail {
        found: String,
        fix: String,
    },
    /// The check could not be made, and why.
    Skip(String),
}

/// A line of the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: &'static str,
    pub outcome: Outcome,
}

/// The names of the checks, in the order in which they are printed.
pub const NAMES: [&str; 14] = [
    "git",
    "repository",
    "store",
    "permissions",
    "lock",
    "leftovers",
    "objects",
    "ledger",
    "binary",
    "git hooks",
    "hook program",
    "claude-code",
    "codex",
    "antigravity",
];

/// The name of the line that is there only for a person who has that program.
pub const GROK_BUILD: &str = "grok build";

/// The name of the line that is there only when it cannot be told whether published commits are to be signed.
pub const SIGNING: &str = "signing";

pub fn ok(found: impl Into<String>) -> Outcome {
    Outcome::Ok(found.into())
}

pub fn warn(found: impl Into<String>, fix: impl Into<String>) -> Outcome {
    let (found, fix) = (found.into(), fix.into());
    Outcome::Warn { found, fix }
}

pub fn fail(found: impl Into<String>, fix: impl Into<String>) -> Outcome {
    let (found, fix) = (found.into(), fix.into());
    Outcome::Fail { found, fix }
}

/// The outcome of a check whose fact could not be read.
pub fn unreadable(error: &impl Display) -> Outcome {
    fail(
        error.to_string(),
        "check the permissions of that path, and that its disk works",
    )
}

/// From here on Git reads `safe.directory` on the command line (DECISIONS D27).
const SAFE_DIRECTORY: GitVersion = GitVersion {
    major: 2,
    minor: 38,
};

/// From here on Git can be kept from fetching (ARCHITECTURE section 7.3).
const NO_LAZY_FETCH: GitVersion = GitVersion {
    major: 2,
    minor: 45,
};

pub fn git(version: &Result<GitVersion, HostError>) -> Outcome {
    let version = match version {
        Ok(version) => *version,
        Err(HostError::ProgramNotFound { .. } | HostError::GitNotFound) => {
            return fail(
                "there is no git on PATH",
                format!("install Git {OLDEST_GIT} or later, or add it to PATH"),
            );
        }
        Err(HostError::GitVersionUnknown) => {
            return fail(
                "'git version' does not print a version",
                "check which git is first on PATH",
            );
        }
        Err(error) => return fail(error.to_string(), "check which git is first on PATH"),
    };
    let update = format!("install Git {NO_LAZY_FETCH} or later");
    if version < OLDEST_GIT {
        fail(
            format!("Git {version} is older than {OLDEST_GIT}, the oldest that works"),
            format!("install Git {OLDEST_GIT} or later"),
        )
    } else if version < SAFE_DIRECTORY {
        warn(
            format!(
                "Git {version} can refuse a register that another user owns, and skips commits of a partial clone"
            ),
            update,
        )
    } else if version < NO_LAZY_FETCH {
        warn(
            format!("with Git {version}, commits of a partial clone are skipped"),
            update,
        )
    } else {
        ok(format!("Git {version}"))
    }
}

pub fn repository(layout: &Result<Layout, HostError>) -> Outcome {
    match layout {
        Ok(layout) => ok(layout.common_dir.clone()),
        Err(HostError::NotARepository { directory }) => fail(
            format!("{directory:?} is not in a Git repository"),
            "change to a repository, or run 'git init'",
        ),
        Err(HostError::NotTrusted { directory }) => fail(
            format!(
                "Git does not use the repository of {directory:?}, because another user owns it"
            ),
            "if you trust it: git config --global --add safe.directory <its directory>",
        ),
        Err(HostError::UnsupportedPath { directory }) => fail(
            format!("the path of the repository of {directory:?} has a line break or is not UTF-8"),
            "move the repository to another path",
        ),
        Err(error) => fail(
            error.to_string(),
            "check that 'git rev-parse --git-dir' works in this directory",
        ),
    }
}

/// What is under the name of the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreFact {
    Absent,
    /// What the Git of a drain made again after somebody deleted the register.
    Pieces,
    /// A directory that Git does not take for a repository.
    NotARepository,
    Repository {
        is_bare: bool,
        /// As Git names it.
        object_format: String,
        /// Whether the ledger has a `format` that this version does not know.
        has_newer_format: bool,
    },
}

/// `init` is the command that creates a store and leaves the hooks as they are.
pub fn store(
    fact: &Result<StoreFact, HostError>,
    layout: &Layout,
    init: &str,
    program: &str,
) -> Outcome {
    let path = layout.store();
    let expected = layout.object_format.as_str();
    let replace = format!("move {path:?} to another place, then run '{init}'");
    match fact {
        Err(error) => unreadable(error),
        Ok(StoreFact::Absent) => warn(
            "there is no register yet, so nothing is recorded here",
            init,
        ),
        // The words of `place::in_the_way`, which stops `init` and `share` there.
        Ok(StoreFact::Pieces) => fail(
            format!("what is left of a deleted register is in the way, in {path:?}"),
            format!("'{program} uninstall --delete-data' removes it; then run '{program} init'"),
        ),
        Ok(StoreFact::NotARepository) => fail(format!("{path:?} is not a Git repository"), replace),
        Ok(StoreFact::Repository { is_bare: false, .. }) => {
            fail(format!("{path:?} is not a bare repository"), replace)
        }
        Ok(StoreFact::Repository { object_format, .. }) if object_format != expected => fail(
            format!(
                "the register has {object_format} object names and this repository has {expected}"
            ),
            replace,
        ),
        Ok(StoreFact::Repository {
            has_newer_format: true,
            ..
        }) => fail(
            "the ledger has a format that this version does not know",
            "update gitregister",
        ),
        Ok(StoreFact::Repository { .. }) => ok(format!("{path} ({expected})")),
    }
}

/// The outcome of `store` when one of the register's own names is a symbolic link.
pub fn link(path: &str, init: &str) -> Outcome {
    fail(
        format!("{path:?} is a symbolic link, and the register is never used through one"),
        format!(
            "look at where it leads, remove the link if you did not make it, then run '{init}'"
        ),
    )
}

/// `fact` is none when there is no such directory.
pub fn permissions(fact: &Result<Option<u32>, HostError>, layout: &Layout) -> Outcome {
    match fact {
        Err(HostError::Io {
            kind: std::io::ErrorKind::Unsupported,
            ..
        }) => Outcome::Skip("this system has no permission bits".to_string()),
        Err(error) => unreadable(error),
        Ok(None) => Outcome::Skip("there is no register yet".to_string()),
        Ok(Some(mode)) if mode & 0o077 == 0 => ok("only you can read the register"),
        Ok(Some(mode)) => warn(
            format!(
                "others can read or change the register (mode {:04o})",
                mode & 0o7777
            ),
            format!(
                "chmod go-rwx {}",
                shell::quoted(layout.register().as_bytes())
            ),
        ),
    }
}

/// Something that is no regular file, where a command puts the file with which it says that it waits for the lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoSign {
    pub path: String,
    /// What is there.
    pub what: &'static str,
}

/// `fact` is none when there is no lock file.
pub fn lock(fact: &Result<Option<Locked>, HostError>, no_sign: Option<&NoSign>) -> Outcome {
    match (of_lock(fact), no_sign) {
        // The lock itself is in order (ARCHITECTURE section 7.2).
        (Outcome::Ok(state), Some(NoSign { path, what })) => warn(
            format!(
                "{state}; {path:?} is {what}, so a command that waits for the lock cannot say so, and drains can go before it"
            ),
            format!("move {path:?} to another place; a command that waits makes the file again"),
        ),
        (outcome, _) => outcome,
    }
}

fn of_lock(fact: &Result<Option<Locked>, HostError>) -> Outcome {
    match fact {
        Err(
            error @ HostError::Io {
                operation: "lock", ..
            },
        ) => fail(
            format!("the lock cannot be taken, and nothing is recorded until it can: {error}"),
            "try again; if it stays, check the permissions of that path, the disk, and that its filesystem has locks to give",
        ),
        Err(error) => unreadable(error),
        Ok(None) => ok("not used yet"),
        Ok(Some(Locked::Held)) => ok("free"),
        Ok(Some(Locked::Busy)) => ok("held right now by another gitregister"),
        Ok(Some(Locked::Unsupported)) => warn(
            "this filesystem has no locks; two commands at once are safe but do some work twice",
            "keep the repository on a local disk",
        ),
    }
}

/// What was found in the store that nothing of the register needs.
pub struct Left {
    pub leftovers: Leftovers,
    /// The refs that are not the register's, and the copies of those of remotes.
    pub strangers: Vec<Stranger>,
    /// The names of those that lead to something that cannot be read.
    pub leads_to_lost: Vec<Vec<u8>>,
}

/// What interrupted writes left in the store. The next write removes it, except for locks of Git on a filesystem
/// without locks (DECISIONS D35). The fact has the refs too that gitregister did not make: of those that are a disorder `repair`
/// says how they go (DECISIONS D101). Of the others it is said that they do no harm when everything that a ref needs `is_whole`.
pub fn leftovers(
    fact: &Result<Left, StoreError>,
    damaged: &Result<Vec<String>, StoreError>,
    is_whole: bool,
    lock: &Result<Option<Locked>, HostError>,
    layout: &Layout,
    program: &str,
) -> Outcome {
    let fact = match fact {
        Err(error) => return unreadable(error),
        Ok(fact) => fact,
    };
    let left = &fact.leftovers;
    if let Some(found) = disorder(fact) {
        return fail(found, format!("{program} repair"));
    }
    let alone = format!(
        "when no other gitregister or Git is at work here: {program} repair --nothing-running"
    );
    let damaged = match damaged {
        Err(error) => return unreadable(error),
        Ok(damaged) => damaged,
    };
    let of = |kinds: &[Leftover]| kinds.iter().map(|kind| left.of(*kind)).sum::<usize>();
    let refs = of(&[Leftover::TemporaryRef]);
    let locks = of(&[
        Leftover::RefLock,
        Leftover::PackedRefsLock,
        Leftover::GcPid,
        Leftover::GcLock,
        Leftover::ConfigLock,
    ]);
    let crash_reports = of(&[Leftover::CrashReport]);
    let files = of(&[
        Leftover::UnfinishedPack,
        Leftover::PackWithoutIndex,
        Leftover::UnfinishedObject,
        Leftover::Keep,
    ]);
    let signatures = of(&[Leftover::Signature]);
    let strange = match of(&[Leftover::StrangeRef]) {
        0 => String::new(),
        strange => format!(
            "; {strange} refs under refs/register/tmp/ that this version did not make{}",
            if is_whole { ", which do no harm" } else { "" }
        ),
    };
    if refs + locks + crash_reports + files + signatures + damaged.len() == 0 {
        return ok(format!("none{strange}"));
    }
    let mut named = named(left, layout);
    named.push_str(&no_objects(damaged, layout));
    let found = format!(
        "from an interrupted write, or from one that is running: {refs} temporary refs, {locks} locks, {crash_reports} crash reports, {files} unfinished files, {signatures} unfinished signatures{named}"
    );
    if left.of(Leftover::ConfigLock) != 0 {
        warn(format!("{found}{strange}"), alone)
    } else if locks > 0 && *lock == Ok(Some(Locked::Unsupported)) {
        warn(
            format!("{found}; without locks no write removes the locks{strange}"),
            alone,
        )
    } else {
        warn(format!("{found}{strange}"), format!("{program} repair"))
    }
}

/// The first of the refs that Git cannot write one of the register beside, or else of those beside which it cannot pack. `repair`
/// names every one of them.
fn disorder(left: &Left) -> Option<String> {
    let told = |refs: &[&Stranger], what: &str| {
        let first = refs.first()?;
        let first = match first.name == b"HEAD" {
            true => "the HEAD of the store".to_string(),
            false => format!("the ref {}", shell::shown(&first.name)),
        };
        let others = match refs.len() {
            1 => String::new(),
            count => format!(" (and {} more)", count.saturating_sub(1)),
        };
        Some(format!("{first}{others} {what}"))
    };
    let strangers = left.strangers.iter();
    let (in_the_way, others): (Vec<&Stranger>, Vec<&Stranger>) =
        strangers.partition(|stranger| stranger.is_in_the_way);
    let (lost, others): (Vec<&Stranger>, Vec<&Stranger>) = others
        .into_iter()
        .partition(|stranger| left.leads_to_lost.contains(&stranger.name));
    let of = |holds: Holds| {
        let others = others.iter().copied();
        let refs = others.filter(move |stranger| stranger.holds == holds);
        refs.collect::<Vec<&Stranger>>()
    };
    let kinds = [
        (
            in_the_way,
            "is in the way of one of the register, which Git cannot write until it is gone",
        ),
        (
            lost,
            "leads to an object that is missing or damaged, so no `git gc` gets through",
        ),
        (
            of(Holds::Nothing),
            "holds no object ID, so no `git gc` gets through",
        ),
        (
            of(Holds::BadName),
            "has a name that Git does not take for one, so no `git gc` gets through",
        ),
    ];
    let mut kinds = kinds.iter().filter(|(refs, _)| !refs.is_empty());
    let (refs, what) = kinds.next()?;
    let found = told(refs, what)?;
    Some(match kinds.map(|(refs, _)| refs.len()).sum::<usize>() {
        0 => found,
        1 => format!("{found}; 1 more ref is not in order"),
        others => format!("{found}; {others} more refs are not in order"),
    })
}

/// What no write removes and a person has to know of (DECISIONS D76, D80): a pack without its index, and the file that it waits
/// for.
fn named(left: &Leftovers, layout: &Layout) -> String {
    let path = |kind| {
        let path = left.first(kind)?;
        Some(format!("{:?}", format!("{}/{path}", layout.store())))
    };
    let mut named = String::new();
    if let Some(pack) = path(Leftover::PackWithoutIndex) {
        let others = match left.of(Leftover::PackWithoutIndex) {
            0 | 1 => String::new(),
            count => format!(" (and {} more)", count.saturating_sub(1)),
        };
        named.push_str(&format!(
            "; the pack {pack}{others} has no index, so nobody can read it"
        ));
    }
    if let Some(file) = path(Leftover::ConfigLock) {
        named.push_str(&format!("; the file {file} is of a configuration change"));
    }
    // Git makes the one from the other.
    if let Some(file) = path(Leftover::GcLock).or_else(|| path(Leftover::GcPid)) {
        named.push_str(&format!(
            "; the file {file} is of a `git gc` that is at work or was interrupted"
        ));
    }
    named
}

/// The first file of a single object in which Git finds none, beside which Git may not pack the store (DECISIONS D96, point 7).
fn no_objects(damaged: &[String], layout: &Layout) -> String {
    let Some(first) = damaged.first() else {
        return String::new();
    };
    let first = format!("{}/{first}", layout.store());
    let others = match damaged.len() {
        1 => String::new(),
        count => format!(" (and {} more)", count.saturating_sub(1)),
    };
    format!("; the file {first:?}{others} is damaged: Git finds no object in it")
}

/// How many loose objects Git's own `gc --auto` leaves alone, as files in one of the 256 directories: it divides its
/// limit of 6,700 by 256 and rounds up.
const LOOSE_IN_ONE: usize = 27;

/// `in_one` is the number of loose objects in the directory `17`. A pack that is damaged, or its index, is said in the words of
/// `repair`. Why anything else cannot be read `verify` and `repair` say.
pub fn objects(
    in_one: &Result<usize, HostError>,
    unread: Option<&Unread>,
    packs: &BadPacks,
    layout: &Layout,
    program: &str,
) -> Outcome {
    let objects = unread.into_iter().flat_map(|unread| &unread.objects);
    let with_file = objects.filter(|object| object.file.is_some());
    let with_file = with_file.map(|object| object.id.clone()).collect();
    let packs = advice::of_bad_packs(packs, &with_file, layout, program);
    if let Some((found, fix)) = packs.first() {
        let others = match packs.len() {
            1 => String::new(),
            count => format!(" (and {} more like it)", count.saturating_sub(1)),
        };
        return warn(format!("{found}{others}"), fix);
    }
    match in_one {
        Err(error) => unreadable(error),
        Ok(in_one) if *in_one <= LOOSE_IN_ONE => ok("packed well enough"),
        Ok(in_one) => warn(
            format!(
                "about {} objects are not packed, which makes commands slow",
                in_one.saturating_mul(256)
            ),
            format!("{program} repair"),
        ),
    }
}

/// The names of a loose object's file: the ID without its first two digits.
pub fn is_loose_object(name: &str, format: ObjectFormat) -> bool {
    let digits = match format {
        ObjectFormat::Sha1 => 38,
        ObjectFormat::Sha256 => 62,
    };
    let is_hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    name.len() == digits && name.bytes().all(is_hex)
}

/// Whether the ledger has a `format` that this version does not know.
pub fn is_newer(error: &StoreError) -> bool {
    let StoreError::Ledger { error, .. } = error else {
        return false;
    };
    error.problem == TreeProblem::BadFormat
}

/// The fact is whether there is a ledger.
pub fn ledger(fact: &Result<bool, StoreError>, program: &str) -> Outcome {
    let found = match fact {
        Ok(true) => return ok("readable"),
        Ok(false) => return ok("nothing is recorded yet"),
        Err(error) if is_newer(error) => {
            return Outcome::Skip("its format is not known to this version".to_string());
        }
        Err(StoreError::Damaged { name, id, damage }) => {
            let id = id.as_ref().map_or(String::new(), |id| format!(" ({id})"));
            let what = match damage {
                Damage::Unreadable => "is not a readable ref",
                Damage::Missing => "is missing",
                Damage::Kind { found, .. } => match found {
                    ObjectKind::Commit => "is a commit, which does not belong there",
                    ObjectKind::Tree => "is a tree and not a commit",
                    ObjectKind::Blob => "is a blob and not a commit",
                    ObjectKind::Tag => "is a tag and not a commit",
                },
            };
            format!("{name}{id} {what}")
        }
        Err(error) => error.to_string(),
    };
    fail(found, format!("{program} verify"))
}

/// A setting that is no boolean, and the file that has it. The value is not repeated.
pub fn signing(key: &str, file: Option<&str>) -> Outcome {
    let place = file.map_or(String::new(), |file| format!(" in {file}"));
    fail(
        format!(
            "{key}{place} is neither true nor false, so it cannot be told whether to sign, and sync sends nothing"
        ),
        format!(
            "correct or remove it there; git config --show-origin --get-all {key} shows each place that has it"
        ),
    )
}

/// What answers to the name `git-register`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinaryFact {
    NotFound,
    /// A program that is not this version of gitregister.
    Other,
    This,
}

pub fn binary(fact: &BinaryFact) -> Outcome {
    let fix = "put a link with the name git-register to this gitregister into a directory at the start of PATH";
    match fact {
        BinaryFact::This => ok("'git register' runs this version"),
        BinaryFact::NotFound => warn(
            "'git register' does not work: there is no git-register on PATH",
            fix,
        ),
        BinaryFact::Other => warn(
            "'git register' runs another program, or another version of this one",
            fix,
        ),
    }
}
