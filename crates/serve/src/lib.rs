//! The server of the local viewer over `std::net`: it reads a request, answers it and closes the connection, one after the
//! other (ARCHITECTURE section 5.12). What a request means is decided in `register_core::http`, and what the register says
//! is the business of the handler that the caller gives.
//!
//! Nothing here prints. What a client sent, or why its connection broke, is told to nobody.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod connection;
mod key;

use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use register_core::http::{self, ContentType, Route, Status};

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
    match listener.accept() {
        // An error says that the client has gone, which is no matter.
        Ok((stream, _)) => drop(connection::answer(&stream, port, key, limits, handler)),
        Err(_) => thread::sleep(PAUSE),
    }
}
