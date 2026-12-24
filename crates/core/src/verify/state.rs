//! The state file `verified`: the commit up to which the history of the local ledger was checked. It is a cache. Without
//! it all of the history is checked again.

use register_kernel::canonical::{self, Value};

use crate::capture::Captured;
use crate::drain::Parsed;
use crate::event::is_local_type;
use crate::ids::CommitId;

/// What a file that is a cache holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateFile<T> {
    /// What this version understands.
    Known(T),
    /// Something of a newer version, which is left where it is (FORMATS section 6).
    Newer,
    /// Nothing that any version wrote.
    Damaged,
}

/// The last commit whose history was checked and found good, with every one before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    pub commit: CommitId,
}

impl Verified {
    /// The canonical bytes of the file. There are always some: the kernel refuses no object of three short values.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let text = |text: &str| Value::Str(text.to_string());
        let members = [
            ("t", text("verified")),
            ("v", Value::Int(1)),
            ("commit", text(self.commit.as_str())),
        ];
        let members = members.map(|(key, value)| (key.to_string(), value));
        canonical::encode(&Value::Object(members.into())).ok()
    }

    /// What the bytes of the file say.
    pub fn parse(bytes: &[u8]) -> StateFile<Verified> {
        let read = |value: &Value| {
            let commit = CommitId::new(value.get("commit")?.as_str()?)?;
            let verified = Verified { commit };
            // A value has one encoding, so an unknown key shows here.
            (verified.encode().as_deref() == Some(bytes)).then_some(verified)
        };
        open(bytes, "verified", read)
    }
}

/// What the bytes of a file `captured/<session id>` say, as the drain reads them.
pub fn captured(bytes: &[u8]) -> StateFile<Captured> {
    match Captured::parse(bytes) {
        Some(Parsed::Known(captured)) => StateFile::Known(captured),
        Some(Parsed::Newer) => StateFile::Newer,
        None => StateFile::Damaged,
    }
}

/// Reads the envelope of a file of type `t` and version 1, and the rest with `read`.
fn open<T>(bytes: &[u8], t: &str, read: impl FnOnce(&Value) -> Option<T>) -> StateFile<T> {
    let Ok(value) = canonical::decode(bytes) else {
        return StateFile::Damaged;
    };
    let stated = value.get("t").and_then(Value::as_str);
    let version = value.get("v").and_then(Value::as_u64);
    match (stated, version) {
        (Some(stated), Some(1)) if stated == t => {
            read(&value).map_or(StateFile::Damaged, StateFile::Known)
        }
        (Some(stated), Some(version)) if version > 0 && is_local_type(stated) => StateFile::Newer,
        _ => StateFile::Damaged,
    }
}
