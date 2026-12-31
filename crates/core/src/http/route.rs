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

/// Where a path is, which says how a request for it shows the key of the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Below a first segment that is the key: what a browser opens.
    BelowKey,
    /// At the root, with the key as a bearer token: what a program asks for.
    Endpoint,
    /// At the root, for whoever asks. It says nothing of what the register holds.
    Probe,
}

/// A row of the table of ARCHITECTURE section 5.12.
#[derive(Debug, Clone, Copy)]
pub struct Path {
    pub place: Place,
    /// Its segments, below the key when it is there.
    pub words: &'static [&'static str],
    /// Whether one more segment follows, which names a commit or a session.
    pub has_name: bool,
    pub methods: Methods,
    /// Makes the route from that name and the query.
    route: fn(&str, &str) -> Result<Route, Refusal>,
}

/// All that the viewer answers. A path that is not here is answered to nobody.
pub const PATHS: [Path; 9] = [
    Path {
        place: Place::BelowKey,
        words: &[""],
        has_name: false,
        methods: Methods::Read,
        route: |_, query| Ok(Route::Commits(List::parse(query)?)),
    },
    Path {
        place: Place::BelowKey,
        words: &["view", "commit"],
        has_name: true,
        methods: Methods::Read,
        route: |id, _| Ok(Route::Commit(commit(id)?)),
    },
    Path {
        place: Place::BelowKey,
        words: &["view", "session"],
        has_name: true,
        methods: Methods::Read,
        route: |name, query| {
            Ok(Route::Session {
                name: session(name)?,
                view: View::parse(query)?,
            })
        },
    },
    Path {
        place: Place::BelowKey,
        words: &["-", "assets", "viewer.css"],
        has_name: false,
        methods: Methods::Read,
        route: |_, _| Ok(Route::StyleSheet),
    },
    Path {
        place: Place::Endpoint,
        words: &["commits", "sessions", "lookup"],
        has_name: false,
        methods: Methods::Lookup,
        route: |_, _| {
            Ok(Route::Lookup {
                most: MOST_LOOKED_UP,
            })
        },
    },
    Path {
        place: Place::Endpoint,
        words: &["commits"],
        has_name: true,
        methods: Methods::Read,
        route: |id, _| Ok(Route::CommitSessions(commit(id)?)),
    },
    Path {
        place: Place::Endpoint,
        words: &["agent_sessions"],
        has_name: true,
        methods: Methods::Read,
        route: |name, _| Ok(Route::AgentSession(session(name)?)),
    },
    Path {
        place: Place::Probe,
        words: &["-", "liveness"],
        has_name: false,
        methods: Methods::Read,
        route: |_, _| Ok(Route::Liveness),
    },
    Path {
        place: Place::Probe,
        words: &["-", "readiness"],
        has_name: false,
        methods: Methods::Read,
        route: |_, _| Ok(Route::Readiness),
    },
];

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
    /// A request began but did not finish in time.
    Timeout,
    /// The request line and the headers are over a limit.
    HeadTooLarge,
    BodyTooLarge,
    /// The name that the request was sent to is not one of this machine.
    Host,
    /// A page from elsewhere sent it.
    Origin,
    /// The browser says that a page from elsewhere caused it.
    FetchSite,
    /// The request does not have the key of the run.
    NoKey,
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
            Refusal::Timeout => Status::RequestTimeout,
            Refusal::HeadTooLarge => Status::HeaderFieldsTooLarge,
            Refusal::BodyTooLarge => Status::ContentTooLarge,
            Refusal::NoKey => Status::Unauthorized,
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

/// What whoever gets no page can do. Nothing else that is sent leads to the first page, whose address holds the key.
pub const OPEN_THE_ADDRESS: &str = "Open the address that 'gitregister serve' printed.";

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sentence = match self {
            Refusal::Malformed => "The request is not one that the viewer can read.",
            Refusal::Timeout => {
                "The request did not arrive in the time that the viewer waits for one."
            }
            Refusal::HeadTooLarge => {
                "The address and the headers of the request are longer than the viewer takes."
            }
            Refusal::BodyTooLarge => "The body of the request is longer than the viewer takes.",
            Refusal::Host => {
                "Refused: the Host header is not 127.0.0.1 or localhost with the port of the viewer."
            }
            Refusal::Origin => {
                "Refused: the Origin header names a page that is not of this viewer."
            }
            Refusal::FetchSite => {
                "Refused: the Sec-Fetch-Site header says that a page of another site asked for this."
            }
            Refusal::NoKey => {
                "The viewer answers only the one who started it: open the address that 'gitregister serve' printed."
            }
            Refusal::Method(_) => {
                "The viewer is read-only: it takes GET and HEAD, and POST for /commits/sessions/lookup alone."
            }
            Refusal::Path => "The viewer has no page with this address.",
            Refusal::Value(rule) => {
                return write!(
                    f,
                    "A value in the address is not one that the viewer takes: {rule}."
                );
            }
        };
        f.write_str(sentence)?;
        match self {
            Refusal::Host | Refusal::Origin | Refusal::FetchSite | Refusal::Path => {
                write!(f, " {OPEN_THE_ADDRESS}")
            }
            _ => Ok(()),
        }
    }
}

