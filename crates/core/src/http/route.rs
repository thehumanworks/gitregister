//! What a request asks for, and why one is refused.

use std::fmt;

use super::query::decoded;
use super::{List, Methods, Request, Status, View, refusing_answer};
use crate::ids::{CommitId, SessionId, SessionKey};

/// The most commits of one lookup.
const MOST_LOOKED_UP: usize = 500;

/// The port that a browser leaves out of `Host` and `Origin`.
const HTTP_PORT: u16 = 80;

/// How many commits the page of commits has at most.
pub const COMMITS_A_PAGE: usize = 50;

/// Something that the viewer answers, with values that are what they say. There is one for each row of the table of
/// ARCHITECTURE section 5.12.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// The page of commits.
    Commits(List),
    /// The page of a commit.
    Commit(CommitId),
    /// The page of a session.
    Session {
        name: SessionName,
        view: View,
    },
    StyleSheet,
    /// The sessions of the commits that the body names, which are at most `most`. The body has not been looked at.
    Lookup {
        most: usize,
    },
    /// The IDs of the sessions of a commit.
    CommitSessions(CommitId),
    /// The document of a session.
    AgentSession(SessionName),
    Liveness,
    Readiness,
}

/// How a path names a session. It is no proof that there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionName {
    Id(SessionId),
    Key(SessionKey),
}

/// Why a request gets no answer. Its text says so to the one who asked, and has nothing of the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It does not follow the rules of HTTP, or leaves open what it means.
    Malformed,
    /// The request line and the headers are over a limit.
    HeadTooLarge,
    BodyTooLarge,
    /// The name that the request was sent to is not one of this machine.
    Host,
    /// A page from elsewhere sent it.
    Origin,
    /// The browser says that a page from elsewhere caused it.
    FetchSite,
    /// The path has other methods, which are these.
    Method(Methods),
    Path,
    /// A value of the query, with what it has to be.
    Value(&'static str),
}

impl Refusal {
    /// The status of the answer.
    pub fn status(self) -> Status {
        match self {
            Refusal::Malformed => Status::BadRequest,
            Refusal::HeadTooLarge => Status::HeaderFieldsTooLarge,
            Refusal::BodyTooLarge => Status::ContentTooLarge,
            Refusal::Host | Refusal::Origin | Refusal::FetchSite => Status::Forbidden,
            Refusal::Method(methods) => Status::MethodNotAllowed(methods),
            Refusal::Path => Status::NotFound,
            Refusal::Value(_) => Status::BadRequest,
        }
    }

    /// The whole answer. One to `HEAD` has no body.
    pub fn answer(self, has_body: bool) -> Vec<u8> {
        refusing_answer(self.status(), &self.to_string(), has_body)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::Malformed => "The request is not one that the viewer can read.",
            Refusal::HeadTooLarge => {
                "The address and the headers of the request are longer than the viewer takes."
            }
            Refusal::BodyTooLarge => "The body of the request is longer than the viewer takes.",
            Refusal::Host => {
                "Refused: the Host header is not 127.0.0.1 or localhost with the port of the viewer. Open the address that 'git register serve' printed."
            }
            Refusal::Origin => {
                "Refused: the Origin header names a page that is not of this viewer. Open the address that 'git register serve' printed."
            }
            Refusal::FetchSite => {
                "Refused: the Sec-Fetch-Site header says that a page of another site asked for this. Type the address into the browser instead of following a link to it."
            }
            Refusal::Method(_) => {
                "The viewer is read-only: it takes GET and HEAD, and POST for /commits/sessions/lookup alone."
            }
            Refusal::Path => "The viewer has no page with this address. Start at '/'.",
            Refusal::Value(rule) => {
                return write!(f, "A value in the address is not one that the viewer takes: {rule}.");
            }
        })
    }
}

/// What the request asks for, when the viewer listens on `port`. A request from elsewhere is refused before anything else
/// of it is looked at, then a path that there is not, then a method that the path does not have, then a value of the query.
pub fn route(request: &Request<'_>, port: u16) -> Result<Route, Refusal> {
    refuse_from_elsewhere(request, port)?;
    let (path, query) = request
        .target
        .split_once('?')
        .unwrap_or((request.target, ""));
    let segments = segments(path).ok_or(Refusal::Path)?;
    let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
    let (methods, found) = match segments.as_slice() {
        ["commits", "sessions", "lookup"] => {
            let most = MOST_LOOKED_UP;
            (Methods::Lookup, Ok(Route::Lookup { most }))
        }
        segments => (Methods::Read, page(segments, query)),
    };
    if found == Err(Refusal::Path) {
        return found;
    }
    let is_allowed = match methods {
        Methods::Read => matches!(request.method, "GET" | "HEAD"),
        Methods::Lookup => request.method == "POST",
    };
    if !is_allowed {
        return Err(Refusal::Method(methods));
    }
    found
}

/// The three refusals that keep a page on another site from reading transcripts through the browser of their owner.
fn refuse_from_elsewhere(request: &Request<'_>, port: u16) -> Result<(), Refusal> {
    let is_here = |host: &str| {
        let hosts = ["127.0.0.1", "localhost"];
        hosts.iter().any(|name| {
            let is_whole = host == format!("{name}:{port}");
            is_whole || (port == HTTP_PORT && host == *name)
        })
    };
    if !request.host.is_some_and(is_here) {
        return Err(Refusal::Host);
    }
    let is_own = |origin: &str| origin.strip_prefix("http://").is_some_and(is_here);
    if !request.origin.is_none_or(is_own) {
        return Err(Refusal::Origin);
    }
    let is_own = |site| matches!(site, "same-origin" | "none");
    if !request.sec_fetch_site.is_none_or(is_own) {
        return Err(Refusal::FetchSite);
    }
    Ok(())
}

fn page(segments: &[&str], query: &str) -> Result<Route, Refusal> {
    let commit = |id| CommitId::new(id).ok_or(Refusal::Path);
    Ok(match segments {
        [""] => Route::Commits(List::parse(query)?),
        ["view", "commit", id] => Route::Commit(commit(id)?),
        ["view", "session", name] => Route::Session {
            name: session(name)?,
            view: View::parse(query)?,
        },
        ["-", "assets", "viewer.css"] => Route::StyleSheet,
        ["commits", id] => Route::CommitSessions(commit(id)?),
        ["agent_sessions", name] => Route::AgentSession(session(name)?),
        ["-", "liveness"] => Route::Liveness,
        ["-", "readiness"] => Route::Readiness,
        _ => return Err(Refusal::Path),
    })
}

fn session(name: &str) -> Result<SessionName, Refusal> {
    // A key has a colon and an ID has none.
    let id = SessionId::new(name).map(SessionName::Id);
    let key = || SessionKey::new(name).map(SessionName::Key);
    id.or_else(key).ok_or(Refusal::Path)
}

/// The segments of a path, each decoded once, or none when one cannot be. A slash or a control character that was encoded
/// stays inside its segment, where no word, ID or key of a route has one.
fn segments(path: &str) -> Option<Vec<String>> {
    let segments = path.strip_prefix('/')?.split('/');
    segments
        .map(|segment| String::from_utf8(decoded(segment)?).ok())
        .collect()
}
