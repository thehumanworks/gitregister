//! The state file `verified`: the commit up to which the history of the local ledger was checked, and the published
//! commits whose signatures were accepted. It is a cache. Without it everything is checked again.

use std::collections::{BTreeMap, BTreeSet};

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

/// What an earlier check found good.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    /// The last commit of the local ledger that was checked, with every one before it.
    pub commit: CommitId,
    /// The ledger commits of remotes whose signatures were accepted, with those of every commit before them: at most one
    /// for each remote.
    pub signed: BTreeSet<CommitId>,
}

/// The keys of the file.
const KEYS: [&str; 4] = ["commit", "signed", "t", "v"];

impl Verified {
    /// The canonical bytes of the file. There are always some: the kernel refuses no object of three short values, and the
    /// signed commits are left out when there are more than a file can have.
    pub fn encode(&self) -> Option<Vec<u8>> {
        self.bytes(&self.signed)
            .or_else(|| self.bytes(&BTreeSet::new()))
    }

    fn bytes(&self, signed: &BTreeSet<CommitId>) -> Option<Vec<u8>> {
        let text = |text: &str| Value::Str(text.to_string());
        let mut members = BTreeMap::from([
            ("t".to_string(), text("verified")),
            ("v".to_string(), Value::Int(1)),
            ("commit".to_string(), text(self.commit.as_str())),
        ]);
        if !signed.is_empty() {
            let ids = signed.iter().map(|id| text(id.as_str()));
            members.insert("signed".to_string(), Value::Array(ids.collect()));
        }
        canonical::encode(&Value::Object(members)).ok()
    }

    /// What the bytes of the file say. A list of signed commits that is not in order says that none is accepted yet, and
    /// takes nothing from the rest.
    pub fn parse(bytes: &[u8]) -> StateFile<Verified> {
        let read = |value: &Value| {
            let Value::Object(members) = value else {
                return None;
            };
            let is_known = members.keys().all(|key| KEYS.contains(&key.as_str()));
            let commit = CommitId::new(value.get("commit")?.as_str()?)?;
            let signed = value.get("signed").and_then(read_signed);
            is_known.then(|| Verified {
                commit,
                signed: signed.unwrap_or_default(),
            })
        };
        open(bytes, "verified", read)
    }
}

/// Commit IDs that are sorted and without doubles.
fn read_signed(value: &Value) -> Option<BTreeSet<CommitId>> {
    let Value::Array(items) = value else {
        return None;
    };
    let ids = items.iter().map(|item| CommitId::new(item.as_str()?));
    let ids: Vec<CommitId> = ids.collect::<Option<_>>()?;
    let sorted: BTreeSet<CommitId> = ids.iter().cloned().collect();
    sorted.iter().eq(&ids).then_some(sorted)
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
