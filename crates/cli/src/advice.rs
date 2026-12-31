//! Failures in words that end with what to do next (REQ-INST-005).

use std::collections::BTreeSet;

use register_core::capture::Refusal;
use register_core::sync::cut_words;
use register_host::{BadPacks, HostError, Layout, StoreError};

use crate::config::ConfigError;
use crate::words::{things, without_login};

/// The words for a failure of the machine. `program` is the name that this program was called by.
pub fn of_host(error: &HostError, program: &str) -> String {
    let next = match error {
        // These name another command of this program, or say it all.
        HostError::NoStore => {
            return format!("this repository has no register yet. Run '{program} init'.");
        }
        // The host quotes a command as Markdown does, and this program in one way everywhere.
        HostError::NotARepository { directory } => {
            return format!(
                "{directory:?} is not in a Git repository. Run the command inside one, or run 'git init' first."
            );
        }
        HostError::GitNotFound
        | HostError::GitTooOld(_)
        | HostError::GitVersionUnknown
        | HostError::NotTrusted { .. }
        | HostError::UnsupportedPath { .. }
        | HostError::GitFailed { .. }
        | HostError::NotReading { .. }
        | HostError::ProgramNotFound { .. }
        | HostError::Killed { .. } => return error.to_string(),
        HostError::Io { operation:"wait for", path,kind:std::io::ErrorKind::TimedOut,.. } if path=="git fetch"=> {
            return "git fetch timed out. Check the connection to the remote, then run the command again.".to_string();
        }
        HostError::Io { .. } => {
            "Check that it is there, its permissions and the free space on its disk, then run the command again."
                .to_string()
        }
        HostError::OutputTooLarge { .. }
        | HostError::FileTooLarge { .. }
        | HostError::NotAFile { .. }
        | HostError::TooManyEntries { .. } => {
            check_register(program)
        }
    };
    format!("{} {next}", without_login_in(error))
}

/// A failure without the login of a URL that somebody typed where a path is meant (REQ-NFR-006).
pub fn without_login_in(error: &HostError) -> HostError {
    let mut error = error.clone();
    if let HostError::Io { path, .. }
    | HostError::FileTooLarge { path, .. }
    | HostError::NotAFile { path }
    | HostError::TooManyEntries { path, .. } = &mut error
    {
        *path = without_login(path);
    }
    error
}

/// The words for a failure of the store.
pub fn of_store(error: &StoreError, program: &str) -> String {
    match error {
        // The person's own repository has nothing to do with it, and `git fsck` there finds nothing.
        StoreError::Host(HostError::GitFailed { operation, status }) => format!(
            "`git {operation}` failed with status {status} in the store of the register. Run '{program} repair', which says what is wrong there, if anything is."
        ),
        StoreError::Host(error) => of_host(error, program),
        StoreError::TooLarge { .. }
        | StoreError::Ledger { .. }
        | StoreError::Session { .. }
        | StoreError::SessionCommit { .. } => {
            let error = error.to_string();
            let error = error.trim_end_matches('.');
            format!("{error}. {}", check_register(program))
        }
        StoreError::Unexpected { .. }
        | StoreError::Damaged { .. }
        | StoreError::Conflict { .. }
        | StoreError::NotAnAddition { .. }
        | StoreError::LockedByGit { .. }
        | StoreError::PackWithoutIndex { .. }
        | StoreError::PackWaits { .. }
        | StoreError::GcAtWork { .. }
        | StoreError::Busy => error.for_program(program).to_string(),
    }
}

/// What is wrong with each pack that has the only copy of an object, a damaged one, and with each index that is not that of its pack,
/// and what to do about it. `with_file` has the objects with a damaged file of their own, which comes first.
pub fn of_bad_packs(
    bad: &BadPacks,
    with_file: &BTreeSet<String>,
    layout: &Layout,
    program: &str,
) -> Vec<(String, String)> {
    let path = |path: &str| format!("{}/{path}", layout.store());
    let packs = bad.packs.iter().filter_map(|(pack, objects)| {
        let objects = objects.difference(with_file).count() as u64;
        (objects > 0).then(|| of_damaged_pack(&path(pack), objects, program))
    });
    let indexes = bad.indexes.iter();
    let indexes = indexes.map(|index| of_damaged_index(&path(index), program));
    let undecided = bad.undecided.iter();
    let undecided = undecided.map(|(index, said)| of_undecided(&path(index), said, program));
    packs.chain(indexes).chain(undecided).collect()
}

