//! `gitregister serve` as a process of a test, and an HTTP client for it that speaks through a socket and nothing else.
//!
//! Every answer that comes through [`Viewer::send`] is checked for what ARCHITECTURE §5.12 says of every answer: the
//! headers that it must have, those that it must never have, and that the key of the run is nowhere in it.
//!
//! No message of a failure holds a key: what is shown goes through [`masked`].

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::{Json, Repo};

/// The longest wait for the first line of `serve` and for one answer. It is far beyond what either needs.
const LIMIT: Duration = Duration::from_secs(60);

/// The headers of every answer (ARCHITECTURE §5.12, "No script").
pub const FIXED_HEADERS: [(&str, &str); 6] = [
    (
        "Content-Security-Policy",
        "default-src 'none'; style-src 'self'; font-src data:; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
    ),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("Cross-Origin-Resource-Policy", "same-origin"),
    ("Cache-Control", "no-store"),
    ("Connection", "close"),
];

/// `text` with every run of 24 to 39 hexadecimal digits taken out. The key of a run has 32, and the variants of it that
/// a test makes are near that; a commit ID has 40.
pub fn masked(text: &str) -> String {
    let mut out = String::new();
    let mut digits = String::new();
    for c in text.chars().chain(['\0']) {
        if c.is_ascii_hexdigit() {
            digits.push(c);
            continue;
        }
        match digits.len() {
            24..=39 => out.push_str(&format!("<{} digits>", digits.len())),
            _ => out.push_str(&digits),
        }
        digits.clear();
        if c != '\0' {
            out.push(c);
        }
    }
    out
}

/// One request, put together by the test. It has the right `Host` unless the test takes it away.
#[derive(Clone)]
pub struct Request {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(mut self, name: &str, value: &str) -> Request {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Without the headers of this name.
    pub fn without(mut self, name: &str) -> Request {
        self.headers
            .retain(|(other, _)| !other.eq_ignore_ascii_case(name));
        self
    }

    /// With this value for the header, in place of any other.
    pub fn with(self, name: &str, value: &str) -> Request {
        self.without(name).header(name, value)
    }

    pub fn method(mut self, method: &str) -> Request {
        self.method = method.to_string();
        self
    }

    /// The bytes that go over the connection.
    pub fn bytes(&self) -> Vec<u8> {
        let mut text = format!("{} {} HTTP/1.1\r\n", self.method, self.target);
        for (name, value) in &self.headers {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
        if !self.body.is_empty() || self.method == "POST" {
            text.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        text.push_str("\r\n");
        let mut bytes = text.into_bytes();
        bytes.extend_from_slice(&self.body);
        bytes
    }
}

/// One answer.
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    /// Reads the bytes of a connection that the server closed. `is_head`: the answer to a `HEAD`, which has no body.
    #[track_caller]
    pub fn parse(bytes: &[u8], is_head: bool) -> Answer {
        let shown = || masked(&String::from_utf8_lossy(&bytes[..bytes.len().min(400)]));
        let end = bytes
            .windows(4)
            .position(|four| four == b"\r\n\r\n")
            .unwrap_or_else(|| {
                panic!(
                    "{} bytes and no end of the headers: {}",
                    bytes.len(),
                    shown()
                )
            });
        let head = std::str::from_utf8(&bytes[..end]).expect("headers in UTF-8");
        let mut lines = head.split("\r\n");
        let first = lines.next().expect("a status line");
        let mut words = first.splitn(3, ' ');
        assert_eq!(words.next(), Some("HTTP/1.1"), "not HTTP/1.1: {}", shown());
        let status = words
            .next()
            .and_then(|status| status.parse().ok())
            .unwrap_or_else(|| panic!("no status: {}", shown()));
        let headers: Vec<(String, String)> = lines
            .map(|line| {
                let (name, value) = line
                    .split_once(':')
                    .unwrap_or_else(|| panic!("a header line without a colon: {}", masked(line)));
                (name.to_string(), value.trim().to_string())
            })
            .collect();
        let answer = Answer {
            status,
            headers,
            body: bytes[end + 4..].to_vec(),
        };
        if is_head {
            assert!(answer.body.is_empty(), "an answer to HEAD has a body");
        } else if let Some(length) = answer.header("Content-Length") {
            assert_eq!(
                length,
                answer.body.len().to_string(),
                "the body is not as long as the header says: {}",
                answer.shown()
            );
        }
        answer
    }

    /// The value of a header. A header that stands twice fails the test.
    #[track_caller]
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut values = self
            .headers
            .iter()
            .filter(|(other, _)| other.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str());
        let value = values.next();
        assert_eq!(values.next(), None, "{name} stands twice");
        value
    }

