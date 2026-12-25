//! The ledger commit that was last accepted from a remote, in the state file `remotes/<remote>/trusted` (REQ-LEDGER-005).

use super::file::{self, FileError, Parsed, field, text};
use crate::ids::{CommitId, Time};

/// The type of the state file.
const TYPE: &str = "trusted";

/// What the state file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trusted {
    /// When it was accepted.
    pub at: Time,
    pub commit: CommitId,
}

impl Trusted {
    /// Reads the bytes of a state file.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<Trusted>, FileError> {
        let Some(value) = file::read(bytes, TYPE)? else {
            return Ok(Parsed::Newer);
        };
        let commit = field(&value, "commit", |commit| CommitId::new(commit.as_str()?))?;
        let at = file::at(&value)?;
        let trusted = Trusted { at, commit };
        // A value has one encoding, so an unknown key shows here.
        if trusted.encode()? != bytes {
            return Err(FileError::NotExact);
        }
        Ok(Parsed::Known(trusted))
    }

    /// The bytes of the state file.
    pub fn encode(&self) -> Result<Vec<u8>, FileError> {
        file::write(TYPE, self.at, [("commit", text(self.commit.as_str()))])
    }
}
