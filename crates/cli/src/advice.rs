//! Failures in words that end with what to do next (REQ-INST-005).

use register_core::capture::Refusal;
use register_host::{HostError, Layout, StoreError};

use crate::config::ConfigError;
use crate::words::without_login;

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
        | StoreError::Busy => error.to_string(),
    }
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
