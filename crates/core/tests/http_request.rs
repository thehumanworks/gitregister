//! Reading a request from bytes, and the head of an answer (ARCHITECTURE section 5.12).

mod support;

use register_core::http::{
    ContentType, Limits, Methods, Parsed, Refusal, Request, Status, read_request, refusing_answer,
    response_head,
};
use support::{Rng, check};

const SMALL: &str = "GET / HTTP/1.1\r\nHost: localhost:7788\r\n\r\n";

fn read(bytes: &[u8]) -> Parsed<'_> {
    read_request(bytes, &Limits::VIEWER)
}

fn request(bytes: &[u8]) -> Request<'_> {
    match read(bytes) {
        Parsed::Request(request) => request,
        other => panic!("{other:?}"),
    }
}

fn status(bytes: &[u8]) -> Option<u16> {
    match read(bytes) {
        Parsed::Refused(refusal) => Some(refusal.status().code()),
        Parsed::Incomplete | Parsed::Request(_) => None,
    }
}

/// A request with these lines between its first line and the empty one.
fn with_lines(lines: &str) -> Vec<u8> {
    format!("GET / HTTP/1.1\r\n{lines}\r\n").into_bytes()
}

// REQ-SERVE-003, REQ-NFR-008
#[test]
fn a_request_has_the_parts_that_the_viewer_looks_at() {
    let bytes = "POST /commits/sessions/lookup?a=b HTTP/1.1\r\n\
        hOsT:127.0.0.1:7788\r\n\
        ORIGIN: \t http://localhost:7788 \t\r\n\
        Sec-Fetch-Site: same-origin\r\n\
        cookie: a=b; c=d \r\n\
        AUTHORIZATION: Bearer  x\r\n\
        User-Agent: caf\u{e9} : x\r\n\
        X-Empty:\r\n\
        Content-length: 5\r\n\
        \r\n\
        ab\0\u{e9}rest";
    let expected = Request {
        method: "POST",
        target: "/commits/sessions/lookup?a=b",
        host: Some("127.0.0.1:7788"),
        origin: Some("http://localhost:7788"),
        sec_fetch_site: Some("same-origin"),
        authorization: Some("Bearer  x"),
        json: false,
        mirrors: Default::default(),
        content_length: Some(5),
        body: "ab\0\u{e9}".as_bytes(),
    };
    assert!(request(bytes.as_bytes()) == expected);

    let least = request(b"GET / HTTP/1.0\r\n\r\n");
    let expected = Request {
        method: "GET",
        target: "/",
        host: None,
        origin: None,
        sec_fetch_site: None,
        authorization: None,
        json: false,
        mirrors: Default::default(),
        content_length: None,
        body: b"",
    };
    assert!(least == expected);
    // A value that is there and empty is not one that is missing.
    let empty = with_lines("Host:\r\nOrigin: \r\nSec-Fetch-Site:\t\r\n");
    let empty = request(&empty);
    let values = [empty.host, empty.origin, empty.sec_fetch_site];
    assert_eq!(values, [Some(""); 3]);
}

