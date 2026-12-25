//! What a commit message says of sessions and agents (FORMATS section 7, "Reading").
//!
//! A line of a message is what somebody typed. It is never a link, and nothing here makes it one.

use std::collections::BTreeSet;

use crate::ids::SessionKey;
use crate::trailer::{NAME, is_line_feed};

/// The most sessions that are read from one message.
const MAX_NAMED: usize = 64;

const CO_AUTHOR: &str = "Co-authored-by";

/// What a commit message says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Said {
    /// The sessions that its `Agent-Session` lines name, each once, in the order of the message: the first 64.
    pub sessions: Vec<SessionKey>,
    /// Whether it names more than those. What is said of the commit is then incomplete.
    pub names_more: bool,
    /// The addresses of its `Co-authored-by` lines, each once, with ASCII letters in lower case.
    pub co_authors: BTreeSet<String>,
}

/// The addresses of agents that mark a commit without any configuration: of Claude Code, Codex and Cursor.
pub const KNOWN_AGENTS: [&str; 3] = [
    "noreply@anthropic.com",
    "noreply@openai.com",
    "cursoragent@cursor.com",
];

/// Whether this is the address of a known agent or one of `more`, whatever the case of its ASCII letters.
pub fn is_agent(address: &str, more: &[String]) -> bool {
    let mut all = KNOWN_AGENTS
        .into_iter()
        .chain(more.iter().map(String::as_str));
    all.any(|one| one.eq_ignore_ascii_case(address))
}

/// What a message says, which can be any bytes.
pub fn read(message: &[u8]) -> Said {
    let mut said = Said::default();
    for line in message.split(is_line_feed) {
        let line = trim_blanks(line.strip_suffix(b"\r").unwrap_or(line));
        if let Some(value) = value_of(line, NAME) {
            if !said.names_more
                && let Some(key) = std::str::from_utf8(value).ok().and_then(SessionKey::new)
                && !said.sessions.contains(&key)
            {
                if said.sessions.len() < MAX_NAMED {
                    said.sessions.push(key);
                } else {
                    said.names_more = true;
                }
            }
        } else if let Some(address) = value_of(line, CO_AUTHOR).and_then(address) {
            said.co_authors.insert(address.to_ascii_lowercase());
        }
    }
    said
}

/// What follows the name and a colon, without the blanks before it. None for another line.
fn value_of<'a>(line: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let (start, rest) = line.split_at_checked(name.len())?;
    let value = rest.strip_prefix(b":")?;
    let is_name = start.eq_ignore_ascii_case(name.as_bytes());
    is_name.then(|| trim_blanks(value))
}

/// The address at the end of `<name> <address>`, where the name may be missing, or be in another encoding than UTF-8.
fn address(value: &[u8]) -> Option<&str> {
    let value = value.strip_suffix(b">")?;
    let open = value.iter().rposition(|byte| *byte == b'<')?;
    let (_, address) = value.split_at_checked(open)?;
    let address = std::str::from_utf8(address.strip_prefix(b"<")?).ok()?;
    (!address.is_empty()).then_some(address)
}

/// The line without spaces and tabs at both ends. Other bytes that ASCII calls blank are not taken away.
fn trim_blanks(mut line: &[u8]) -> &[u8] {
    while let [b' ' | b'\t', rest @ ..] | [rest @ .., b' ' | b'\t'] = line {
        line = rest;
    }
    line
}
