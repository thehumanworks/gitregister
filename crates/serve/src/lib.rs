//! The local viewer and MCP over `std::net`: read a request, answer it and close the connection, one after the
//! other (ARCHITECTURE sections 5.12 and 5.13). What a request means is decided in `register_core`, and what the register says
//! is the business of the handler that the caller gives.
//!
//! Nothing here prints. What a client sent, or why its connection broke, is told to nobody.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod connection;
mod key;
#[cfg(test)]
mod mcp_tests;

use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use register_core::http::{self, ContentType, Refusal, Request, Route, Status};
use register_core::json;
use register_core::mcp::{Mirrors, Reply};
use register_render::html::viewer::STYLE;

pub use key::{Key, admitted};

/// How long to wait after the system gave no connection. It has none to give when too many files are open, and then says so
/// at once and again and again.
const PAUSE: Duration = Duration::from_millis(50);

/// What one connection can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub request: http::Limits,
    /// How long a client can send nothing at all. A browser opens connections ahead that it may never use, and nobody else
    /// is answered while one is waited for.
    pub first_byte: Duration,
    /// How long a client has to send its whole request. Both count from the moment that the connection is taken.
    pub send: Duration,
    /// How long a client has to take its answer.
    pub take: Duration,
    /// How long is waited for the end of a request that was refused before it was whole.
    pub discard: Duration,
}

impl Limits {
    /// The limits of the viewer (ARCHITECTURE section 5.12).
    pub const VIEWER: Limits = Limits {
        request: http::Limits::VIEWER,
        first_byte: Duration::from_millis(500),
        send: Duration::from_secs(5),
        take: Duration::from_secs(30),
        discard: Duration::from_secs(1),
    };
}

/// What a handler answers.
pub struct Answer {
    pub status: Status,
    pub content_type: ContentType,
    pub body: Vec<u8>,
}

impl Answer {
    /// An answer of one sentence, as those that refuse have it.
    pub fn sentence(status: Status, sentence: &str) -> Answer {
        Answer {
            status,
            content_type: ContentType::Text,
            body: format!("{sentence}\n").into_bytes(),
        }
    }
}

/// Answers requests that have the key until the process ends. `port` is the one that `listener` has.
pub fn serve(
    listener: &TcpListener,
    port: u16,
    key: &Key,
    mut handler: impl FnMut(Route, &[u8]) -> Answer,
) -> ! {
    loop {
        answer_next(listener, port, key, &Limits::VIEWER, &mut handler);
    }
}

/// Waits for a connection and answers its request. The handler gets the route and the body, for everything but what is the
/// same whatever the register holds. Whatever goes wrong ends with this connection.
pub fn answer_next(
    listener: &TcpListener,
    port: u16,
    key: &Key,
    limits: &Limits,
    handler: &mut impl FnMut(Route, &[u8]) -> Answer,
) {
    next(listener, limits, |request| {
        let route = request.and_then(|r| admitted(&r, port, key).map(|route| (route, r.body)));
        match route {
            Err(why) => Answer::sentence(why.status(), &why.to_string()),
            Ok((Route::Liveness, _)) => Answer::sentence(Status::Ok, "ok"),
            Ok((Route::StyleSheet, _)) => Answer {
                status: Status::Ok,
                content_type: ContentType::Css,
                body: STYLE.as_bytes().to_vec(),
            },
            Ok((route, body)) => handler(route, body),
        }
    });
}

/// Serves only authenticated POST /mcp. The handler checks the mirrors before dispatching a call.
pub fn serve_mcp(
    listener: &TcpListener,
    port: u16,
    key: &Key,
    mut handler: impl FnMut(&[u8], Mirrors<'_>) -> Option<Reply>,
) -> ! {
    loop {
        answer_mcp(listener, port, key, &mut handler);
    }
}

fn answer_mcp(
    listener: &TcpListener,
    port: u16,
    key: &Key,
    handler: &mut impl FnMut(&[u8], Mirrors<'_>) -> Option<Reply>,
) {
    next(listener, &Limits::VIEWER, |request| {
        let admitted = request.map_err(Refusal::status).and_then(|request| {
            request.admit_mcp(port, |token| key.is(token))?;
            Ok(request)
        });
        let request = match admitted {
            Ok(request) => request,
            Err(status) => {
                return Answer::sentence(
                    status,
                    "Use POST /mcp with JSON and the bearer printed at startup.",
                );
            }
        };
        let (status, body) = match handler(request.body, request.mirrors) {
            Some(reply) => (reply.status, json::write(&reply.body).into_bytes()),
            None => (Status::Accepted, Vec::new()),
        };
        Answer {
            status,
            content_type: ContentType::Json,
            body,
        }
    });
}

fn next(
    listener: &TcpListener,
    limits: &Limits,
    handler: impl FnOnce(Result<Request<'_>, Refusal>) -> Answer,
) {
    match listener.accept() {
        // An error says that the client has gone, which is no matter.
        Ok((stream, _)) => drop(connection::answer(&stream, limits, handler)),
        Err(_) => thread::sleep(PAUSE),
    }
}