/// What the request asks for, when the viewer listens on `port` and `is_key` knows the key of the run.
///
/// A request with the `Host` or the `Origin` of elsewhere is refused first. Then one without the key is, in the same way
/// whatever it asks for, so that it does not learn what there is. Only then the path is looked up, then who asks at the root,
/// then the method, then the values of the query.
pub fn route(
    request: &Request<'_>,
    port: u16,
    is_key: impl Fn(&str) -> bool,
) -> Result<Route, Refusal> {
    refuse_from_elsewhere(request, port)?;
    let target = request.target;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let path = path.strip_prefix('/');
    let below_key = path.and_then(|path| {
        let (first, rest) = path.split_once('/').unwrap_or((path, ""));
        // Where nothing follows the key, not even a slash, there is no page: its links would lead out of the key.
        is_key(first).then(|| (path != first).then_some(rest))
    });
    if let Some(rest) = below_key {
        let segments = rest.and_then(segments).ok_or(Refusal::Path)?;
        let found = find(&segments, |place| place == Place::BelowKey);
        return found.ok_or(Refusal::Path)?.answer(request, query);
    }
    let segments = path.and_then(segments).unwrap_or_default();
    let found = find(&segments, |place| place != Place::BelowKey);
    let is_probe = found
        .as_ref()
        .is_some_and(|found| found.path.place == Place::Probe);
    if !is_probe && !token(request).is_some_and(is_key) {
        return Err(Refusal::NoKey);
    }
    found.ok_or(Refusal::Path)?.answer(request, query)
}

/// A path of the table with the name that a request has in it.
struct Found<'s> {
    path: &'static Path,
    name: &'s str,
}

/// The path of the table that these segments are, among those of some places.
fn find(segments: &[String], is_there: impl Fn(Place) -> bool) -> Option<Found<'_>> {
    PATHS.iter().find_map(|path| {
        let (words, name) = match (path.has_name, segments) {
            (true, [words @ .., name]) => (words, name.as_str()),
            (true, []) => return None,
            (false, words) => (words, ""),
        };
        (is_there(path.place) && words == path.words).then_some(Found { path, name })
    })
}

impl Found<'_> {
    fn answer(&self, request: &Request<'_>, query: &str) -> Result<Route, Refusal> {
        let route = (self.path.route)(self.name, query);
        if route == Err(Refusal::Path) {
            return route;
        }
        // Whoever asks for a page has the key, so the address can be opened from a link in another program or page. No page
        // has a link to the others, so a browser asks for one only when somebody typed it.
        if self.path.place != Place::BelowKey && !own_site(request) {
            return Err(Refusal::FetchSite);
        }
        let is_allowed = match self.path.methods {
            Methods::Read => matches!(request.method, "GET" | "HEAD"),
            Methods::Lookup => request.method == "POST",
        };
        if !is_allowed {
            return Err(Refusal::Method(self.path.methods));
        }
        route
    }
}

fn own_site(request: &Request<'_>) -> bool {
    matches!(request.sec_fetch_site, None | Some("same-origin" | "none"))
}

impl Request<'_> {
    /// Admits a local JSON POST with this run's bearer. The MCP decoder checks the mirrors against the body.
    pub fn admit_mcp(&self, port: u16, is_key: impl Fn(&str) -> bool) -> Result<(), Status> {
        refuse_from_elsewhere(self, port).map_err(Refusal::status)?;
        if !own_site(self) {
            return Err(Status::Forbidden);
        }
        if !token(self).is_some_and(is_key) {
            return Err(Status::Unauthorized);
        }
        if self.target != "/mcp" {
            return Err(Status::NotFound);
        }
        if self.method != "POST" {
            return Err(Status::MethodNotAllowed(Methods::Lookup));
        }
        if !self.json {
            return Err(Status::UnsupportedMediaType);
        }
        Ok(())
    }
}

/// What a request has as a bearer token.
fn token<'a>(request: &Request<'a>) -> Option<&'a str> {
    let (scheme, token) = request.authorization?.split_once(' ')?;
    // The name of a scheme has no case (RFC 9110, section 11.1).
    let is_bearer = scheme.eq_ignore_ascii_case("Bearer");
    is_bearer.then(|| token.trim_start_matches(' '))
}

/// The refusals that keep a page on another site from reading transcripts through the browser of their owner, but for that of
/// `Sec-Fetch-Site`, which a request with the key in its path is spared.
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
    Ok(())
}

fn commit(id: &str) -> Result<CommitId, Refusal> {
    CommitId::new(id).ok_or(Refusal::Path)
}

fn session(name: &str) -> Result<SessionName, Refusal> {
    // A key has a colon and an ID has none.
    let id = SessionId::new(name).map(SessionName::Id);
    let key = || SessionKey::new(name).map(SessionName::Key);
    id.or_else(key).ok_or(Refusal::Path)
}

/// The segments of a path without its first slash, each decoded once, or none when one cannot be. A slash or a control character that was encoded
/// stays inside its segment, where no word, ID or key of a route has one.
fn segments(path: &str) -> Option<Vec<String>> {
    path.split('/')
        .map(|segment| String::from_utf8(decoded(segment)?).ok())
        .collect()
}