/// Neither a deleted ref of a session nor an import helps: Git takes what it finds in the pack for the object. Nor is the pack to go,
/// which can have everything else.
fn of_damaged_pack(path: &str, objects: u64, program: &str) -> (String, String) {
    let objects = things(objects, "object");
    let what = format!(
        "the pack {path:?} is damaged: Git finds {objects} in it that a ref of the store or its `HEAD` needs and cannot read, and no whole copy is in the store"
    );
    let advice = format!(
        "keep that pack, and delete no ref of a session because of it: whatever Git can still read in it is read as before, so another session is affected only when it or the ledger needs what is damaged; to import again does not help, because Git takes the damaged copy for the object; a whole copy of that pack, from a backup of the store, puts it right when it is put in its place; then run '{program} repair' again"
    );
    (what, advice)
}

/// The pack itself can be whole.
fn of_damaged_index(path: &str, program: &str) -> (String, String) {
    let what = format!(
        "{path:?}, the index of a pack, is damaged: Git reads nothing of that pack or not all of it, and what is not found can be in it"
    );
    let advice = format!(
        "delete no ref because of it; {}",
        to_move_index(path, program)
    );
    (what, advice)
}

/// Memory can have been short. Whoever moves the index out hears of the pack alone next time.
fn of_undecided(path: &str, said: &str, program: &str) -> (String, String) {
    let because = match said {
        "" => "Git did not say why it ended".to_string(),
        said => format!("Git ended with: {}", cut_words(said)),
    };
    let what = format!(
        "it was not found out whether {path:?}, the index of a pack, or the pack is damaged ({because}), and what is not found can be in it"
    );
    let advice = format!(
        "delete no ref because of it; see that there is room in memory and on the disk, then run this again; if it stays, {}; when it cannot make one, copy that index back",
        to_move_index(path, program)
    );
    (what, advice)
}

fn to_move_index(path: &str, program: &str) -> String {
    format!(
        "move {path:?} out of the store, keep it, and run '{program} repair' again, which makes it anew"
    )
}

/// The words for a store whose content cannot be told: what is damaged, and that `doctor` looks closer.
pub fn of_unreadable_store(error: &StoreError, layout: &Layout, program: &str) -> String {
    let what = match error {
        // The store is the only repository that Git was asked about.
        StoreError::Host(HostError::GitFailed { operation, status }) => format!(
            "the register is damaged: 'git {operation}' failed with status {status} in {:?}.",
            layout.store()
        ),
        StoreError::Damaged { .. } => {
            let error = error.to_string();
            // `doctor` is what says whether and how it can be repaired.
            let end = error.rfind(" Run ").unwrap_or(error.len());
            error.get(..end).unwrap_or_default().to_string()
        }
        error => return of_store(error, program),
    };
    format!("{what} {}", check_register(program))
}

/// The words for a store that is no repository at all.
pub fn of_broken_store(layout: &Layout, program: &str) -> String {
    format!(
        "the register is damaged: {:?} is not a Git repository. {}",
        layout.store(),
        check_register(program)
    )
}

fn check_register(program: &str) -> String {
    format!("Run '{program} doctor' to check the register.")
}

/// The words for one of the register's own directories or files that is a symbolic link.
pub fn of_link(path: &str) -> String {
    format!(
        "{path:?} is a symbolic link, and the register is never used through one. Nothing was changed. Look at where it leads, remove the link if you did not make it, then run the command again."
    )
}

/// The words for the state of a remote that belongs to a name with the same letters in another case.
pub fn of_other_name(path: &str, remote: &str) -> String {
    format!(
        "{path:?} belongs to a name that differs from '{remote}' only in the case of its letters, and this file system does not tell the two apart. Nothing was changed. Rename the directory to '{remote}' when it is the same remote, or remove it when it is not, then run the command again: what the store has under that name goes with it."
    )
}

/// The words for a configuration that cannot be used.
pub fn of_config(error: &ConfigError, program: &str) -> String {
    match error {
        ConfigError::Host(error) => of_host(error, program),
        ConfigError::Unusable { key, problem } => format!(
            "{problem}. Run 'git config --show-origin --get-all {key}' to see where it is set, and correct it there."
        ),
    }
}

/// The words for a transcript that is not taken.
pub fn of_refusal(refusal: &Refusal) -> String {
    format!("{refusal}.")
}

/// The words for variables whose values cannot be searched for, if there are any.
pub fn of_skipped(names: &[String]) -> Option<String> {
    let names = names.join(", ");
    (!names.is_empty()).then(|| {
        format!(
            "Not looked for: the value of {names} (register.redact.env), because it is shorter than 4 bytes, longer than 1024, or part of a marker."
        )
    })
}
