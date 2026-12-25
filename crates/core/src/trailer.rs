//! The trailer that names the session of a commit in its message (FORMATS section 7).

use crate::ids::SessionKey;

/// The name of the trailer. Its letters may have any case.
pub(crate) const NAME: &str = "Agent-Session";

/// `message` with one trailer for each of the sessions that it does not name yet, in the order given. None when there is
/// nothing to add, and for a message without any text: Git refuses to commit with an empty message, and a trailer would
/// make it commit.
///
/// The text of the message stays byte for byte. Empty lines at its end stay too, except behind a last paragraph of
/// trailers, which the new one joins.
pub fn add(message: &[u8], sessions: &[SessionKey]) -> Option<Vec<u8>> {
    let text = message.trim_ascii_end();
    if text.is_empty() || sessions.iter().all(|session| has(message, session)) {
        return None;
    }
    // What follows the text: blanks and the line end that belong to its last line, and then empty lines.
    let mut rest = message.strip_prefix(text)?.split_inclusive(is_line_feed);
    let line_rest = rest.next().unwrap_or_default();
    let has_empty_line = rest.next().is_some();
    let line_end = line_end(message);

    let joins = ends_with_trailers(text);
    let mut new = if joins {
        [text, line_rest].concat()
    } else {
        message.to_vec()
    };
    if !new.ends_with(b"\n") {
        new.extend_from_slice(line_end);
    }
    if !joins && !has_empty_line {
        new.extend_from_slice(line_end);
    }
    for session in sessions {
        if has(&new, session) {
            continue;
        }
        let trailer = [NAME, ": ", session.as_str()].concat();
        new.extend_from_slice(trailer.as_bytes());
        new.extend_from_slice(line_end);
    }
    Some(new)
}

/// Whether a line of the message is the trailer of the session. The case of the letters in the name does not matter, and
/// neither do blanks at the end, which Git removes.
fn has(message: &[u8], session: &SessionKey) -> bool {
    message.split(is_line_feed).any(|line| {
        split_trailer(line).is_some_and(|(token, value)| {
            token.eq_ignore_ascii_case(NAME.as_bytes()) && value == session.as_str().as_bytes()
        })
    })
}

/// Whether the last paragraph of a text without blanks at its end consists of trailers. As for Git, the first paragraph
/// never does: it is the subject, and `fix: a typo` in it is no trailer.
fn ends_with_trailers(text: &[u8]) -> bool {
    let is_blank = |line: &&[u8]| line.trim_ascii().is_empty();
    let mut lines = text.split(is_line_feed).rev();
    let mut last = lines.by_ref().take_while(|line| !is_blank(line));
    last.all(|line| split_trailer(line).is_some()) && lines.any(|line| !is_blank(&line))
}

/// The token and the value of a line of the form `Token: value`, the token of letters, digits and `-`. The value is
/// without blanks at its end.
fn split_trailer(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let line = line.trim_ascii_end();
    let colon = line.iter().position(|byte| *byte == b':')?;
    let (token, rest) = line.split_at_checked(colon)?;
    let value = rest.strip_prefix(b": ")?;
    let is_token_byte = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'-';
    (!token.is_empty() && token.iter().all(is_token_byte)).then_some((token, value))
}

/// The line end that the message uses, by the last one in it.
fn line_end(message: &[u8]) -> &'static [u8] {
    let mut ends = message.split_inclusive(is_line_feed).rev();
    match ends.find(|line| line.ends_with(b"\n")) {
        Some(line) if line.ends_with(b"\r\n") => b"\r\n",
        _ => b"\n",
    }
}

/// Whether a line of a message ends here.
pub(crate) fn is_line_feed(byte: &u8) -> bool {
    *byte == b'\n'
}
