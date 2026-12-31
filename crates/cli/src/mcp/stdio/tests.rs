//! Exercise the reader and writer with the reader stopped at known frame boundaries.

use std::io::{self, Cursor, Read, Write};
use std::sync::mpsc;
use std::time::Duration;

use register_core::json::{self, Json, Limits};
use register_core::mcp::{MAX_BYTES, Tool};
use register_render::terminal::Safe;

use super::serve;

fn call(id: &str, offset: usize) -> String {
    let meta = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}"#;
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{{meta},"name":"list_sessions","arguments":{{"offset":{offset}}}}}}}"#
    ) + "\n"
}

fn cancel(id: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"notifications/cancelled","params":{{"requestId":{id}}}}}"#
    ) + "\n"
}

fn offset(tool: Tool) -> usize {
    let Tool::ListSessions { page } = tool else {
        panic!()
    };
    page.offset
}

struct Step<F>(F);
impl<F: FnMut()> Read for Step<F> {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        (self.0)();
        Ok(0)
    }
}

// A timeout turns a deadlock into a test failure. Only the two rendezvous order the steps.
const TIMEOUT: Duration = Duration::from_secs(10);

fn gated(first: String, rest: String) -> (Box<dyn Read + Send>, impl FnOnce()) {
    let (start, wait) = mpsc::channel();
    let (end, done) = mpsc::channel();
    let input = Cursor::new(first)
        .chain(Step(move || wait.recv_timeout(TIMEOUT).unwrap()))
        .chain(Cursor::new(rest))
        .chain(Step(move || end.send(()).unwrap()));
    (Box::new(input), move || {
        start.send(()).unwrap();
        done.recv_timeout(TIMEOUT).unwrap();
    })
}

#[derive(Default)]
struct Output {
    bytes: Vec<u8>,
    replies: Vec<(Option<String>, Option<i64>)>,
    first_write: Option<Box<dyn FnOnce()>>,
}

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if let Some(on_write) = self.first_write.take() {
            on_write();
        }
        self.bytes.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        let line = self.bytes.strip_suffix(b"\n").unwrap();
        let reply = json::parse(line, Limits::TRANSCRIPT_LINE).unwrap();
        assert_eq!(line, Safe::json(&reply).as_str().as_bytes());
        let id = reply.get("id").map(json::write);
        let code = reply
            .get("error")
            .map(|e| e.get("code").unwrap().as_i64().unwrap());
        self.replies.push((id, code));
        self.bytes.clear();
        Ok(())
    }
}

fn success(id: &str) -> (Option<String>, Option<i64>) {
    (Some(id.to_owned()), None)
}

const INVALID: (Option<String>, Option<i64>) = (None, Some(-32600));

fn run(input: Box<dyn Read + Send>, during_first_call: impl FnOnce()) -> (Vec<usize>, Output) {
    let mut release = Some(during_first_call);
    let mut calls = Vec::new();
    let mut out = Output::default();
    serve(input, &mut out, false, |tool| {
        calls.push(offset(tool));
        if let Some(send) = release.take() {
            send();
        }
        Ok(Json::Null)
    })
    .unwrap();
    (calls, out)
}

