//! The state file `captured/<session id>` (ARCHITECTURE section 4.5): what this clone captured last from which file. It
//! is a cache, so a damaged file counts as none. One of a newer version is left as it is.
//!
//! It holds no digest of the source file. Beside the stored transcript, which shows all but the secrets, such a digest
//! would let somebody who reads `.git` test guesses of a short one.

use register_kernel::canonical::{self, Value};
use register_kernel::names;

use super::Rules;
use crate::drain::{self, Parsed};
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
    /// The files after the first when the transcript is several, as a thread of Codex can be: in the order in which they
    /// are joined. `path`, `bytes` and `modified` are of the first one then.
    pub parts: Vec<Part>,
}

/// A file of a transcript that is several files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub path: String,
    pub bytes: u64,
    /// As in [`Captured`].
    pub modified: Option<u64>,
}

/// How a file is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Now<'a> {
    pub path: &'a str,
    pub bytes: u64,
    /// When it was changed last, in nanoseconds since 1970. None when that says nothing, as for a symbolic link.
    pub modified: Option<u64>,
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
        let parts = self.parts.iter();
        let parts = parts.map(|part| object(file(&part.path, part.bytes, part.modified)));
        let parts: Vec<Value> = parts.collect();
        let members = [
            ("t", Some(text("captured"))),
            ("v", Some(Value::Int(1))),
            ("parts", (!parts.is_empty()).then_some(Value::Array(parts))),
            ("rules", self.rules.as_deref().map(text)),
            ("snapshot", Some(text(self.snapshot.as_str()))),
            ("plain", Some(Value::Bool(self.plain))),
        ];
        let first = file(&self.path, self.bytes, self.modified);
        canonical::encode(&object(members.into_iter().chain(first))).ok()
    }

    /// What the file says, unless it is damaged. One of a newer version is neither used nor written over.
    pub fn parse(bytes: &[u8]) -> Option<Parsed<Captured>> {
        let value = canonical::decode(bytes).ok()?;
        match drain::envelope(&value, "captured").ok()? {
            Parsed::Newer => Some(Parsed::Newer),
            Parsed::Known(()) => Captured::read(&value).map(Parsed::Known),
        }
    }

    fn read(value: &Value) -> Option<Captured> {
        let text = |key| value.get(key).and_then(Value::as_str);
        let digest = |key| text(key).filter(|digest| names::is_hash_id(digest));
        let Value::Bool(plain) = value.get("plain")? else {
            return None;
        };
        let first = Part::read(value)?;
        let parts = match value.get("parts") {
            Some(parts) => parts.as_array()?.iter().map(Part::read).collect(),
            None => Some(Vec::new()),
        };
        Some(Captured {
            path: first.path,
            bytes: first.bytes,
            modified: first.modified,
            parts: parts?,
            rules: digest("rules").map(str::to_string),
            snapshot: SnapshotId::new(text("snapshot")?)?,
            plain: *plain,
        })
    }

    /// True when these files, the first one first, are the ones of the capture and as they were then, and `rules` are the
    /// same. Reading and redacting them again would give the same transcript.
    pub fn is_of(&self, files: &[Now<'_>], rules: &Rules) -> bool {
        let is_known = |file: &Now<'_>| file.modified.is_some();
        self.has_files(files, |was, is| was == is)
            && files.iter().all(is_known)
            && rules.digest().is_some()
            && self.rules.as_deref() == rules.digest()
    }

    /// Whether the transcript is another one since the capture, as far as the sizes and the times of its files tell. A
    /// transcript grows by whole lines, so where no time tells, one of the same size counts as the same.
    pub fn has_changed(&self, files: &[Now<'_>]) -> bool {
        let is_same = |was: &Now<'_>, is: &Now<'_>| {
            let times = was.modified.zip(is.modified);
            was.bytes == is.bytes && times.is_none_or(|(was, is)| was == is)
        };
        !self.has_files(files, is_same)
    }

    /// Whether the files have the paths of those of the capture, and `is_same` of each pair. The first is the first; the
    /// order of the others is found by reading them, so it does not count here.
    fn has_files(&self, files: &[Now<'_>], is_same: impl Fn(&Now<'_>, &Now<'_>) -> bool) -> bool {
        let first = Now {
            path: &self.path,
            bytes: self.bytes,
            modified: self.modified,
        };
        let parts = self.parts.iter().map(|part| Now {
            path: &part.path,
            bytes: part.bytes,
            modified: part.modified,
        });
        let mut were: Vec<Now<'_>> = parts.collect();
        let Some((now, rest)) = files.split_first() else {
            return false;
        };
        let mut are = rest.to_vec();
        were.sort_unstable();
        are.sort_unstable();
        let pairs = were.iter().zip(&are).chain([(&first, now)]);
        were.len() == are.len()
            && pairs
                .into_iter()
                .all(|(was, is)| was.path == is.path && is_same(was, is))
    }
}

impl Part {
    fn read(value: &Value) -> Option<Part> {
        let modified = value.get("modified").and_then(Value::as_str);
        Some(Part {
            path: value.get("path")?.as_str()?.to_string(),
            bytes: value.get("bytes")?.as_u64()?,
            modified: modified.and_then(|time| time.parse().ok()),
        })
    }
}

/// The members that say how a file was.
fn file(path: &str, bytes: u64, modified: Option<u64>) -> [(&'static str, Option<Value>); 3] {
    [
        ("path", Some(Value::Str(path.to_string()))),
        ("bytes", Some(Value::Int(bytes))),
        // A canonical integer has no room for nanoseconds.
        (
            "modified",
            modified.map(|time| Value::Str(time.to_string())),
        ),
    ]
}

/// An object with the members that have a value.
fn object(members: impl IntoIterator<Item = (&'static str, Option<Value>)>) -> Value {
    let members = members.into_iter();
    let present = members.filter_map(|(key, value)| Some((key.to_string(), value?)));
    Value::Object(present.collect())
}
