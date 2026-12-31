//! The state file `since`: when `init` first made the register here (FORMATS section 6). It is written once. Without it, and
//! with one that is damaged or of a newer version, that time is not known.

use register_kernel::canonical::Value;
use register_kernel::limits::MAX_CANONICAL_BYTES;

use super::state::{self, Parsed, State, StateError, field};
use crate::ids::Time;

/// When the register was made: what a scan goes back to unless it is told otherwise (ARCHITECTURE section 5.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Since {
    pub at: Time,
}

impl Since {
    /// The bytes of the file.
    pub fn encode(&self) -> Option<Vec<u8>> {
        state::encode(self)
    }

    /// What the bytes of the file say.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<Since>, StateError> {
        state::parse(bytes)
    }
}

impl State for Since {
    const TYPE: &'static str = "since";
    const MAX_BYTES: usize = MAX_CANONICAL_BYTES;

    fn fields(&self) -> Vec<(&'static str, Value)> {
        vec![("at", Value::Int(self.at.seconds()))]
    }

    fn read(value: &Value) -> Result<Since, StateError> {
        let at = field(value, "at", |at| Time::new(at.as_u64()?))?;
        Ok(Since { at })
    }
}