// REQ-SERVE-003, REQ-NFR-008
#[test]
fn a_request_that_is_not_well_formed_is_refused() {
    let first_lines = [
        "",
        " ",
        "GET",
        "GET /",
        "GET  / HTTP/1.1",
        "GET /  HTTP/1.1",
        " GET / HTTP/1.1",
        "GET / HTTP/1.1 ",
        "GET / x HTTP/1.1",
        "GET\t/ HTTP/1.1",
        "GET /\t HTTP/1.1",
        " / HTTP/1.1",
        "GET  HTTP/1.1",
        "G(T / HTTP/1.1",
        "G\u{e9}T / HTTP/1.1",
        "GET /\u{e9} HTTP/1.1",
        "GET /\u{7f} HTTP/1.1",
        "GET /\0 HTTP/1.1",
        "GET / HTTP/2.0",
        "GET / HTTP/1.2",
        "GET / HTTP/1.",
        "GET / HTTP/1.10",
        "GET / http/1.1",
        "GET / HTTP/0.9",
        "\r\nGET / HTTP/1.1",
        "GET / HTTP/1.1\r",
        "GET / HTTP\r/1.1",
    ];
    for line in first_lines {
        let bytes = format!("{line}\r\nHost: localhost:7788\r\n\r\n");
        assert_eq!(status(bytes.as_bytes()), Some(400), "{line:?}");
    }
    let header_lines = [
        "Host",
        ": x",
        "Host : localhost:7788",
        " Host: localhost:7788",
        "Host: localhost:7788\r\n folded",
        "Host: localhost:7788\r\n\tfolded: x",
        "Ho st: x",
        "Hos\u{e9}: x",
        "X: a\0b",
        "X: a\rb",
        "X: a\u{1b}b",
        "X: a\u{7f}b",
        "Transfer-Encoding: chunked",
        "transfer-encoding: identity",
        "Transfer-Encoding:",
        "Content-Length:",
        "Content-Length: +1",
        "Content-Length: -1",
        "Content-Length: 0x1",
        "Content-Length: 1 1",
        "Content-Length: 1, 1",
        "Content-Length: 1.0",
        "Content-Length: \u{661}",
        "Content-Length: 0\r\ncontent-length: 0",
        "Host: localhost:7788\r\nHOST: localhost:7788",
        "Origin: http://localhost:7788\r\nOrigin: http://localhost:7788",
        "Sec-Fetch-Site: none\r\nSec-Fetch-Site: none",
    ];
    for line in header_lines {
        let bytes = with_lines(&format!("{line}\r\n"));
        assert_eq!(status(&bytes), Some(400), "{line:?}");
    }
    // Bytes that are not UTF-8, and line feeds without what stands before them.
    for bytes in [
        &b"GET /\xff HTTP/1.1\r\n\r\n"[..],
        b"GET / HTTP/1.1\r\nCookie: \xe9\r\n\r\n",
        b"\xff\xfe\xfd\r\n",
        b"GET / HTTP/1.1\n\n",
        b"GET / HTTP/1.1\r\nHost: localhost:7788\n\r\n",
        b"GET / HTTP/1.1\r\nHost: localhost:7788\r\n\n",
        b"\n",
    ] {
        assert_eq!(status(bytes), Some(400), "{bytes:?}");
    }
}

// REQ-SERVE-003: a tab stands in a value, and a method that the viewer does not have is still a request.
#[test]
fn what_is_unusual_and_allowed_is_read() {
    let tab = with_lines("X: a\tb\r\n");
    assert_eq!(status(&tab), None);
    for method in ["OPTIONS", "get", "M-SEARCH", "!#$%&'*+-.^_`|~9"] {
        let bytes = format!("{method} * HTTP/1.1\r\n\r\n");
        let request = request(bytes.as_bytes());
        assert_eq!((request.method, request.target), (method, "*"));
    }
    let zeros = b"GET / HTTP/1.1\r\nContent-Length: 0003\r\n\r\nabcd";
    let zeros = request(zeros);
    assert_eq!((zeros.content_length, zeros.body), (Some(3), &b"abc"[..]));
}

// REQ-SERVE-003: 16 KiB for the request line and the headers with the empty line after them, 100 lines, 64 KiB of body.
#[test]
fn each_limit_holds_at_its_edge() {
    let limits = Limits::VIEWER;
    assert_eq!(
        (limits.head, limits.header_lines, limits.body),
        (16 * 1024, 100, 64 * 1024)
    );
    let head_of = |size: usize| {
        let around = with_lines("X: \r\n").len();
        with_lines(&format!("X: {}\r\n", "a".repeat(size - around)))
    };
    assert_eq!(head_of(16 * 1024).len(), 16 * 1024);
    assert_eq!(status(&head_of(16 * 1024)), None);
    request(&head_of(16 * 1024));
    assert_eq!(status(&head_of(16 * 1024 + 1)), Some(431));
    // The whole limit without an end cannot have one any more, and one byte less can.
    let endless = "a".repeat(16 * 1024);
    assert_eq!(status(endless.as_bytes()), Some(431));
    assert!(read(&endless.as_bytes()[1..]) == Parsed::Incomplete);

    request(&with_lines(&"X: a\r\n".repeat(100)));
    assert_eq!(status(&with_lines(&"X: a\r\n".repeat(101))), Some(431));

    let with_body = |stated: &str, size: usize| {
        let mut bytes = with_lines(&format!("Content-Length: {stated}\r\n"));
        bytes.extend("b".repeat(size).bytes());
        bytes
    };
    assert_eq!(request(&with_body("65536", 65536)).body.len(), 65536);
    // What is too long is refused when it is announced, before it comes.
    assert_eq!(status(&with_body("65537", 0)), Some(413));
    let huge = "9".repeat(40);
    assert_eq!(status(&with_body(&huge, 0)), Some(413));
    // The body does not count as a part of the head, and the head not as one of the body.
    let mut both = head_of(16 * 1024 - 23);
    both.truncate(both.len() - 2);
    both.extend(b"Content-Length: 65536\r\n\r\n");
    assert_eq!(both.len(), 16 * 1024);
    both.extend("b".repeat(65536).bytes());
    assert_eq!(request(&both).body.len(), 65536);
}

