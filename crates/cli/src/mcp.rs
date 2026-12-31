//! The MCP launcher. Only an admitted tool invocation opens the register (§5.13).

mod read;
mod stdio;

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::io::{self, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::time::{Duration, Instant};

use register_core::json::Json;
use register_core::mcp::{Message, Tool, complete, decode};
use register_serve::{Key, serve_mcp};

use crate::output::Answer;
use crate::{Machine, Request, table, text};

/// Serve on stdio unless the launcher chose loopback HTTP.
pub(super) fn run(
    machine: &mut impl Machine,
    request: &Request<'_>,
    out: &mut dyn Write,
    program: &str,
) -> Answer {
    let transcripts = request.has(&table::TRANSCRIPTS);
    let port = text(request.values(&table::MCP_PORT).next());
    if !request.has(&table::HTTP) {
        if port.is_some() {
            return Answer::failed(format!("--port needs --http. Run '{program} help mcp'."));
        }
        let input = machine.input();
        let call = dispatcher(machine, program);
        return match stdio::serve(input, out, transcripts, call) {
            Ok(()) => Answer::done(Vec::new()),
            Err(error) => io_failure(error),
        };
    }

    let Ok(port) = port.unwrap_or("0").parse::<u16>() else {
        return Answer::failed(format!(
            "--port takes a number from 0 to 65535. Run '{program} help mcp'."
        ));
    };
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) else {
        return Answer::failed(format!(
            "cannot listen on 127.0.0.1:{port}. Try another port or omit --port for a free one."
        ));
    };
    let Ok(address) = listener.local_addr() else {
        return Answer::failed(
            "cannot find the listening port. Try again or use stdio.".to_string(),
        );
    };
    let port = address.port();
    let Ok(bytes) = machine.random_bytes() else {
        return Answer::failed(
            "cannot make a random key for MCP. Check the system random source or use stdio."
                .to_string(),
        );
    };
    let key = Key::new(bytes);
    if let Err(error) = writeln!(out, "{}", key.mcp_address(port)).and_then(|()| out.flush()) {
        return io_failure(error);
    }
    let mut call = dispatcher(machine, program);
    serve_mcp(&listener, port, &key, |bytes, mirrors| {
        match decode(bytes, Some(mirrors), transcripts) {
            Message::Notice { .. } => None,
            Message::Reply(reply) => Some(reply),
            Message::Call { id, tool } => Some(complete(id, call(tool))),
        }
    })
}

fn io_failure(error: io::Error) -> Answer {
    match error.kind() {
        io::ErrorKind::BrokenPipe => Answer::done(Vec::new()),
        _ => Answer::failed(
            "MCP input or output failed. Check the connection and restart the server.".to_string(),
        ),
    }
}

type ResultOfCall = Result<Json, &'static str>;

fn dispatcher(machine: &mut impl Machine, program: &str) -> impl FnMut(Tool) -> ResultOfCall {
    limited(Instant::now, |tool| read::call(machine, program, tool))
}

/// Count starts, including reads that fail. A refusal neither opens the store nor extends the window.
fn limited(
    now: impl Fn() -> Instant,
    mut read: impl FnMut(Tool) -> ResultOfCall,
) -> impl FnMut(Tool) -> ResultOfCall {
    let mut starts = VecDeque::new();
    move |tool| {
        let time = now();
        while starts
            .front()
            .is_some_and(|&old| time.duration_since(old) >= Duration::from_secs(1))
        {
            starts.pop_front();
        }
        if starts.len() >= 20 {
            return Err("Too many tool calls. Retry in one second.");
        }
        starts.push_back(time);
        read(tool)
    }
}
