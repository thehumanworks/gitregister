//! Why a file is not a transcript that this version reads.

use std::fmt;

use register_core::json::JsonError;

/// Why a transcript is refused. It names keys and rules, and never holds anything of the file.
///
/// Only the first line of a file, or of its conversation, can make it unreadable: any other line that is not an entry is
/// counted and passed over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterError {
    /// The name of a format that has no reader here.
    UnsupportedFormat,
    /// None of the first lines is one of a conversation with Claude Code.
    NoConversation,
    /// The first object of the file does not state a Codex thread.
    NoThread,
    /// The first line does not identify a Pi session.
    NoPiSession,
    /// The first object of the file is no step of a conversation in Antigravity.
    NoStep,
    /// The format does not state its session, and nothing else says which one it is.
    NoSession,
    /// The session that was given for a file cannot be one.
    BadSession,
    /// The prompts, the responses and the tool calls are more than a file can have lines.
    TooManyEntries { limit: u64 },
    /// The file is compressed with zstd.
    Compressed,
    /// The file has no line.
    Empty,
    /// The first line is not JSON within the limits of a line.
    HeaderNotJson(JsonError),
    /// The first line is not an object with `"gitregister":"transcript"`.
    NotAHeader,
    /// The header is of a version that this program does not know.
    Newer,
    /// The header lacks a key.
    MissingKey(&'static str),
    /// A key of the header has a value of the wrong JSON type.
    WrongType(&'static str),
    /// A key of the header has a value outside its grammar.
    BadValue(&'static str),
}

impl fmt::Display for AdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const HEADER: &str = r#"line 1 must be the header of the generic format, {"gitregister":"transcript","v":1,"provider":…,"session":…}"#;
        match self {
            AdapterError::UnsupportedFormat => write!(
                f,
                "this version of gitregister cannot read that transcript format; it reads: generic-jsonl, claude-code-jsonl, codex-jsonl, antigravity-jsonl, pi-jsonl"
            ),
            AdapterError::NoConversation => write!(
                f,
                "this is not a session file of Claude Code: none of its first 1,000 lines is a message of the conversation"
            ),
            AdapterError::NoThread => write!(
                f,
                "this is not a rollout file of Codex: its first line does not state the thread (`session_meta` with an `id`)"
            ),
            AdapterError::NoPiSession => write!(
                f,
                "this is not a Pi session file. Its first line must have type `session` and strings `id`, `timestamp` and `cwd`"
            ),
            AdapterError::NoStep => write!(
                f,
                "this is not a transcript of Antigravity: its first object is no step of a conversation (`step_index`, `type`, `source` and `created_at`)"
            ),
            AdapterError::NoSession => write!(
                f,
                "a transcript of Antigravity does not say which conversation it is of; the ID is the name of a folder in its path, `<id>/.system_generated/logs/transcript.jsonl`, so take the file where Antigravity wrote it, or put a copy into folders with these names"
            ),
            AdapterError::BadSession => write!(
                f,
                "the ID that was given for this transcript of Antigravity cannot be that of a session, which has 1 to 128 letters, digits, `.`, `_` and `-`"
            ),
            AdapterError::TooManyEntries { limit } => write!(
                f,
                "the transcript has more than {limit} prompts, responses and tool calls, each of which counts as a line, and is not stored; split it into several sessions"
            ),
            AdapterError::Compressed => write!(
                f,
                "the file is compressed with zstd, as Codex does with its older files; unpack a copy with `zstd -dc <file> > <another place>.jsonl` and take that"
            ),
            AdapterError::Empty => write!(f, "the transcript is empty; {HEADER}"),
            AdapterError::HeaderNotJson(error) => write!(f, "{HEADER}; {error}"),
            AdapterError::NotAHeader => write!(f, "{HEADER}"),
            AdapterError::Newer => write!(
                f,
                "line 1 states a newer version of the transcript format; update gitregister to read it"
            ),
            AdapterError::MissingKey(key) => write!(f, "`{key}` is missing in the header, line 1"),
            AdapterError::WrongType(key) => {
                write!(f, "`{key}` in the header, line 1, has the wrong type")
            }
            AdapterError::BadValue(key @ ("sessionId" | "agentId")) => write!(
                f,
                "`{key}` in the first message of this session file of Claude Code cannot be part of a session ID, which has 1 to 128 letters, digits, `.`, `_` and `-`"
            ),
            AdapterError::BadValue(key @ ("id" | "parent_thread_id")) => write!(
                f,
                "`{key}` in the first line of this rollout file of Codex cannot be the ID of a session, which has 1 to 128 letters, digits, `.`, `_` and `-` and is not that of its parent"
            ),
            AdapterError::BadValue("Pi session id") => write!(
                f,
                "the `id` in the Pi session header must have 1 to 128 letters, digits, `.`, `_` and `-`"
            ),
            AdapterError::BadValue(key) => write!(
                f,
                "`{key}` in the header, line 1, has a value that the format does not allow"
            ),
        }
    }
}

impl std::error::Error for AdapterError {}
