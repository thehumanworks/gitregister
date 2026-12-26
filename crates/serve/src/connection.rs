//! One connection, from the first byte of its request to the last of its answer.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use register_core::http::{
    ContentType, Parsed, Route, Status, read_request, refusing_answer, response_head,
};
use register_render::html::viewer::STYLE;

use crate::{Answer, Key, Limits, admitted};

/// How much is read at once.
const PIECE: usize = 16 * 1024;

/// The shortest and the longest time between two looks whether the client has taken something.
const FIRST_PAUSE: Duration = Duration::from_millis(1);
const LONGEST_PAUSE: Duration = Duration::from_millis(20);

const TOO_SLOW: &str = "The request did not arrive in the time that the viewer waits for one.";

/// How the reading of a request ended.
enum End {
    /// There is an answer for what was sent: it is whole, or is refused.
    Whole,
    /// The deadline passed, and something had been sent.
    TooSlow,
    /// The client sends no more, and what it sent is not whole. Or it never began.
    Gone,
}

/// Reads the request and answers it.
pub fn answer(
    stream: &TcpStream,
    port: u16,
    key: &Key,
    limits: &Limits,
    handler: &mut impl FnMut(Route, &[u8]) -> Answer,
) -> io::Result<()> {
    let mut bytes = Vec::new();
    let end = read(stream, limits, &mut bytes)?;
    // As much as is known of the method of a request that is not whole.
    let has_body = !bytes.starts_with(b"HEAD ");
    let (answer, has_more) = match (end, read_request(&bytes, &limits.request)) {
        (End::Gone, _) => return Ok(()),
        (_, Parsed::Request(request)) => (
            match admitted(&request, port, key) {
                Ok(route) => whole(&answer_to(route, request.body, handler), has_body),
                Err(refusal) => refusal.answer(has_body),
            },
            false,
        ),
        (_, Parsed::Refused(refusal)) => (refusal.answer(has_body), true),
        // Whoever was silent until the deadline is not waited for again.
        (_, Parsed::Incomplete) => (
            refusing_answer(Status::RequestTimeout, TOO_SLOW, has_body),
            false,
        ),
    };
    write(stream, &answer, Instant::now() + limits.take)?;
    if has_more {
        stream.shutdown(Shutdown::Write)?;
        discard(stream, Instant::now() + limits.discard)?;
    }
    Ok(())
}

fn answer_to(
    route: Route,
    body: &[u8],
    handler: &mut impl FnMut(Route, &[u8]) -> Answer,
) -> Answer {
    match route {
        Route::Liveness => Answer::sentence(Status::Ok, "ok"),
        Route::StyleSheet => Answer {
            status: Status::Ok,
            content_type: ContentType::Css,
            body: STYLE.as_bytes().to_vec(),
        },
        route => handler(route, body),
    }
}

/// The bytes of an answer. One to `HEAD` has the head that the one to `GET` has.
fn whole(answer: &Answer, has_body: bool) -> Vec<u8> {
    let length = answer.body.len() as u64;
    let mut bytes = response_head(answer.status, answer.content_type, length);
    if has_body {
        bytes.extend(&answer.body);
    }
    bytes
}

/// Reads until there is an answer for the bytes, or until a deadline: that of the first byte, then that of the request.
fn read(mut stream: &TcpStream, limits: &Limits, bytes: &mut Vec<u8>) -> io::Result<End> {
    let start = Instant::now();
    let mut piece = [0; PIECE];
    while matches!(read_request(bytes, &limits.request), Parsed::Incomplete) {
        let (limit, end) = match bytes.is_empty() {
            true => (limits.first_byte.min(limits.send), End::Gone),
            false => (limits.send, End::TooSlow),
        };
        let Some(left) = left(start + limit) else {
            return Ok(end);
        };
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut piece) {
            Ok(0) => return Ok(End::Gone),
            Ok(count) => bytes.extend(piece.iter().take(count)),
            Err(error) if is_to_repeat(&error) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(End::Whole)
}

/// Writes all of the answer, or as much as the client takes until the deadline. The time limit that a socket has by itself is
/// for one write and begins again whenever the client takes a byte, so the socket does not wait and this does.
fn write(mut stream: &TcpStream, mut bytes: &[u8], deadline: Instant) -> io::Result<()> {
    stream.set_nonblocking(true)?;
    let mut pause = FIRST_PAUSE;
    while !bytes.is_empty() {
        match stream.write(bytes) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(count) => {
                bytes = bytes.get(count..).unwrap_or_default();
                pause = FIRST_PAUSE;
            }
            Err(error) if is_to_repeat(&error) => {
                let left = left(deadline).ok_or(ErrorKind::TimedOut)?;
                thread::sleep(pause.min(left));
                pause = (pause * 2).min(LONGEST_PAUSE);
            }
            Err(error) => return Err(error),
        }
    }
    stream.set_nonblocking(false)
}

/// Reads what a client still sends after its answer, and forgets it. A connection that is closed over bytes that nobody read
/// is reset, and the client then loses the answer that says why.
fn discard(mut stream: &TcpStream, deadline: Instant) -> io::Result<()> {
    let mut piece = [0; PIECE];
    while let Some(left) = left(deadline) {
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut piece) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) if is_to_repeat(&error) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The time until a deadline, or none when it has passed. A socket takes no time limit of nothing.
fn left(deadline: Instant) -> Option<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    (!left.is_zero()).then_some(left)
}

/// Whether nothing went wrong and nothing happened either. Systems differ in what they call a time limit that passed.
fn is_to_repeat(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
    )
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, TcpListener};
    use std::os::fd::OwnedFd;

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(20);

    /// A socket that has no client, and says so to every read. No connection does that: one that broke says it once.
    fn broken() -> TcpStream {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        TcpStream::from(OwnedFd::from(listener))
    }

    // REQ-SERVE-003: a connection that is broken is given up at once, and not tried until its deadline.
    #[test]
    fn a_broken_connection_is_given_up() {
        let limits = Limits {
            first_byte: PATIENCE,
            send: PATIENCE,
            ..Limits::VIEWER
        };
        let found = read(&broken(), &limits, &mut Vec::new());
        assert_eq!(found.err().unwrap().kind(), ErrorKind::NotConnected);
        let found = discard(&broken(), Instant::now() + PATIENCE);
        assert_eq!(found.unwrap_err().kind(), ErrorKind::NotConnected);
    }

    // REQ-SERVE-003: a client that sends nothing after its refusal is waited for until the deadline, which is no error.
    #[test]
    fn a_silent_client_is_no_error() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let deadline = Instant::now() + Duration::from_millis(50);
        assert!(discard(&stream, deadline).is_ok());
        assert!(Instant::now() >= deadline);
        drop(client);
    }
}
