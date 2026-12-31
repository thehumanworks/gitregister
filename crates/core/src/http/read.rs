//! A request read from bytes, under limits.
//!
//! The reader is strict, because nothing but a browser or a script on this machine speaks to it: each line ends with CR LF,
//! nothing is folded, and what two readers could understand in two ways is refused.

use std::fmt;

use super::Refusal;
use crate::mcp::Mirrors;

/// How large a request can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The bytes of the request line and the headers, with the empty line after them.
    pub head: usize,
    pub header_lines: usize,
    /// The bytes of the body.
    pub body: usize,
}

impl Limits {
    /// The limits of the viewer (ARCHITECTURE section 5.12).
    pub const VIEWER: Limits = Limits {
        head: 16 * 1024,
        header_lines: 100,
        body: 64 * 1024,
    };
}

/// What bytes are the start of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parsed<'a> {
    /// A request that is not whole yet, and within the limits so far.
    Incomplete,
    Request(Request<'a>),
    /// Something that gets this answer and no other, whatever comes after it.
    Refused(Refusal),
}

/// A request, with the headers used by the viewer and MCP.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Request<'a> {
    /// As it was sent: `get` is another method than `GET`.
    pub method: &'a str,
    /// The path and the query, visible ASCII characters that are not decoded yet.
    pub target: &'a str,
    pub host: Option<&'a str>,
    pub origin: Option<&'a str>,
    pub sec_fetch_site: Option<&'a str>,
    pub authorization: Option<&'a str>,
    /// Exactly one JSON content type was supplied.
    pub json: bool,
    pub mirrors: Mirrors<'a>,
    pub content_length: Option<usize>,
    pub body: &'a [u8],
}

/// The lengths of what a request holds. A search in a transcript is as private as the transcript, and so is the key.
impl fmt::Debug for Request<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("method", &self.method.len())
            .field("target", &self.target.len())
            .field("host", &self.host.map(str::len))
            .field("origin", &self.origin.map(str::len))
            .field("sec_fetch_site", &self.sec_fetch_site.map(str::len))
            .field("authorization", &self.authorization.map(str::len))
            .field("content_length", &self.content_length)
            .field("body", &self.body.len())
            .finish()
    }
}

/// Reads the request that `bytes` begin with. What comes after it is not looked at, and neither is what lies past the
/// limits.
pub fn read_request<'a>(bytes: &'a [u8], limits: &Limits) -> Parsed<'a> {
    match read(bytes, limits) {
        Ok(Some(request)) => Parsed::Request(request),
        Ok(None) => Parsed::Incomplete,
        Err(refusal) => Parsed::Refused(refusal),
    }
}

/// The request, or none when more bytes are needed.
fn read<'a>(bytes: &'a [u8], limits: &Limits) -> Result<Option<Request<'a>>, Refusal> {
    let (mut rest, is_full) = match bytes.get(..limits.head) {
        Some(head) => (head, true),
        None => (bytes, false),
    };
    // A head that has not ended where it has to is too large.
    let unended = if is_full {
        Err(Refusal::HeadTooLarge)
    } else {
        Ok(None)
    };
    let Some(first) = next_line(&mut rest)? else {
        return unended;
    };
    let (method, target) = request_line(first).ok_or(Refusal::Malformed)?;
    let mut headers = Headers::default();
    let mut lines_left = limits.header_lines;
    loop {
        let Some(line) = next_line(&mut rest)? else {
            return unended;
        };
        if line.is_empty() {
            break;
        }
        lines_left = lines_left.checked_sub(1).ok_or(Refusal::HeadTooLarge)?;
        headers.add(line).ok_or(Refusal::Malformed)?;
    }
    let length = headers.content_length.unwrap_or(0);
    if length > limits.body {
        return Err(Refusal::BodyTooLarge);
    }
    // `rest` is the end of the head's room, and the body goes on past it.
    let room = if is_full { limits.head } else { bytes.len() };
    let head = room.saturating_sub(rest.len());
    let body = bytes.get(head..).and_then(|after| after.get(..length));
    Ok(body.map(|body| Request {
        method,
        target,
        host: headers.host,
        origin: headers.origin,
        sec_fetch_site: headers.sec_fetch_site,
        authorization: headers.authorization,
        json: headers.json == Some(true),
        mirrors: headers.mirrors,
        content_length: headers.content_length,
        body,
    }))
}

