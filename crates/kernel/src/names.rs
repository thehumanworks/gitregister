//! Identifiers, ref names and tree paths (FORMATS sections 2 to 4).
//!
//! No other code formats or splits one. A builder gives a name only when every part is valid, so no
//! built name can climb out of its directory or be read as an option. A parser accepts exactly what
//! its builder gives.

use crate::hex::is_lower_hex;
use crate::limits::{
    MAX_CLASS_BYTES, MAX_NATIVE_ID_BYTES, MAX_PROVIDER_BYTES, MAX_REMOTE_NAME_BYTES,
};
use crate::sha256::hex_digest;

/// The ref of the local ledger.
pub const LEDGER_REF: &str = "refs/register/ledger";
const SESSION_REFS: &str = "refs/register/sessions/";
const REMOTE_REFS: &str = "refs/register/remotes/";
const TEMP_REFS: &str = "refs/register/tmp/";
/// What a temporary ref that holds a ledger commit is named after.
const TEMP_LEDGER: &str = "ledger";

/// The content of the file `format` in a ledger tree.
pub const LEDGER_FORMAT: &[u8] = b"gitregister-ledger 1\n";
/// The content of the file `format` in a session tree.
pub const SESSION_FORMAT: &[u8] = b"gitregister-session 1\n";
/// The path of the file that names the format of a tree.
pub const FORMAT_PATH: &str = "format";

/// True for 40 or 64 lowercase hex digits.
pub fn is_commit_id(text: &str) -> bool {
    is_lower_hex(text, 40) || is_lower_hex(text, 64)
}

/// True for 64 lowercase hex digits: the ID of a session, a record or a snapshot.
pub fn is_hash_id(text: &str) -> bool {
    is_lower_hex(text, 64)
}

/// True for the name of an agent program: `[a-z0-9]([a-z0-9-]{0,30}[a-z0-9])?`.
pub fn is_provider(text: &str) -> bool {
    is_made_of(
        text,
        MAX_PROVIDER_BYTES,
        |byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'),
    ) && !text.starts_with('-')
        && !text.ends_with('-')
}

/// True for an agent's own ID of a session: `[A-Za-z0-9._-]{1,128}`.
pub fn is_native_id(text: &str) -> bool {
    is_made_of(text, MAX_NATIVE_ID_BYTES, is_name_byte)
}

/// True for a remote name that can be a component of a ref name (FORMATS section 2).
pub fn is_remote_name(text: &str) -> bool {
    is_made_of(text, MAX_REMOTE_NAME_BYTES, is_name_byte)
        && !text.starts_with(['-', '.'])
        && !text.contains("..")
        && !text.ends_with('.')
        && !text.ends_with(".lock")
}

/// True for the type of a record (FORMATS section 3.0): `[a-z]{1,16}`.
pub fn is_record_type(text: &str) -> bool {
    is_made_of(text, MAX_CLASS_BYTES, |byte| byte.is_ascii_lowercase())
}

/// True for a class directory name of FORMATS section 3.0: `[a-z]{1,16}` and not `format`.
pub fn is_class(text: &str) -> bool {
    // A tree cannot hold a file and a directory of one name.
    is_record_type(text) && text != FORMAT_PATH
}

/// (provider, native session ID) when `key` is a valid session key.
pub fn split_session_key(key: &str) -> Option<(&str, &str)> {
    let (provider, native) = key.split_once(':')?;
    (is_provider(provider) && is_native_id(native)).then_some((provider, native))
}

/// The session ID of a valid session key.
pub fn session_id(key: &str) -> Option<String> {
    split_session_key(key)?;
    Some(hex_digest(key.as_bytes()))
}

/// The ref of a session.
pub fn session_ref(session_id: &str) -> Option<String> {
    Some([SESSION_REFS, session_dir(session_id)?, "/", session_id].concat())
}

/// The ref of the ledger that was last fetched from a remote.
pub fn remote_ledger_ref(remote: &str) -> Option<String> {
    is_remote_name(remote).then(|| [REMOTE_REFS, remote, "/ledger"].concat())
}