    /// The body as text.
    #[track_caller]
    pub fn text(&self) -> String {
        String::from_utf8(self.body.clone()).expect("a body in UTF-8")
    }

    /// The status and the start of the body, without a key.
    pub fn shown(&self) -> String {
        let text = String::from_utf8_lossy(&self.body);
        let start: String = text.chars().take(600).collect();
        format!(
            "{} ({} bytes) {}",
            self.status,
            self.body.len(),
            masked(&start)
        )
    }

    /// Checks the status.
    #[track_caller]
    pub fn is(&self, status: u16) -> &Answer {
        assert_eq!(self.status, status, "the wrong status: {}", self.shown());
        self
    }

    /// Checks for an answer that refuses: the status, `text/plain`, and one sentence that says why.
    #[track_caller]
    pub fn refused(&self, status: u16) -> &Answer {
        self.is(status);
        let kind = self.header("Content-Type").unwrap_or_default();
        assert!(
            kind.starts_with("text/plain"),
            "a refusal of the type {kind:?}: {}",
            self.shown()
        );
        let text = self.text();
        let text = text.trim_end();
        assert!(
            text.len() > 10 && !text.contains('\n'),
            "a refusal is one sentence: {}",
            self.shown()
        );
        self
    }

    /// Checks for the refusal of an endpoint that was asked with the right key: the status, and `{"error": …}` as JSON
    /// with one sentence.
    #[track_caller]
    pub fn refused_in_json(&self, status: u16) -> &Answer {
        self.is(status);
        let document = self.json();
        assert_eq!(document.keys(), ["error"], "{}", self.shown());
        let sentence = document.at("error").text();
        assert!(
            sentence.len() > 10 && !sentence.contains('\n'),
            "a refusal is one sentence: {}",
            self.shown()
        );
        self
    }

    /// Checks that the body holds `text`.
    #[track_caller]
    pub fn says(&self, text: &str) -> &Answer {
        assert!(
            crate::store::holds(&self.body, text),
            "the answer does not say {:?}: {}",
            masked(text),
            self.shown()
        );
        self
    }

    /// Checks that the body does not hold `text`.
    #[track_caller]
    pub fn hides(&self, text: &str) -> &Answer {
        assert!(
            !crate::store::holds(&self.body, text),
            "the answer says {:?}: {}",
            masked(text),
            self.shown()
        );
        self
    }

    /// The body as one JSON document, sent as JSON.
    #[track_caller]
    pub fn json(&self) -> Json {
        let kind = self.header("Content-Type").unwrap_or_default();
        assert!(
            kind.starts_with("application/json"),
            "JSON of the type {kind:?}: {}",
            self.shown()
        );
        Json::parse(&self.text())
            .unwrap_or_else(|why| panic!("not one JSON document ({why}): {}", self.shown()))
    }
}

/// A running `serve`. It is killed when the test ends, whatever happens.
pub struct Viewer {
    child: Child,
    pub port: u16,
    key: String,
    /// What it printed on standard output, up to the end of the first line.
    pub line: String,
    out: Option<JoinHandle<Vec<u8>>>,
    err: Option<JoinHandle<Vec<u8>>>,
}

impl Viewer {
    /// `serve --port 0` in a repository.
    #[track_caller]
    pub fn start(repo: &Repo) -> Viewer {
        Viewer::run(
            repo.env
                .register_command(&repo.dir, &["serve", "--port", "0"]),
        )
    }

