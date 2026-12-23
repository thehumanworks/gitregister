//! Failures in words that end with what to do next (REQ-INST-005).

use register_host::{HostError, StoreError};

/// The words for a failure of the machine. `program` is the name that this program was called by.
pub fn of_host(error: &HostError, program: &str) -> String {
    let next = match error {
        // These name another command of this program, or say it all.
        HostError::NoStore => {
            return format!("this repository has no register yet. Run '{program} init'.");
        }
        HostError::GitNotFound
        | HostError::GitTooOld(_)
        | HostError::GitVersionUnknown
        | HostError::NotARepository { .. }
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
            format!("Run '{program} doctor' to check the register.")
        }
    };
    format!("{error} {next}")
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
            format!("{error}. Run '{program} doctor' to check the register.")
        }
        StoreError::Unexpected { .. }
        | StoreError::Damaged { .. }
        | StoreError::Conflict { .. }
        | StoreError::NotAnAddition { .. }
        | StoreError::Busy => error.to_string(),
    }
}