/// The ref of a session that was last fetched from a remote.
pub fn remote_session_ref(remote: &str, session_id: &str) -> Option<String> {
    if !is_remote_name(remote) {
        return None;
    }
    let dir = session_dir(session_id)?;
    Some([REMOTE_REFS, remote, "/sessions/", dir, "/", session_id].concat())
}

/// The session ID in a local session ref name, when the name is exactly what `session_ref` builds.
pub fn parse_session_ref(name: &str) -> Option<&str> {
    split_session_dir(name.strip_prefix(SESSION_REFS)?)
}

/// The session ID in a session ref name of the given remote, when the name is exactly what
/// `remote_session_ref` builds.
pub fn parse_remote_session_ref<'a>(remote: &str, name: &'a str) -> Option<&'a str> {
    if !is_remote_name(remote) {
        return None;
    }
    let name = name.strip_prefix(REMOTE_REFS)?.strip_prefix(remote)?;
    split_session_dir(name.strip_prefix("/sessions/")?)
}

/// The parts of the name of a temporary ref, which holds a new commit until the real ref moves to it
/// (ARCHITECTURE section 5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TempRef<'a> {
    /// When the attempt to write started, in nanoseconds since 1970.
    pub nanoseconds: u64,
    /// The process that made the attempt.
    pub process: u32,
    /// Which attempt of the process it was.
    pub number: u32,
    /// The ID of the session whose commit it holds, or none for the ledger.
    pub session: Option<&'a str>,
}

/// The name of a temporary ref, `refs/register/tmp/<nanoseconds>-<process>-<number>/<session ID or "ledger">`, when
/// the session ID is valid.
pub fn temp_ref(parts: TempRef<'_>) -> Option<String> {
    let of = match parts.session {
        None => TEMP_LEDGER,
        Some(session_id) if is_hash_id(session_id) => session_id,
        Some(_) => return None,
    };
    let nanoseconds = parts.nanoseconds.to_string();
    let process = parts.process.to_string();
    let number = parts.number.to_string();
    Some(
        [
            TEMP_REFS,
            &nanoseconds,
            "-",
            &process,
            "-",
            &number,
            "/",
            of,
        ]
        .concat(),
    )
}

/// The parts of the name of a temporary ref, when it is exactly what `temp_ref` builds.
pub fn parse_temp_ref(name: &str) -> Option<TempRef<'_>> {
    let (run, of) = name.strip_prefix(TEMP_REFS)?.split_once('/')?;
    let (nanoseconds, rest) = run.split_once('-')?;
    let (process, number) = rest.split_once('-')?;
    let session = match of {
        TEMP_LEDGER => None,
        session_id if is_hash_id(session_id) => Some(session_id),
        _ => return None,
    };
    Some(TempRef {
        nanoseconds: decimal(nanoseconds)?,
        process: u32::try_from(decimal(process)?).ok()?,
        number: u32::try_from(decimal(number)?).ok()?,
        session,
    })
}

/// The place of a record of a known class in a ledger tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerPath<'a> {
    /// A Link, by its commit ID.
    Link { commit: &'a str, record: &'a str },
    /// A Void, by its commit ID.
    Void { commit: &'a str, record: &'a str },
    /// A SessionEntry, by its session ID.
    Session { session: &'a str, record: &'a str },
    /// A Tombstone, by its session ID.
    Tombstone { session: &'a str, record: &'a str },
}

/// The tree path of FORMATS section 3, when every part is valid.
pub fn ledger_path(path: LedgerPath<'_>) -> Option<String> {
    let (class, key, record, key_is_valid) = match path {
        LedgerPath::Link { commit, record } => ("links", commit, record, is_commit_id(commit)),
        LedgerPath::Void { commit, record } => ("voids", commit, record, is_commit_id(commit)),
        LedgerPath::Session { session, record } => {
            ("sessions", session, record, is_hash_id(session))
        }
        LedgerPath::Tombstone { session, record } => {
            ("tombstones", session, record, is_hash_id(session))
        }
    };
    if !key_is_valid || !is_hash_id(record) {
        return None;
    }
    Some([class, "/", fan_out(key)?, "/", key, "/", record].concat())
}

