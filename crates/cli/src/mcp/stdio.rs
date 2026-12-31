//! Stdio framing, backpressure and cancellation (ARCHITECTURE §5.13, McpQueue).

use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use register_core::json::Json;
use register_core::mcp::{self, MAX_BYTES, Message, Tool};
use register_render::terminal::Safe;

#[cfg(test)]
mod tests;

const WAITING: usize = 8;

#[derive(PartialEq)]
enum State {
    Pending,
    Cancelled,
    Duplicate,
    Done,
}

struct Token(Mutex<State>);

impl Token {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

type Frame = (Message, Arc<Token>);

/// Read while a call is running. Only this thread can run a tool or write a reply.
pub(super) fn serve(
    input: Box<dyn Read + Send>,
    out: &mut dyn Write,
    transcripts: bool,
    mut call: impl FnMut(Tool) -> Result<Json, &'static str>,
) -> io::Result<()> {
    let (send, queue) = sync_channel::<Frame>(WAITING);
    let reader = thread::Builder::new().spawn(move || read(input, transcripts, send))?;
    for (message, token) in queue {
        let duplicate = {
            let mut state = token.state();
            if *state == State::Cancelled {
                *state = State::Done;
                continue;
            }
            *state == State::Duplicate
        };
        let reply = if duplicate {
            mcp::invalid()
        } else {
            match message {
                Message::Notice { .. } => continue,
                Message::Reply(reply) => reply,
                Message::Call { id, tool } => mcp::complete(id, call(tool)),
            }
        };
        let line = Safe::json(&reply.body);
        // Claim just before writing. Neither register nor output I/O holds the lock.
        if std::mem::replace(&mut *token.state(), State::Done) != State::Cancelled {
            writeln!(out, "{}", line.as_str())?;
            out.flush()?;
        }
    }
    // Only after the reader has closed the queue. On output failure stdin could still be blocked.
    reader
        .join()
        .map_err(|_| io::Error::other("MCP reader failed"))?
}

fn read(input: impl Read, transcripts: bool, send: SyncSender<Frame>) -> io::Result<()> {
    let mut input = BufReader::new(input);
    let mut pending: Vec<(Json, Arc<Token>)> = Vec::new();
    let mut line = Vec::new();
    while let Some(message) = receive(&mut input, &mut line, transcripts)? {
        if let Message::Notice { cancel } = message {
            if let Some(id) = cancel
                && let Some((_, token)) = pending.iter().find(|(key, _)| *key == id)
            {
                let mut state = token.state();
                if *state == State::Pending {
                    *state = State::Cancelled;
                }
            }
            continue;
        }
        let id = message.id().cloned();
        let token = Arc::new(Token(Mutex::new(State::Pending)));
        // Only the new token is locked while waiting for space. An earlier use of this ID
        // may end in that time, so settle duplication after admission and before Start.
        let mut state = token.state();
        if send.send((message, token.clone())).is_err() {
            break;
        }
        if let Some(id) = id {
            pending.retain(|(_, old)| *old.state() != State::Done);
            if pending.iter().any(|(key, _)| *key == id) {
                *state = State::Duplicate;
            } else {
                pending.push((id, token.clone()));
            }
        }
    }
    Ok(())
}

fn receive(
    input: &mut impl BufRead,
    line: &mut Vec<u8>,
    transcripts: bool,
) -> io::Result<Option<Message>> {
    // Allow CRLF as well as LF. Discard long frames in bounded pieces through the actual LF.
    let mut over = false;
    loop {
        line.clear();
        let mut part = input.by_ref().take((MAX_BYTES + 2) as u64);
        part.read_until(b'\n', line)?;
        if let Some(body) = line.strip_suffix(b"\n") {
            let body = body.strip_suffix(b"\r").unwrap_or(body);
            return Ok(Some(if over || body.len() > MAX_BYTES {
                Message::Reply(mcp::invalid())
            } else {
                mcp::decode(body, None, transcripts)
            }));
        }
        if part.limit() > 0 {
            return Ok(None); // EOF before the delimiter
        }
        over = true;
    }
}