    /// Any command that serves. The first line must hold the address.
    #[track_caller]
    pub fn run(mut command: Command) -> Viewer {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("serve can be started");
        let stdout = child.stdout.take().expect("standard output is a pipe");
        let mut stderr = child.stderr.take().expect("standard error is a pipe");
        let (sender, first) = channel();
        let out = std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut bytes = Vec::new();
            drop(reader.read_until(b'\n', &mut bytes));
            drop(sender.send(String::from_utf8_lossy(&bytes).into_owned()));
            drop(reader.read_to_end(&mut bytes));
            bytes
        });
        let err = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            drop(stderr.read_to_end(&mut bytes));
            bytes
        });
        // From here on the guard owns the process, so that no failure below leaves it running.
        let mut viewer = Viewer {
            child,
            port: 0,
            key: String::new(),
            line: String::new(),
            out: Some(out),
            err: Some(err),
        };
        viewer.line = match first.recv_timeout(LIMIT) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => panic!("serve printed no line within {LIMIT:?}"),
            Err(RecvTimeoutError::Disconnected) => String::new(),
        };
        if viewer.line.is_empty() {
            let (_, err) = viewer.stop();
            panic!("serve ended without a line: {}", masked(&err));
        }
        let shown = masked(&viewer.line);
        let address = viewer
            .line
            .split_once("http://127.0.0.1:")
            .unwrap_or_else(|| panic!("no address on the first line: {shown}"))
            .1;
        let (port, rest) = address.split_once('/').expect("a path in the address");
        viewer.port = port
            .parse()
            .unwrap_or_else(|_| panic!("no port in {shown}"));
        let (key, _) = rest
            .split_once('/')
            .unwrap_or_else(|| panic!("no slash after the key: {shown}"));
        assert!(
            key.len() == 32 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "the key is not 32 hexadecimal digits, but {} characters",
            key.len()
        );
        viewer.key = key.to_string();
        viewer
    }

    /// The key of the run. Never put it into a message.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The process ID.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// True while the server runs.
    pub fn runs(&mut self) -> bool {
        self.child
            .try_wait()
            .expect("the state of a child")
            .is_none()
    }

    /// Lets the server stand still, or go on again. While it stands it keeps all that it holds, and gives nobody up.
    #[track_caller]
    pub fn stand_still(&self, is_still: bool) {
        let signal = if is_still { "-STOP" } else { "-CONT" };
        let id = self.child.id().to_string();
        let sent = Command::new("kill").args([signal, &id]).status();
        assert!(sent.expect("`kill` starts").success(), "kill {signal}");
    }

    /// Ends the server and returns all that it wrote to standard output and standard error.
    pub fn stop(mut self) -> (String, String) {
        self.end();
        let read = |handle: Option<JoinHandle<Vec<u8>>>| {
            let bytes = handle.map(|h| h.join().expect("a reader"));
            String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned()
        };
        (read(self.out.take()), read(self.err.take()))
    }

    fn end(&mut self) {
        // The one error of either is that the program has ended already.
        drop(self.child.kill());
        drop(self.child.wait());
    }

    /// A `GET` of any target, with the right `Host` and no key.
    pub fn get(&self, target: &str) -> Request {
        Request {
            method: "GET".to_string(),
            target: target.to_string(),
            headers: vec![("Host".to_string(), format!("127.0.0.1:{}", self.port))],
            body: Vec::new(),
        }
    }

    /// A `GET` of a path under the key: `""` is the page of commits.
    pub fn get_page(&self, path: &str) -> Request {
        self.get(&format!("/{}/{path}", self.key))
    }

    /// A `GET` of an endpoint, with the key in its header.
    pub fn get_api(&self, target: &str) -> Request {
        self.get(target)
            .header("Authorization", &format!("Bearer {}", self.key))
    }

    /// The `POST` that looks up the sessions of commits, with the key in its header.
    pub fn post_lookup(&self, body: &[u8]) -> Request {
        let mut request = self
            .get_api("/commits/sessions/lookup")
            .method("POST")
            .header("Content-Type", "application/json");
        request.body = body.to_vec();
        request
    }

    /// The answer to a path under the key.
    #[track_caller]
    pub fn page(&self, path: &str) -> Answer {
        self.send(&self.get_page(path))
    }

    /// The answer of an endpoint.
    #[track_caller]
    pub fn api(&self, target: &str) -> Answer {
        self.send(&self.get_api(target))
    }

    /// The answer of the lookup for these commits.
    #[track_caller]
    pub fn lookup(&self, commits: &[&str]) -> Answer {
        let commits: Vec<String> = commits.iter().map(|id| format!("\"{id}\"")).collect();
        self.send(&self.post_lookup(format!("{{\"shas\":[{}]}}", commits.join(",")).as_bytes()))
    }

    /// Sends a request, reads the answer and checks what holds for every answer.
    #[track_caller]
    pub fn send(&self, request: &Request) -> Answer {
        let bytes = self.exchange(&request.bytes());
        let answer = Answer::parse(&bytes, request.method == "HEAD");
        self.check(&answer);
        answer
    }

    /// A new connection, with a limit on every read and write.
    #[track_caller]
    pub fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).expect("the server listens");
        stream
            .set_read_timeout(Some(LIMIT))
            .expect("a limit for reads");
        stream
            .set_write_timeout(Some(LIMIT))
            .expect("a limit for writes");
        stream
    }

    /// Sends bytes and returns all that comes back until the server closes the connection.
    #[track_caller]
    pub fn exchange(&self, bytes: &[u8]) -> Vec<u8> {
        let mut stream = self.connect();
        // A server that refuses early need not read all of it.
        drop(stream.write_all(bytes));
        read_to_end(&mut stream)
    }

    /// What ARCHITECTURE §5.12 says of every answer, whatever its status.
    #[track_caller]
    pub fn check(&self, answer: &Answer) {
        for (name, value) in FIXED_HEADERS {
            assert_eq!(
                answer.header(name),
                Some(value),
                "the header {name} of {}",
                answer.shown()
            );
        }
        for (name, value) in &answer.headers {
            let lower = name.to_ascii_lowercase();
            assert!(
                lower != "set-cookie" && lower != "location" && lower != "refresh",
                "an answer has the header {name}: {}",
                answer.shown()
            );
            assert!(
                !lower.starts_with("access-control-"),
                "an answer has the CORS header {name}: {}",
                answer.shown()
            );
            assert!(
                !value.contains(&self.key),
                "the header {name} holds the key: {}",
                answer.shown()
            );
        }
        assert!(
            answer.header("Allow").is_none() || answer.status == 405,
            "Allow stands on another answer than 405: {}",
            answer.shown()
        );
        assert!(
            !crate::store::holds(&answer.body, &self.key),
            "the body holds the key: {}",
            answer.shown()
        );
    }

    /// Checks that the server still answers, and in less than `limit`.
    #[track_caller]
    pub fn answers_within(&mut self, limit: Duration) {
        assert!(self.runs(), "the server has ended");
        let start = Instant::now();
        self.send(&self.get("/-/liveness")).is(200);
        let took = start.elapsed();
        assert!(took < limit, "the next request took {took:?}");
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.end();
    }
}

