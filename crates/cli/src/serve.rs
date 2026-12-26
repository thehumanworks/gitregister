//! `serve`: the local viewer (REQ-SERVE-001, ARCHITECTURE section 5.12).
//!
//! It only reads. Nothing here drains, takes a lock, fetches or makes anything, a register that went least of all: then
//! every answer says that there is none, and goes on doing so until there is one again.
//!
//! What a transcript holds is for the one who started the viewer, so a request needs the key that the printed address has.

mod api;
mod commits;
mod session;

use std::io::{ErrorKind, Write};
use std::net::{Ipv4Addr, TcpListener};

use register_core::event::EventName;
use register_core::http::{ContentType, Route, Status};
use register_host::{EntryKind, Host, HostError, Layout};
use register_serve::{Answer, Key, serve};

use crate::advice;
use crate::log::Out;
use crate::machine::Machine;
use crate::output;
use crate::place::{enter_store, no_register, there};
use crate::words::repeated;

/// The port that is taken when none is given: the one where the prototype of GitLab's viewer looks for a server.
const PORT: u16 = 7788;

/// The answer of `gitregister serve`, which there is only when it cannot serve.
pub fn run<M: Machine>(
    machine: &mut M,
    port: Option<&str>,
    out: &mut Out<'_>,
    program: &str,
) -> output::Answer {
    let (listener, port) = match listen(machine, port, program) {
        Ok(listening) => listening,
        Err(problem) => return output::Answer::failed(problem),
    };
    let key = match machine.random_bytes() {
        Ok(bytes) => Key::new(bytes),
        Err(error) => {
            return output::Answer::failed(format!(
                "there is no key that keeps other users of this machine out, so nothing is served: {}",
                advice::of_host(&error, program)
            ));
        }
    };
    let line = format!("{} (read-only; Ctrl-C stops it)\n", key.address(port));
    if out.write_all(line.as_bytes()).is_err() || out.flush().is_err() {
        // Nobody knows the address. `Out` still has the error, and whoever prints this answer finds it there.
        return output::Answer {
            page: Some(Box::new(|_| Ok(()))),
            ..output::Answer::done(Vec::new())
        };
    }
    let mut viewer = Viewer::new(machine, program);
    serve(&listener, port, &key, |route, body| {
        viewer.answer(&route, body)
    })
}

/// Takes the port, when there is a store to show.
fn listen(
    machine: &mut impl Machine,
    port: Option<&str>,
    program: &str,
) -> Result<(TcpListener, u16), String> {
    let port = match port {
        None => PORT,
        Some(given) => given.parse().map_err(|_| {
            format!(
                "--port takes a number from 0 to 65535, and '{}' is none. Run '{program} help serve'.",
                repeated(given)
            )
        })?,
    };
    enter_store(machine, program)?;
    let taken = |error: std::io::Error| match error.kind() {
        ErrorKind::AddrInUse => format!(
            "port {port} is taken: another program, or another '{program} serve', listens there. Give another one with --port, or --port 0 for one that is free."
        ),
        kind => format!(
            "cannot listen on port {port} of 127.0.0.1: {kind}. Give another one with --port, or --port 0 for one that is free."
        ),
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(taken)?;
    let port = listener.local_addr().map_err(taken)?.port();
    Ok((listener, port))
}

/// Why a request does not get what it asked for. The texts are for the one who asked.
#[derive(Debug)]
enum Problem {
    /// There is no such thing.
    NotFound(String),
    /// The body is not what it has to be.
    BadRequest(String),
    /// It cannot be told.
    Unavailable(String),
}

impl From<String> for Problem {
    fn from(problem: String) -> Problem {
        Problem::Unavailable(problem)
    }
}

/// Answers requests from what the register has at that moment. It keeps nothing from one to the next.
pub struct Viewer<'m, M> {
    machine: &'m mut M,
    program: &'m str,
}

impl<'m, M: Machine> Viewer<'m, M> {
    /// `program` is the name that the program was called by.
    pub fn new(machine: &'m mut M, program: &'m str) -> Viewer<'m, M> {
        Viewer { machine, program }
    }

    /// The answer to a request.
    pub fn answer(&mut self, route: &Route, body: &[u8]) -> Answer {
        let (machine, program) = (&mut *self.machine, self.program);
        let (content_type, found) = match route {
            Route::Commits(list) => (ContentType::Html, commits::list(machine, list, program)),
            Route::Commit(id) => (ContentType::Html, commits::one(machine, id, program)),
            Route::Session { name, view } => (
                ContentType::Html,
                session::page(machine, name, view, program),
            ),
            Route::Lookup { most } => (
                ContentType::Json,
                api::lookup(machine, body, *most, program),
            ),
            Route::CommitSessions(id) => {
                (ContentType::Json, api::sessions_of(machine, id, program))
            }
            Route::AgentSession(name) => (ContentType::Json, api::session(machine, name, program)),
            Route::Readiness => (ContentType::Text, api::readiness(machine, program)),
            // The server has these two by itself.
            Route::Liveness | Route::StyleSheet => {
                return Answer::sentence(Status::Ok, "ok");
            }
        };
        // What was read of a register that went meanwhile is chance (ARCHITECTURE section 5.9).
        let gone = no_register(self.machine, program);
        let found = gone.map_or(found, |problem| Err(Problem::Unavailable(problem)));
        let (status, sentence) = match found {
            Ok(body) => {
                return Answer {
                    status: Status::Ok,
                    content_type,
                    body,
                };
            }
            Err(Problem::NotFound(sentence)) => (Status::NotFound, sentence),
            Err(Problem::BadRequest(sentence)) => (Status::BadRequest, sentence),
            Err(Problem::Unavailable(sentence)) => (Status::ServiceUnavailable, sentence),
        };
        match content_type {
            ContentType::Json => Answer {
                status,
                content_type,
                body: api::error(sentence),
            },
            _ => Answer::sentence(status, &sentence),
        }
    }
}

/// How many events wait. As many of them are counted as `status` counts.
fn waiting(host: &mut impl Host, layout: &Layout, program: &str) -> Result<u64, Problem> {
    let mut count = 0;
    let events = format!("{}/events", layout.register());
    let seen = host.visit_dir(&events, &mut |name, kind| {
        let is_event = kind == EntryKind::File && name.and_then(EventName::parse).is_some();
        count += u64::from(is_event);
        count < register_host::MAX_DIR_ENTRIES as u64
    });
    let of_host = |error: HostError| advice::of_host(&error, program);
    there(seen).map_err(of_host)?;
    Ok(count)
}