/// The parts of a ledger tree path, when it is exactly what `ledger_path` builds.
pub fn parse_ledger_path(path: &str) -> Option<LedgerPath<'_>> {
    let RecordPath { class, key, record } = parse_record_path(path)?;
    let (commit, session) = (key, key);
    match class {
        "links" => Some(LedgerPath::Link { commit, record }),
        "voids" => Some(LedgerPath::Void { commit, record }),
        "sessions" if is_hash_id(key) => Some(LedgerPath::Session { session, record }),
        "tombstones" if is_hash_id(key) => Some(LedgerPath::Tombstone { session, record }),
        _ => None,
    }
}

/// The parts of `<class>/<kk>/<key>/<record id>` (FORMATS section 3.0), whatever the class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordPath<'a> {
    /// The class directory.
    pub class: &'a str,
    /// A commit ID, or an ID of 64 hex digits.
    pub key: &'a str,
    /// The record ID.
    pub record: &'a str,
}

/// The parts of the path of a record of any class, also one that this version does not know.
pub fn parse_record_path(path: &str) -> Option<RecordPath<'_>> {
    let (class, rest) = path.split_once('/')?;
    let (dir, rest) = rest.split_once('/')?;
    let (key, record) = rest.split_once('/')?;
    let is_valid =
        is_class(class) && is_commit_id(key) && fan_out(key) == Some(dir) && is_hash_id(record);
    is_valid.then_some(RecordPath { class, key, record })
}

/// The place of a file of a snapshot in a session tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionPath<'a> {
    /// The canonical manifest.
    Manifest { snapshot: &'a str },
    /// The redacted transcript.
    Transcript { snapshot: &'a str },
}

/// The tree path of FORMATS section 4, when the snapshot ID is valid.
pub fn session_path(path: SessionPath<'_>) -> Option<String> {
    let (snapshot, file) = match path {
        SessionPath::Manifest { snapshot } => (snapshot, "/manifest"),
        SessionPath::Transcript { snapshot } => (snapshot, "/transcript"),
    };
    is_hash_id(snapshot).then(|| ["snapshots/", snapshot, file].concat())
}

/// The parts of a session tree path, when it is exactly what `session_path` builds.
pub fn parse_session_path(path: &str) -> Option<SessionPath<'_>> {
    let (snapshot, file) = path.strip_prefix("snapshots/")?.split_once('/')?;
    if !is_hash_id(snapshot) {
        return None;
    }
    match file {
        "manifest" => Some(SessionPath::Manifest { snapshot }),
        "transcript" => Some(SessionPath::Transcript { snapshot }),
        _ => None,
    }
}

/// True for 1 to `max` bytes that are all `allowed`.
pub(crate) fn is_made_of(text: &str, max: usize, allowed: fn(u8) -> bool) -> bool {
    // Only ASCII is ever allowed, so counting bytes is counting characters.
    !text.is_empty() && text.len() <= max && text.bytes().all(allowed)
}

/// True for `[A-Za-z0-9._-]`.
fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
}

/// The number that `text` is when it is written as `to_string` writes it: digits, without a zero that it does not need.
fn decimal(text: &str) -> Option<u64> {
    let is_padded = text.len() > 1 && text.starts_with('0');
    if is_padded || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // Refuses the empty text, and what does not fit.
    text.parse().ok()
}

/// The directory that an ID is stored in: its first two characters.
fn fan_out(id: &str) -> Option<&str> {
    id.get(..2)
}

/// The directory of a session, when its ID is valid.
fn session_dir(session_id: &str) -> Option<&str> {
    if !is_hash_id(session_id) {
        return None;
    }
    fan_out(session_id)
}

/// The session ID in `<ss>/<session ID>`.
fn split_session_dir(text: &str) -> Option<&str> {
    let (dir, session_id) = text.split_once('/')?;
    (session_dir(session_id)? == dir).then_some(session_id)
}