// REQ-MCP-001, REQ-MCP-003, REQ-NFR-008
#[test]
fn only_complete_frames_within_the_limit_can_run() {
    for end in ["\n", "\r\n"] {
        let mut exact = call("1", 1).trim_end().to_owned();
        exact.push_str(&" ".repeat(MAX_BYTES - exact.len()));
        assert_eq!(exact.len(), MAX_BYTES);
        let over = format!("{exact} ");
        assert_eq!(over.len(), MAX_BYTES + 1);
        let long = " ".repeat(10 * MAX_BYTES);
        let lines = format!("{exact}{end}{over}{end}{exact}{long}{end}");
        for tail in [exact.clone(), format!("{exact}{long}")] {
            let bytes = [
                lines.as_bytes(),
                b"\xff\n",
                call(r#""\u202e""#, 2).as_bytes(),
                tail.as_bytes(),
            ]
            .concat();
            let (calls, out) = run(Box::new(Cursor::new(bytes)), || {});
            assert_eq!(calls, [1, 2]);
            assert_eq!(
                out.replies,
                [
                    success("1"),
                    INVALID,
                    INVALID,
                    (None, Some(-32700)),
                    success("\"\u{202e}\"")
                ]
            );
        }
    }
}

// model: McpQueue.BoundedInOrder
// REQ-MCP-003
#[test]
fn bounded_in_order() {
    assert_eq!(super::WAITING, 8);
    for count in [1, 7, 8, 9, 10, 24] {
        // Fill up to eight places while call 0 is running. Frame 9 can reuse its ID:
        // it cannot enter the queue until the worker has claimed the first reply.
        let id = |i: usize| if i == 9 { 0 } else { i }.to_string();
        let split = count.min(9);
        let waiting: String = (1..split).map(|i| call(&id(i), i)).collect();
        let tail: String = (split..count).map(|i| call(&id(i), i)).collect();
        let (input, release) = gated(call("0", 0), waiting);
        let (calls, out) = run(Box::new(input.chain(Cursor::new(tail))), release);
        assert_eq!(calls, (0..count).collect::<Vec<_>>());
        assert_eq!(
            out.replies,
            (0..count).map(|i| success(&id(i))).collect::<Vec<_>>()
        );
    }
}

// model: McpQueue.OneReplyPerFrame
// REQ-MCP-003
#[test]
fn one_reply_per_frame() {
    for duplicate in ["1", "2"] {
        for cancel_id in ["1", "2", "3"] {
            let rest = call("2", 2) + &cancel(cancel_id) + &call(duplicate, 3);
            let (input, release) = gated(call("1", 1), rest);
            let (calls, out) = run(input, release);
            let mut expected = Vec::new();
            if cancel_id != "1" {
                expected.push(success("1"));
            }
            if cancel_id != "2" {
                expected.push(success("2"));
            }
            expected.push(INVALID);
            assert_eq!(out.replies, expected);
            assert_eq!(
                calls,
                if cancel_id == "2" {
                    vec![1]
                } else {
                    vec![1, 2]
                }
            );
        }
    }

    // A ready protocol error also owns its readable ID until skipped or claimed.
    let error = "{\"jsonrpc\":\"2.0\",\"method\":\"ping\",\"id\":2}\n";
    let rest = error.to_string() + &call("2", 2) + &cancel("2");
    let (input, release) = gated(call("1", 1), rest);
    let (calls, out) = run(input, release);
    assert_eq!(calls, [1]);
    assert_eq!(out.replies, [success("1"), INVALID]);
}

// model: McpQueue.CancellationIsLocal
// REQ-MCP-003
#[test]
fn cancellation_is_local() {
    for cancel_id in ["1", r#""1""#, "3", "false"] {
        let ids = ["1", r#""1""#, "3"];
        let rest = call(ids[1], 2) + &call(ids[2], 3) + &cancel(cancel_id) + &cancel(cancel_id);
        let (input, release) = gated(call("1", 1), rest);
        let (calls, out) = run(input, release);
        let sent: Vec<_> = ids
            .into_iter()
            .filter(|id| *id != cancel_id)
            .map(success)
            .collect();
        assert_eq!(out.replies, sent);
        let ran: Vec<_> = (1..=3)
            .filter(|i| *i == 1 || ids[i - 1] != cancel_id)
            .collect();
        assert_eq!(calls, ran);

        // The first byte is already claimed, so a late cancellation cannot follow an ID into its next use.
        let (input, release) = gated(call("1", 1), cancel(cancel_id) + &call("1", 2));
        let mut out = Output {
            first_write: Some(Box::new(release)),
            ..Output::default()
        };
        serve(input, &mut out, false, |_| Ok(Json::Null)).unwrap();
        assert_eq!(out.replies, [success("1"), success("1")]);
    }

    // A response to another request establishes that the cancelled call has finished.
    let (first, release) = gated(call("0", 1), cancel("-0") + &call("2", 2));
    let (again, reuse) = gated(String::new(), call("0", 3));
    let mut out = Output {
        first_write: Some(Box::new(reuse)),
        ..Output::default()
    };
    let mut release = Some(release);
    serve(Box::new(first.chain(again)), &mut out, false, |_| {
        if let Some(send) = release.take() {
            send();
        }
        Ok(Json::Null)
    })
    .unwrap();
    assert_eq!(out.replies, [success("2"), success("0")]);
}

struct Broken(usize);
impl Write for Broken {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0 == 0 {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let count = self.0.min(bytes.len());
        self.0 -= count;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

// model: McpQueue.EveryFrameEnds
// REQ-MCP-003
#[test]
fn every_frame_ends() {
    for before_failure in [0, 1, usize::MAX] {
        let (close, wait) = mpsc::channel::<()>();
        let (end, done) = mpsc::channel();
        let input = Cursor::new(call("1", 1) + &call("2", 2)).chain(Step(move || {
            let _ = wait.recv();
        }));
        std::thread::spawn(move || {
            let mut calls = Vec::new();
            let result = serve(
                Box::new(input),
                &mut Broken(before_failure),
                false,
                |tool| {
                    calls.push(offset(tool));
                    Ok(Json::Null)
                },
            );
            end.send((result.unwrap_err().kind(), calls)).unwrap();
        });
        let (kind, calls) = done.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(kind, io::ErrorKind::BrokenPipe);
        assert_eq!(calls, [1]);
        drop(close);
    }
}