/// All bytes until the other side closes the connection. A reset after the answer ends it too.
#[track_caller]
pub fn read_to_end(stream: &mut TcpStream) -> Vec<u8> {
    let start = Instant::now();
    let mut bytes = Vec::new();
    let mut part = vec![0; 1 << 16];
    loop {
        match stream.read(&mut part) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&part[..n]),
            Err(why) if why.kind() == std::io::ErrorKind::Interrupted => {}
            Err(why)
                if matches!(
                    why.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                panic!("no end of the answer within {LIMIT:?}")
            }
            Err(_) => break,
        }
        assert!(start.elapsed() < LIMIT, "the answer does not end");
    }
    // The other side has gone; that this one cannot be shut down any more is no fault.
    drop(stream.shutdown(Shutdown::Both));
    bytes
}

/// The files below `dir` that hold `needle`, or whose path does, by their paths.
pub fn files_with(dir: &Path, needle: &str) -> Vec<String> {
    crate::store::files_below(dir)
        .into_iter()
        .filter(|path| {
            path.to_string_lossy().contains(needle)
                || std::fs::read(path).is_ok_and(|bytes| crate::store::holds(&bytes, needle))
        })
        .map(|path| masked(&path.display().to_string()))
        .collect()
}

/// `text` as a part of a query or of a path: every byte but letters, digits and `-._~` is written `%XX`.
pub fn encoded(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}
