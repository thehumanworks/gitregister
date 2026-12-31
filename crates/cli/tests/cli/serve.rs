//! `serve`: the viewer over a real repository, spoken to through sockets. A test asks one thing after the other, and the
//! server answers in the thread of the test, so nothing here waits for a time to pass.

mod binary;
mod endpoints;
mod links;
mod pages;
mod still;

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};

use register_cli::Machine;
use register_cli::serve::Viewer;
use register_core::json::{Json, Limits as JsonLimits, parse};
use register_serve::{Key, Limits, answer_next};

use crate::{Fixture, PATIENCE, real};

/// Limits that a machine which does much else does not reach.
const PATIENT: Limits = Limits {
    first_byte: PATIENCE,
    send: PATIENCE,
    take: PATIENCE,
    ..Limits::VIEWER
};

const HTML: &str = "text/html; charset=utf-8";
const TEXT: &str = "text/plain; charset=utf-8";
const JSON: &str = "application/json";

/// The key of the server of a test.
const DIGITS: &str = "abababababababababababababababab";

/// An answer. Whoever reads one has seen that it has the headers that every answer has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    status: u16,
    content_type: String,
    head: String,
    body: String,
}

impl Reply {
    fn new(answer: &[u8]) -> Reply {
        let answer = String::from_utf8(answer.to_vec()).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        for fixed in [
            "Content-Security-Policy: default-src 'none'; style-src 'self'; font-src data:; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
            "X-Content-Type-Options: nosniff",
            "Referrer-Policy: no-referrer",
            "Cross-Origin-Resource-Policy: same-origin",
            "Cache-Control: no-store",
            "Connection: close",
        ] {
            assert_eq!(
                head.lines().filter(|line| *line == fixed).count(),
                1,
                "{head}"
            );
        }
        assert!(!head.contains("Access-Control"), "{head}");
        // Nothing that is ever sent has the key, or makes a browser keep it.
        assert!(!answer.contains(DIGITS), "{answer}");
        assert!(!head.to_lowercase().contains("cookie"), "{head}");
        let value = |name: &str| {
            let mut lines = head.lines().filter_map(|line| line.strip_prefix(name));
            lines.next().unwrap().to_string()
        };
        Reply {
            status: value("HTTP/1.1 ")[..3].parse().unwrap(),
            content_type: value("Content-Type: "),
            head: head.to_string(),
            body: body.to_string(),
        }
    }

    /// The body of an answer with this status and this type.
    #[track_caller]
    fn of(self, status: u16, content_type: &str) -> String {
        let found = (self.status, self.content_type.as_str());
        assert_eq!(found, (status, content_type), "{}", self.body);
        self.body
    }

    #[track_caller]
    pub fn page(self) -> String {
        self.of(200, HTML)
    }

    #[track_caller]
    fn json(self, status: u16) -> Json {
        let body = self.of(status, JSON);
        parse(body.trim_end().as_bytes(), JsonLimits::TRANSCRIPT_LINE).unwrap()
    }
}

/// The server on a free port.
struct Site<'m, M> {
    viewer: Viewer<'m, M>,
    listener: TcpListener,
    port: u16,
    key: Key,
}

impl<'m, M: Machine> Site<'m, M> {
    fn new(machine: &'m mut M) -> Site<'m, M> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        Site {
            viewer: Viewer::new(machine, "gitregister"),
            port: listener.local_addr().unwrap().port(),
            listener,
            key: Key::new([0xab; 16]),
        }
    }

    /// Sends a request, in which `HOST` stands for the header that a browser sends and `TOKEN` for the key in a header, and
    /// answers it.
    fn ask(&mut self, request: &str) -> Reply {
        let port = self.port;
        let request = request
            .replace("HOST", &format!("Host: 127.0.0.1:{port}\r\n"))
            .replace("TOKEN", &format!("Authorization: Bearer {DIGITS}\r\n"));
        std::thread::scope(|scope| {
            let client = scope.spawn(move || said(port, &request));
            answer_next(
                &self.listener,
                port,
                &self.key,
                &PATIENT,
                &mut |route, body| self.viewer.answer(&route, body),
            );
            Reply::new(&client.join().unwrap())
        })
    }

    fn get(&mut self, path: &str) -> Reply {
        self.ask(&request_for(path))
    }

    fn look_up(&mut self, body: &str) -> Reply {
        let length = body.len();
        self.ask(&format!(
            "POST /commits/sessions/lookup HTTP/1.1\r\nHOSTTOKENContent-Length: {length}\r\n\r\n{body}"
        ))
    }
}

/// The request for a page, whose path is below the key, or for an endpoint, which takes the key in a header.
fn request_for(path: &str) -> String {
    let endpoints = ["/commits/", "/agent_sessions/"];
    let probes = ["/-/liveness", "/-/readiness"];
    if endpoints.iter().any(|start| path.starts_with(start)) {
        format!("GET {path} HTTP/1.1\r\nHOSTTOKEN\r\n")
    } else if probes.contains(&path) {
        format!("GET {path} HTTP/1.1\r\nHOST\r\n")
    } else {
        format!("GET /{DIGITS}{path} HTTP/1.1\r\nHOST\r\n")
    }
}

/// All that a server answers to a request.
fn said(port: u16, request: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    answer
}

/// What a fixture answers to one path.
pub fn get(fixture: &Fixture, path: &str) -> Reply {
    Site::new(&mut real(&fixture.code)).get(path)
}

/// The text between the tags of a page, with a space for each tag, and with the characters that were written as entities.
pub fn read_aloud(page: &str) -> String {
    let mut text = String::new();
    for part in page.split('<') {
        let rest = part.split_once('>').map_or(part, |(_, rest)| rest);
        text.push(' ');
        text.push_str(rest);
    }
    let text = text.replace("&#39;", "'").replace("&quot;", "\"");
    let text = text
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Fails unless all of these are there, in this order.
#[track_caller]
fn assert_in_order(text: &str, parts: &[&str]) {
    let mut rest = text;
    for part in parts {
        let Some((_, after)) = rest.split_once(part) else {
            panic!("no '{part}' after what comes before it in: {text}");
        };
        rest = after;
    }
}