// REQ-SERVE-003
#[test]
fn a_request_is_incomplete_until_its_last_byte() {
    let with_body = "POST /commits/sessions/lookup HTTP/1.1\r\nHost: localhost:7788\r\nContent-Length: 11\r\n\r\n{\"shas\":[]}";
    for whole in [SMALL, with_body] {
        let whole = whole.as_bytes();
        for end in 0..whole.len() {
            assert!(read(&whole[..end]) == Parsed::Incomplete, "{end}");
        }
        request(whole);
    }
}

// REQ-NFR-008: a flood is refused after the limits, whatever comes behind them. The time is linear: with a limit of
// eight megabytes, a function that looked at each line once more for each line would not end.
#[test]
fn a_flood_is_refused() {
    let without_end = vec![b'a'; 1024 * 1024];
    assert_eq!(status(&without_end), Some(431));
    let mut long_header = b"GET / HTTP/1.1\r\nX: ".to_vec();
    long_header.extend(&without_end);
    assert_eq!(status(&long_header), Some(431));
    assert_eq!(status(&with_lines(&"X:\r\n".repeat(10_000))), Some(431));
    assert_eq!(status(&b"\xff".repeat(1024 * 1024)), Some(431));
    assert_eq!(status(&b"\r\n".repeat(1024 * 1024)), Some(400));

    let wide = Limits {
        head: 8 * 1024 * 1024,
        header_lines: usize::MAX,
        body: 0,
    };
    let lines = with_lines(&"X:\r\n".repeat(2 * 1024 * 1024 - 5));
    assert!(matches!(read_request(&lines, &wide), Parsed::Request(_)));
}

/// Pieces that requests are made of, and pieces that break them.
const PIECES: &[&[u8]] = &[
    b"GET / HTTP/1.1\r\n",
    b"POST /x HTTP/1.1\r\n",
    b"Host: a\r\n",
    b"Origin: b\r\n",
    b"Content-Length: 3\r\n",
    b"Content-Length: 99\r\n",
    b"X: y\r\n",
    b"X: y\r\n",
    b"\r\n",
    b"\r\n",
    b"\r",
    b"\n",
    b" ",
    b":",
    b"a",
    b"\xff",
    b"\0",
];

// REQ-SERVE-003, REQ-NFR-008: once there is an answer it stays, whatever comes after, and it does not depend on how the
// bytes were cut. No input makes the reader panic.
#[test]
fn an_answer_does_not_change_when_more_bytes_come() {
    let limits = Limits {
        head: 64,
        header_lines: 3,
        body: 8,
    };
    let generate = |rng: &mut Rng, size: usize| {
        let mut bytes = Vec::new();
        if rng.below(4) > 0 {
            bytes.extend(PIECES[rng.below(2)]);
        }
        for _ in 0..size {
            bytes.extend(*rng.pick(PIECES));
        }
        bytes
    };
    check(4000, 12, generate, |bytes: &Vec<u8>| {
        let mut settled: Option<Parsed<'_>> = None;
        (0..=bytes.len()).all(|end| {
            let now = read_request(&bytes[..end], &limits);
            if let Some(before) = &settled {
                return *before == now;
            }
            if now != Parsed::Incomplete {
                settled = Some(now);
                return true;
            }
            // It does not wait for ever.
            end < limits.head + limits.body
        })
    });
}

// REQ-NFR-006: what a request asks for can be a text of a transcript, so it is not in a message by accident.
#[test]
fn a_request_does_not_show_itself() {
    let bytes = "POST /view?find=made-up HTTP/1.1\r\nHost: made-up\r\nOrigin: made-up\r\n\
        Mcp-Name: made-up\r\nMcp-Method: made-up\r\nMCP-Protocol-Version: made-up\r\n\
        Sec-Fetch-Site: made-up\r\nCookie: made-up\r\nAuthorization: made-up\r\nContent-Length: 7\r\n\r\nmade-up";
    let shown = format!("{:?}", read(bytes.as_bytes()));
    assert!(!shown.contains("made-up"), "{shown}");
    assert!(shown.contains("body: 7"), "{shown}");
}

