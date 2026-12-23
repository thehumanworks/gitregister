//! The state file `captured/<session id>` (ARCHITECTURE section 4.5): what this clone captured last from which file. It
//! is a cache, so a file that is not as expected counts as none.
//!
//! It holds no digest of the source file. Beside the stored transcript, which shows all but the secrets, such a digest
//! would let somebody who reads `.git` test guesses of a short one.

use std::collections::BTreeMap;

use register_kernel::canonical::{self, Value};
use register_kernel::names;

use super::Rules;
use crate::ids::SnapshotId;

/// The last capture of a session: which file it came from, how that file was, and the snapshot it gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captured {
    /// The absolute path of the source file.
    pub path: String,
    /// The size of the source file.
    pub bytes: u64,
    /// When the source file was changed last, in nanoseconds since 1970, if that tells its states apart: see [`settled`].
    pub modified: Option<u64>,
    /// The digest of the redaction rules, when they have one.
    pub rules: Option<String>,
    /// The snapshot whose transcript is that file, redacted with those rules.
    pub snapshot: SnapshotId,
    /// Whether that transcript is the source file byte for byte.
    pub plain: bool,
}

/// How long a file has to be left alone before its time tells its states apart, in nanoseconds. No filesystem in use
/// counts in steps of more than two seconds.
const SETTLED_AFTER: u64 = 2_000_000_000;

/// The time `modified` of a file that was read at `read_at` or later, both in nanoseconds since 1970, unless the file
/// can have been changed again after that without another time. Git treats the times in its index in the same way.
pub fn settled(modified: u64, read_at: u64) -> Option<u64> {
    let age = read_at.checked_sub(modified)?;
    // The host gives 0 for every time before 1970.
    (age >= SETTLED_AFTER && modified > 0).then_some(modified)
}

impl Captured {
    /// The canonical bytes of the file, or none for a path that no canonical text can hold.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let text = |text: &str| Value::Str(text.to_string());
        let members = [
            ("t", Some(text("captured"))),
            ("v", Some(Value::Int(1))),
            ("path", Some(text(&self.path))),
            ("bytes", Some(Value::Int(self.bytes))),
            // A canonical integer has no room for nanoseconds.
            (
                "modified",
                self.modified.map(|time| text(&time.to_string())),
            ),
            ("rules", self.rules.as_deref().map(text)),
            ("snapshot", Some(text(self.snapshot.as_str()))),
            ("plain", Some(Value::Bool(self.plain))),
        ];
        let present = members
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_string(), value?)));
        canonical::encode(&Value::Object(present.collect())).ok()
    }

    /// What the file says, unless another version wrote it or it is damaged.
    pub fn parse(bytes: &[u8]) -> Option<Captured> {
        let value = canonical::decode(bytes).ok()?;
        let members: &BTreeMap<String, Value> = value.as_object()?;
        let text = |key| members.get(key).and_then(Value::as_str);
        let digest = |key| text(key).filter(|digest| names::is_hash_id(digest));
        if text("t") != Some("captured") || value.get("v")?.as_u64() != Some(1) {
            return None;
        }
        let Value::Bool(plain) = value.get("plain")? else {
            return None;
        };
        Some(Captured {
            path: text("path")?.to_string(),
            bytes: value.get("bytes")?.as_u64()?,
            modified: text("modified").and_then(|time| time.parse().ok()),
            rules: digest("rules").map(str::to_string),
            snapshot: SnapshotId::new(text("snapshot")?)?,
            plain: *plain,
        })
    }

    /// True when the file at `path`, which has `bytes` bytes and was changed last at `modified`, is as it was then, and
    /// `rules` are the same. Reading and redacting it again would give the same transcript.
    pub fn is_of(&self, path: &str, bytes: u64, modified: u64, rules: &Rules) -> bool {
        self.path == path
            && self.bytes == bytes
            && self.modified == Some(modified)
            && rules.digest().is_some()
            && self.rules.as_deref() == rules.digest()
    }
}
