//! What is searched for in a transcript, and a name for it.

use register_kernel::sha256::hex_digest;

use crate::detect::{Custom, CustomError};

/// The rules of redaction: the built-in detectors and the secrets that the user names. Two that are equal find the same, also
/// where the user names secrets: they are compared as they are, in memory.
#[derive(Debug, PartialEq, Eq)]
pub struct Rules {
    custom: Custom,
    digest: Option<String>,
}

impl Rules {
    /// The built-in detectors of the program version `program` with the literals and the environment values of the
    /// user (DETECTORS section 4).
    pub fn new(
        literals: &[String],
        env_values: &[String],
        program: &str,
    ) -> Result<Rules, CustomError> {
        let custom = Custom::new(literals, env_values)?;
        let is_built_in = literals.is_empty() && env_values.is_empty();
        let digest =
            is_built_in.then(|| hex_digest(format!("gitregister redaction {program}").as_bytes()));
        Ok(Rules { custom, digest })
    }

    /// The secrets that the user names.
    pub fn custom(&self) -> &Custom {
        &self.custom
    }

    /// A name for the rules: two that are equal find the same. There is none when the user named secrets, because a
    /// digest of a short secret on the disk lets somebody guess it.
    pub fn digest(&self) -> Option<&str> {
        self.digest.as_deref()
    }
}