// REQ-SERVE-003: the policy that allows no script stands on every answer, whatever its status is.
#[test]
fn every_answer_has_the_same_headers() {
    let statuses = [
        (Status::Ok, "200 OK"),
        (Status::Accepted, "202 Accepted"),
        (Status::BadRequest, "400 Bad Request"),
        (Status::Unauthorized, "401 Unauthorized"),
        (Status::Forbidden, "403 Forbidden"),
        (Status::NotFound, "404 Not Found"),
        (
            Status::MethodNotAllowed(Methods::Read),
            "405 Method Not Allowed",
        ),
        (
            Status::MethodNotAllowed(Methods::Lookup),
            "405 Method Not Allowed",
        ),
        (Status::RequestTimeout, "408 Request Timeout"),
        (Status::ContentTooLarge, "413 Content Too Large"),
        (Status::UnsupportedMediaType, "415 Unsupported Media Type"),
        (
            Status::HeaderFieldsTooLarge,
            "431 Request Header Fields Too Large",
        ),
        (Status::ServiceUnavailable, "503 Service Unavailable"),
    ];
    let types = [
        (ContentType::Html, "text/html; charset=utf-8"),
        (ContentType::Css, "text/css; charset=utf-8"),
        (ContentType::Json, "application/json"),
        (ContentType::Text, "text/plain; charset=utf-8"),
    ];
    for (status, line) in statuses {
        // The one header that one answer alone has.
        let allow = match status {
            Status::Unauthorized => "WWW-Authenticate: Bearer\r\n",
            Status::MethodNotAllowed(Methods::Read) => "Allow: GET, HEAD\r\n",
            Status::MethodNotAllowed(Methods::Lookup) => "Allow: POST\r\n",
            _ => "",
        };
        for (content_type, name) in types {
            for length in [0, 1234, u64::MAX] {
                let expected = format!(
                    "HTTP/1.1 {line}\r\n\
                    Content-Type: {name}\r\n\
                    Content-Length: {length}\r\n\
                    {allow}\
                    Content-Security-Policy: default-src 'none'; style-src 'self'; font-src data:; form-action 'self'; base-uri 'none'; frame-ancestors 'none'\r\n\
                    X-Content-Type-Options: nosniff\r\n\
                    Referrer-Policy: no-referrer\r\n\
                    Cross-Origin-Resource-Policy: same-origin\r\n\
                    Cache-Control: no-store\r\n\
                    Connection: close\r\n\
                    \r\n"
                );
                let head = response_head(status, content_type, length);
                assert_eq!(String::from_utf8(head).unwrap(), expected);
            }
        }
        assert!(line.starts_with(&status.code().to_string()));
    }
}

// REQ-SERVE-003: an answer that refuses is a sentence, and one to HEAD says how long it would be.
#[test]
fn a_refusal_is_a_sentence() {
    for (status, sentence) in [
        (Status::NotFound, "There is no \u{e9}."),
        (Status::MethodNotAllowed(Methods::Lookup), "No."),
        (Status::ServiceUnavailable, ""),
    ] {
        let body = format!("{sentence}\n");
        let mut expected = response_head(status, ContentType::Text, body.len() as u64);
        assert_eq!(refusing_answer(status, sentence, false), expected);
        expected.extend(body.as_bytes());
        assert_eq!(refusing_answer(status, sentence, true), expected);
    }
    // Those of this module have one of their own, of one line.
    for refusal in [
        Refusal::Malformed,
        Refusal::HeadTooLarge,
        Refusal::BodyTooLarge,
        Refusal::Host,
        Refusal::Method(Methods::Read),
        Refusal::Path,
        Refusal::Value("x"),
    ] {
        let sentence = refusal.to_string();
        assert!(sentence.ends_with('.') && !sentence.contains('\n'));
        for has_body in [false, true] {
            let answer = refusing_answer(refusal.status(), &sentence, has_body);
            assert_eq!(refusal.answer(has_body), answer);
        }
    }
    let codes = [
        Refusal::Malformed,
        Refusal::HeadTooLarge,
        Refusal::BodyTooLarge,
    ]
    .map(|refusal| (refusal.status().code(), refusal.to_string()));
    for ((code, sentence), (expected, word)) in codes.iter().zip([
        (400, "not one that the viewer can read"),
        (431, "headers"),
        (413, "body"),
    ]) {
        assert!(*code == expected && sentence.contains(word), "{sentence}");
    }
}
