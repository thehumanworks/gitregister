//! Whether a transcript that states no session can still come to state this one (ARCHITECTURE section 5.1).

use register_adapters::{AdapterError, Limits, detect};
use register_core::ids::SessionKey;
use register_core::json;

/// How many lines of a file of Claude Code are looked at for the first message, which states the session (FORMATS section 5).
const HEAD_LINES: usize = 1000;

/// Whether the file is the beginning of a transcript of this session, as far as its bytes tell. `error` is why the adapter found no
/// session in it.
pub fn is_only_begun(bytes: &[u8], session: &SessionKey, error: &AdapterError) -> bool {
    match error {
        // Claude Code writes some lines before the first message.
        AdapterError::NoConversation => {
            let whole = bytes.iter().filter(|byte| **byte == b'\n');
            let mut lines = bytes.split_inclusive(|byte| *byte == b'\n');
            whole.take(HEAD_LINES).count() < HEAD_LINES
                && lines.all(|line| can_be_object(line) && !names_another(line, session))
                && detect(bytes, Limits::TRANSCRIPT).is_none()
        }
        // The first line of the other formats states the session, or what stands there is none of them.
        AdapterError::NoThread
        | AdapterError::NoPiSession
        | AdapterError::NoStep
        | AdapterError::Empty
        | AdapterError::HeaderNotJson(_) => !bytes.contains(&b'\n') && can_be_object(bytes),
        _ => false,
    }
}

/// Whether a line can be a JSON object or the beginning of one. The end can be cut anywhere, also in a character, so this does not ask
/// for more than the first two signs and for bytes that no JSON has.
fn can_be_object(line: &[u8]) -> bool {
    let is_space = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\r' | b'\n');
    let mut signs = line.iter().filter(|byte| !is_space(byte));
    let is_opened = matches!(signs.next(), None | Some(b'{'));
    is_opened
        && matches!(signs.next(), None | Some(b'"' | b'}'))
        && line.iter().all(|byte| *byte >= b' ' || is_space(byte))
        && std::str::from_utf8(line).map_or_else(|error| error.error_len().is_none(), |_| true)
}

/// Whether a line of Claude Code has the ID of another session. The lines of a sub-agent have that of the session that started it.
fn names_another(line: &[u8], session: &SessionKey) -> bool {
    let Ok(line) = json::parse(line, Limits::TRANSCRIPT.line) else {
        return false;
    };
    let id = line.get("sessionId").and_then(|id| id.as_str());
    id.is_some_and(|id| {
        let rest = session.native().strip_prefix(id);
        !rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    })
}