/// Takes the next line from `rest` without its CR LF, or none when it has not ended.
fn next_line<'a>(rest: &mut &'a [u8]) -> Result<Option<&'a str>, Refusal> {
    let Some(end) = rest.iter().position(|byte| *byte == b'\n') else {
        return Ok(None);
    };
    let (line, after) = rest.split_at_checked(end).unwrap_or_default();
    *rest = after.strip_prefix(b"\n").unwrap_or_default();
    let line = line.strip_suffix(b"\r").ok_or(Refusal::Malformed)?;
    let line = str::from_utf8(line).map_err(|_| Refusal::Malformed)?;
    if line.contains(|c: char| c.is_control() && c != '\t') {
        return Err(Refusal::Malformed);
    }
    Ok(Some(line))
}

/// The method and the target of a request line.
fn request_line(line: &str) -> Option<(&str, &str)> {
    let (method, rest) = line.split_once(' ')?;
    let (target, version) = rest.split_once(' ')?;
    let is_target = !target.is_empty() && target.bytes().all(|byte| byte.is_ascii_graphic());
    let is_known = matches!(version, "HTTP/1.0" | "HTTP/1.1");
    (is_token(method) && is_target && is_known).then_some((method, target))
}

/// True for a method or the name of a header (RFC 9110, section 5.6.2).
fn is_token(text: &str) -> bool {
    let is_part = |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte);
    !text.is_empty() && text.bytes().all(is_part)
}

/// The headers used by the viewer and MCP.
#[derive(Default)]
struct Headers<'a> {
    host: Option<&'a str>,
    origin: Option<&'a str>,
    sec_fetch_site: Option<&'a str>,
    authorization: Option<&'a str>,
    json: Option<bool>,
    mirrors: Mirrors<'a>,
    content_length: Option<usize>,
}

impl<'a> Headers<'a> {
    /// Adds a header, rejecting malformed or ambiguous framing.
    fn add(&mut self, line: &'a str) -> Option<()> {
        let (name, value) = line.split_once(':')?;
        // A folded line begins with a space, so it has no name either.
        if !is_token(name) {
            return None;
        }
        let value = value.trim_matches([' ', '\t']);
        let mirror = match name.to_ascii_lowercase().as_str() {
            "host" => return once(&mut self.host, value),
            "origin" => return once(&mut self.origin, value),
            "sec-fetch-site" => return once(&mut self.sec_fetch_site, value),
            "authorization" => return once(&mut self.authorization, value),
            "content-length" => return once(&mut self.content_length, decimal(value)?),
            "transfer-encoding" => return None,
            // A repeated Content-Type invalidates MCP admission only. Viewer routes ignore it.
            "content-type" => {
                self.json = Some(self.json.is_none() && json_type(value));
                return Some(());
            }
            "mcp-protocol-version" => &mut self.mirrors.version,
            "mcp-method" => &mut self.mirrors.method,
            "mcp-name" => &mut self.mirrors.name,
            _ => return Some(()),
        };
        // Keep duplicate mirrors for the protocol's specific error with the request ID.
        self.mirrors.duplicate |= once(mirror, value).is_none();
        Some(())
    }
}

fn json_type(value: &str) -> bool {
    let Some((media, parameter)) = value.split_once(';') else {
        return value.eq_ignore_ascii_case("application/json");
    };
    let parameter = parameter.trim_start_matches([' ', '\t']);
    media
        .trim_end_matches([' ', '\t'])
        .eq_ignore_ascii_case("application/json")
        && (parameter.eq_ignore_ascii_case("charset=utf-8")
            || parameter.eq_ignore_ascii_case("charset=\"utf-8\""))
}

/// Fills a place that is empty. Of two values nobody could say which one counts.
pub(super) fn once<T>(place: &mut Option<T>, value: T) -> Option<()> {
    if place.is_some() {
        return None;
    }
    *place = Some(value);
    Some(())
}

/// The number that ASCII digits write. One that does not fit is the largest there is, which is past every limit.
fn decimal(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(text.parse().unwrap_or(usize::MAX))
}
