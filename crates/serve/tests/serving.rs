//! The loop of the viewer against plain sockets. Every limit is a parameter, and no test waits for the real ones.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use register_core::http::{
    ContentType, Limits as RequestLimits, Methods, PATHS, Place, Route, Status,
};
use register_serve::{Answer, Key, Limits, answer_next};

/// Long enough for whatever else the machine does.
const PATIENCE: Duration = Duration::from_secs(120);
const SHORT: Duration = Duration::from_millis(50);

/// Limits that no request of these tests reaches.
const PATIENT: Limits = Limits {
    request: RequestLimits::VIEWER,
    first_byte: PATIENCE,
    send: PATIENCE,
    take: PATIENCE,
    discard: PATIENCE,
};

fn listen() -> (TcpListener, u16) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    stream
}

const DIGITS: &str = "abababababababababababababababab";

fn key() -> Key {
    Key::new([0xab; 16])
}

/// Sends a request, in which `KEY` stands for the key, `HOST` for the headers that a program sends, and `BARE` for the same
/// without the key.
fn ask(port: u16, request: &str) -> TcpStream {
    let mut stream = connect(port);
    let request = request
        .replace("HOST", "BAREAuthorization: Bearer KEY\r\n")
        .replace("BARE", &format!("Host: 127.0.0.1:{port}\r\n"))
        .replace("KEY", DIGITS);
    stream.write_all(request.as_bytes()).unwrap();
    stream
}

fn all_of(mut stream: TcpStream) -> Vec<u8> {
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    answer
}

fn text_of(stream: TcpStream) -> String {
    String::from_utf8(all_of(stream)).unwrap()
}

/// Says which route was asked for, and what the body was.
fn echo(route: Route, body: &[u8]) -> Answer {
    Answer {
        status: Status::Ok,
        content_type: ContentType::Html,
        body: format!("{route:?} {}", String::from_utf8_lossy(body)).into_bytes(),
    }
}

/// The answer to one request.
fn answered(request: &str) -> String {
    let (listener, port) = listen();
    let server = thread::spawn(move || answer_next(&listener, port, &key(), &PATIENT, &mut echo));
    let client = ask(port, request);
    // A server that waits for more has all that comes.
    client.shutdown(Shutdown::Write).unwrap();
    let answer = text_of(client);
    server.join().unwrap();
    answer
}

const FIXED: &str = "Content-Security-Policy: default-src 'none'; style-src 'self'; font-src data:; form-action 'self'; base-uri 'none'; frame-ancestors 'none'\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";

// REQ-SERVE-002, REQ-SERVE-003: a handler gets the route and the body, and its answer has the fixed headers.
#[test]
fn a_request_gets_the_answer_of_the_handler() {
    let id = "a".repeat(40);
    let answer = answered(&format!("GET /commits/{id} HTTP/1.1\r\nHOST\r\n"));
    let body = format!("CommitSessions(CommitId(\"{id}\")) ");
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n{FIXED}",
        body.len()
    );
    assert_eq!(answer, head + &body);
    let answer =
        answered("POST /commits/sessions/lookup HTTP/1.1\r\nHOSTContent-Length: 4\r\n\r\nabcdef");
    assert!(answer.ends_with("Lookup { most: 500 } abcd"), "{answer}");
}

// REQ-SERVE-002: what needs no register is answered without the handler.
#[test]
fn the_constants_need_no_handler() {
    let mut never = |_: Route, _: &[u8]| -> Answer { panic!("nothing is to be read") };
    for (path, content_type, body) in [
        ("/-/liveness", "text/plain; charset=utf-8", "ok\n"),
        (
            "/KEY/-/assets/viewer.css",
            "text/css; charset=utf-8",
            register_render::html::viewer::STYLE,
        ),
    ] {
        let (listener, port) = listen();
        let client = ask(port, &format!("GET {path} HTTP/1.1\r\nHOST\r\n"));
        answer_next(&listener, port, &key(), &PATIENT, &mut never);
        let answer = text_of(client);
        let start = format!("HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\n");
        assert!(answer.starts_with(&start), "{answer}");
        assert!(answer.ends_with(&format!("{FIXED}{body}")), "{answer}");
    }
}

// REQ-SERVE-002: `HEAD` gets the head of the answer to `GET`, and nothing after it.
#[test]
fn head_gets_the_head() {
    for path in [
        "/KEY/",
        "/KEY/-/assets/viewer.css",
        "/KEY/nowhere",
        "/KEY/view/session/x",
        "/nowhere",
        "/-/liveness",
    ] {
        let rest = format!("{path} HTTP/1.1\r\nHOST\r\n");
        let whole = answered(&format!("GET {rest}"));
        let (head, body) = whole.split_once("\r\n\r\n").unwrap();
        assert!(!body.is_empty());
        assert_eq!(answered(&format!("HEAD {rest}")), format!("{head}\r\n\r\n"));
    }
    // A refusal of what cannot be read whole has no body for `HEAD` either.
    let long = "x".repeat(20_000);
    let answer = answered(&format!("HEAD /{long} HTTP/1.1\r\nHOST\r\n"));
    assert!(answer.starts_with("HTTP/1.1 431 "), "{answer}");
    assert!(answer.ends_with(FIXED), "{answer}");
}

// REQ-SERVE-003: the three refusals, before a path is looked at and before the handler is asked.
#[test]
fn what_comes_from_elsewhere_is_refused() {
    let mut never = |_: Route, _: &[u8]| -> Answer { panic!("nothing is to be read") };
    for (headers, name) in [
        ("Host: attacker.example\r\n", "Host"),
        ("Host: 127.0.0.1:1\r\n", "Host"),
        ("", "Host"),
        ("HOSTOrigin: http://attacker.example\r\n", "Origin"),
        ("HOSTOrigin: null\r\n", "Origin"),
        ("HOSTSec-Fetch-Site: cross-site\r\n", "Sec-Fetch-Site"),
        ("HOSTSec-Fetch-Site: same-site\r\n", "Sec-Fetch-Site"),
    ] {
        // The site that asks is judged at the root alone: a page has the key before it.
        let paths = match name {
            "Sec-Fetch-Site" => vec!["/-/liveness", "/agent_sessions/codex:a"],
            _ => vec![
                "/KEY/",
                "/KEY/nowhere",
                "/KEY/-/assets/viewer.css",
                "/nowhere",
                "/-/liveness",
                "/agent_sessions/codex:a",
            ],
        };
        for path in paths {
            let (listener, port) = listen();
            let client = ask(port, &format!("GET {path} HTTP/1.1\r\n{headers}\r\n"));
            answer_next(&listener, port, &key(), &PATIENT, &mut never);
            let answer = text_of(client);
            let start = "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain; charset=utf-8\r\n";
            assert!(answer.starts_with(start), "{headers}: {answer}");
            let sentence = format!("{FIXED}Refused: the {name} header ");
            assert!(answer.contains(&sentence), "{headers}: {answer}");
            assert!(!answer.contains("Access-Control"), "{answer}");
            assert!(!answer.contains("attacker"), "{answer}");
        }
    }
}

// REQ-SERVE-002, REQ-SERVE-003: no method that writes, and no path beside those of the table.
#[test]
fn other_methods_and_paths_are_refused() {
    for (first, status, allow) in [
        (
            "POST /KEY/",
            "405 Method Not Allowed",
            "Allow: GET, HEAD\r\n",
        ),
        (
            "DELETE /commits/HEX",
            "405 Method Not Allowed",
            "Allow: GET, HEAD\r\n",
        ),
        (
            "GET /commits/sessions/lookup",
            "405 Method Not Allowed",
            "Allow: POST\r\n",
        ),
        ("GET /KEY/metrics", "404 Not Found", ""),
        ("PUT /KEY/blobs/1", "404 Not Found", ""),
        ("GET /KEY/view/commit/main", "404 Not Found", ""),
        ("GET /KEY/?all=2", "400 Bad Request", ""),
        (
            "PUT /-/liveness",
            "405 Method Not Allowed",
            "Allow: GET, HEAD\r\n",
        ),
        // With the key in the header, too, there is nothing beside the table.
        ("GET /", "404 Not Found", ""),
        ("GET /metrics", "404 Not Found", ""),
        ("PUT /commits", "404 Not Found", ""),
        ("GET /commits/HEX/sessions", "404 Not Found", ""),
        ("OPTIONS *", "404 Not Found", ""),
        ("GET http://127.0.0.1/-/liveness", "404 Not Found", ""),
        ("GET http://127.0.0.1/commits/HEX", "404 Not Found", ""),
    ] {
        let first = first.replace("HEX", &"a".repeat(40));
        let answer = answered(&format!("{first} HTTP/1.1\r\nHOST\r\n"));
        assert!(
            answer.starts_with(&format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\n"
            )),
            "{answer}"
        );
        assert!(
            answer.contains(&format!("\r\n{allow}Content-Security-Policy")),
            "{answer}"
        );
    }
}

// REQ-SERVE-003: a request that stops half-way is answered 408 after the deadline, and the next one is served. The deadline
// is for the whole request: a byte now and then does not move it.
#[test]
fn a_request_has_one_deadline() {
    let short = Limits {
        send: SHORT,
        ..PATIENT
    };
    for start in [
        "G",
        "GET /KEY/ HT",
        "GET /KEY/ HTTP/1.1\r\nHOST",
        "POST /commits/sessions/lookup HTTP/1.1\r\nHOSTContent-Length: 9\r\n\r\nhalf",
    ] {
        let (listener, port) = listen();
        let halted = ask(port, start);
        let next = ask(port, "GET /KEY/ HTTP/1.1\r\nHOST\r\n");
        let since = Instant::now();
        answer_next(&listener, port, &key(), &short, &mut echo);
        assert!(since.elapsed() >= SHORT, "it did not wait");
        // The client is still there, and nobody waits for it once more.
        assert!(since.elapsed() < PATIENCE, "it waited twice");
        answer_next(&listener, port, &key(), &PATIENT, &mut echo);
        let answer = text_of(halted);
        assert!(
            answer.starts_with("HTTP/1.1 408 Request Timeout\r\n"),
            "{answer}"
        );
        assert!(answer.contains(FIXED), "{answer}");
        assert!(text_of(next).starts_with("HTTP/1.1 200 OK\r\n"));
    }

    let (listener, port) = listen();
    let mut slow = ask(port, "GET /KEY/");
    let drip = thread::spawn(move || {
        // It never ends by itself.
        while slow.write_all(b"x").is_ok() {
            thread::sleep(SHORT / 10);
        }
    });
    answer_next(&listener, port, &key(), &short, &mut echo);
    drip.join().unwrap();
}

// REQ-SERVE-003: a connection that says nothing gets no answer, and holds the next request only for the time that the first
// byte has. The time that a whole request has would be the end of this test.
#[test]
fn a_silent_connection_is_closed() {
    let first_byte = Duration::from_millis(500);
    assert_eq!(Limits::VIEWER.first_byte, first_byte);
    let limits = Limits {
        first_byte,
        ..PATIENT
    };
    let (listener, port) = listen();
    let silent = connect(port);
    let next = ask(port, "GET /KEY/ HTTP/1.1\r\nHOST\r\n");
    let since = Instant::now();
    answer_next(&listener, port, &key(), &limits, &mut echo);
    answer_next(&listener, port, &key(), &limits, &mut echo);
    let elapsed = since.elapsed();
    assert!(elapsed >= first_byte && elapsed < PATIENCE, "{elapsed:?}");
    assert_eq!(all_of(silent), b"");
    assert!(text_of(next).starts_with("HTTP/1.1 200 OK\r\n"));

    // One byte is enough to have the time of a whole request.
    let (listener, port) = listen();
    let mut slow = connect(port);
    slow.write_all(b"G").unwrap();
    let rest = thread::spawn(move || {
        thread::sleep(SHORT * 4);
        slow.write_all(format!("ET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes())
            .unwrap();
        text_of(slow)
    });
    let limits = Limits {
        first_byte: SHORT,
        ..PATIENT
    };
    // Whatever else the machine does, the byte is there before the connection is taken.
    answer_next(&listener, port, &key(), &limits, &mut echo);
    assert!(rest.join().unwrap().starts_with("HTTP/1.1 401 "));
}

/// All that is answered to a request, by a server whose handler must not be asked.
fn answered_alone(request: &str) -> String {
    let mut never = |_: Route, _: &[u8]| -> Answer { panic!("nothing is to be read") };
    let (listener, port) = listen();
    let client = ask(port, &request.replace("PORT", &port.to_string()));
    answer_next(&listener, port, &key(), &PATIENT, &mut never);
    text_of(client)
}

/// The names that a path of the table can end in: that of a commit, and that of a session.
fn names() -> [String; 2] {
    ["a".repeat(40), "codex:a.b".to_string()]
}

const METHODS: [&str; 8] = [
    "GET", "HEAD", "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "TRACE",
];

// REQ-SERVE-003: without the key there is one answer, to the byte, for every path of the table and every method, and for what
// is no path at all. It has nothing of the key. The paths are those of the table itself, so a new one is asked too.
#[test]
fn nothing_is_learned_without_the_key() {
    let whole = answered_alone("GET /nowhere HTTP/1.1\r\nBARE\r\n");
    let start = "HTTP/1.1 401 Unauthorized\r\nContent-Type: text/plain; charset=utf-8\r\n";
    assert!(whole.starts_with(start), "{whole}");
    assert!(whole.contains("\r\nWWW-Authenticate: Bearer\r\n"));
    assert!(whole.ends_with(
        "\r\n\r\nThe viewer answers only the one who started it: open the address that 'gitregister serve' printed.\n"
    ));
    assert!(!whole.contains(DIGITS));
    let head = whole.split_once("\r\n\r\n").unwrap().0;
    let head = format!("{head}\r\n\r\n");

    let probes = [["-", "liveness"], ["-", "readiness"]];
    let is_open = |words: &[&str]| probes.iter().any(|probe| probe == words);
    assert_eq!(PATHS.iter().filter(|path| is_open(path.words)).count(), 2);
    let mut paths = vec!["/nowhere".to_string(), "/view/commit/main".to_string()];
    for path in PATHS.iter().filter(|path| !is_open(path.words)) {
        let start = format!("/{}", path.words.join("/"));
        match path.has_name {
            true => paths.extend(names().map(|name| format!("{start}/{name}"))),
            false => paths.push(start),
        }
    }
    let wrong = DIGITS.replacen('a', "b", 1);
    let upper = DIGITS.to_uppercase();
    let segments = ["", &wrong, &DIGITS[..31], &upper, &format!("{DIGITS}a")];
    let headers = [
        String::new(),
        format!("Authorization: Bearer {wrong}\r\n"),
        format!("Authorization: Bearer {upper}\r\n"),
        format!("Authorization: Bearer {}\r\n", &DIGITS[..31]),
        "Authorization: Bearer\r\n".to_string(),
        "Authorization: Basic KEY\r\n".to_string(),
        "Cookie: gitregister-PORT=KEY\r\n".to_string(),
    ];
    for path in &paths {
        for method in METHODS {
            let expected = if method == "HEAD" { &head } else { &whole };
            let before = segments.iter().map(|segment| match *segment {
                "" => (path.clone(), headers[0].as_str()),
                segment => (format!("/{segment}{path}"), headers[0].as_str()),
            });
            let beside = headers.iter().map(|header| (path.clone(), header.as_str()));
            for (target, header) in before.chain(beside) {
                let request = format!("{method} {target} HTTP/1.1\r\nBARE{header}\r\n");
                assert_eq!(answered_alone(&request), *expected, "{request}");
            }
        }
    }
    // The two probes are answered all the same.
    let answer = answered_alone("GET /-/liveness HTTP/1.1\r\nBARE\r\n");
    assert!(answer.ends_with("\r\n\r\nok\n"), "{answer}");
}

// REQ-SERVE-003: the test above asks for paths that are answered to the one who has the key.
#[test]
fn every_path_is_answered_with_the_key() {
    for path in &PATHS {
        let start = match path.place {
            Place::BelowKey => format!("/KEY/{}", path.words.join("/")),
            Place::Endpoint | Place::Probe => format!("/{}", path.words.join("/")),
        };
        let method = match path.methods {
            Methods::Read => "GET",
            Methods::Lookup => "POST",
        };
        let targets = match path.has_name {
            true => names().map(|name| format!("{start}/{name}")).to_vec(),
            false => vec![start.clone()],
        };
        let is_answered = |target: &String| {
            let answer = answered(&format!("{method} {target} HTTP/1.1\r\nHOST\r\n"));
            answer.starts_with("HTTP/1.1 200 OK\r\n")
        };
        assert!(targets.iter().any(is_answered), "{start}");
    }
}

// REQ-SERVE-003: a browser sends a cookie of this address to every port of it, so no answer of any kind sets one, and none
// holds the key.
#[test]
fn no_answer_sets_a_cookie_or_holds_the_key() {
    let long = "x".repeat(20_000);
    let mut answers = Vec::new();
    for (status, request) in [
        (200, "GET /KEY/ HTTP/1.1\r\nBARE\r\n".to_string()),
        (
            200,
            "GET /KEY/-/assets/viewer.css HTTP/1.1\r\nBARE\r\n".to_string(),
        ),
        (
            200,
            "GET /agent_sessions/codex:a HTTP/1.1\r\nHOST\r\n".to_string(),
        ),
        (200, "GET /-/liveness HTTP/1.1\r\nHOST\r\n".to_string()),
        (400, "GET /KEY/?all=2 HTTP/1.1\r\nBARE\r\n".to_string()),
        (400, "GET /KEY/ x\r\n\r\n".to_string()),
        (401, "GET /x/KEY/ HTTP/1.1\r\nBARE\r\n".to_string()),
        (
            403,
            "GET /KEY/ HTTP/1.1\r\nBAREOrigin: null\r\n\r\n".to_string(),
        ),
        (404, "GET /KEY HTTP/1.1\r\nBARE\r\n".to_string()),
        (404, "GET /KEY/-/enter/KEY HTTP/1.1\r\nBARE\r\n".to_string()),
        (405, "POST /KEY/ HTTP/1.1\r\nBARE\r\n".to_string()),
        (
            413,
            "POST /KEY/ HTTP/1.1\r\nBAREContent-Length: 65537\r\n\r\n".to_string(),
        ),
        (431, format!("GET /KEY/{long} HTTP/1.1\r\nBARE\r\n")),
    ] {
        let cookie = format!("Cookie: gitregister-PORT={DIGITS}\r\n");
        for request in [request.replace("BARE", &format!("BARE{cookie}")), request] {
            answers.push((status, answered(&request)));
        }
    }
    let (listener, port) = listen();
    let halted = ask(port, "GET /KEY/ HT");
    let short = Limits {
        send: SHORT,
        ..PATIENT
    };
    answer_next(&listener, port, &key(), &short, &mut echo);
    answers.push((408, text_of(halted)));
    let mut fails = |_: Route, _: &[u8]| Answer {
        status: Status::ServiceUnavailable,
        ..echo(Route::Readiness, b"")
    };
    let client = ask(port, "GET /-/readiness HTTP/1.1\r\nBARE\r\n");
    answer_next(&listener, port, &key(), &PATIENT, &mut fails);
    answers.push((503, text_of(client)));
    for (status, answer) in answers {
        let start = format!("HTTP/1.1 {status} ");
        assert!(answer.starts_with(&start), "{status}: {answer}");
        let lower = answer.to_lowercase();
        assert!(!lower.contains("cookie"), "{answer}");
        assert!(!lower.contains(DIGITS), "{answer}");
    }
}

// REQ-SERVE-003: what is too large is refused before all of it was sent, and the client gets to read why although it goes on
// sending.
#[test]
fn what_is_too_large_is_refused() {
    let body = "x".repeat(65_537);
    let line = "X-A: b\r\n";
    for (rest, status) in [
        (
            format!("Content-Length: 65537\r\n\r\n{body}"),
            "413 Content Too Large",
        ),
        (
            format!("Content-Length: 4000000000\r\n\r\n{body}"),
            "413 Content Too Large",
        ),
        (
            format!("X: {body}\r\n\r\n"),
            "431 Request Header Fields Too Large",
        ),
        (
            line.repeat(100) + "\r\n",
            "431 Request Header Fields Too Large",
        ),
        (
            "Transfer-Encoding: chunked\r\n\r\n".to_string(),
            "400 Bad Request",
        ),
    ] {
        let first = "POST /commits/sessions/lookup HTTP/1.1";
        let answer = answered(&format!("{first}\r\nHOST{rest}"));
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status}\r\n")),
            "{answer}"
        );
    }
    // The largest body that is taken.
    let answer = answered(&format!(
        "POST /commits/sessions/lookup HTTP/1.1\r\nHOSTContent-Length: 65536\r\n\r\n{}",
        &body[1..]
    ));
    assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
}

// REQ-SERVE-003: a client that sends all of a body before it reads can do so after the refusal, and then reads it. One that
// never stops sending is left alone after a while.
#[test]
fn what_follows_a_refusal_is_taken_for_a_while() {
    let start = "POST /commits/sessions/lookup HTTP/1.1\r\nHOSTContent-Length: 4000000000\r\n\r\n";
    let (listener, port) = listen();
    let server = thread::spawn(move || answer_next(&listener, port, &key(), &PATIENT, &mut echo));
    let mut client = ask(port, start);
    let piece = vec![b'x'; 1 << 20];
    for _ in 0..16 {
        client.write_all(&piece).unwrap();
    }
    client.shutdown(Shutdown::Write).unwrap();
    assert!(text_of(client).starts_with("HTTP/1.1 413 Content Too Large\r\n"));
    server.join().unwrap();

    let short = Limits {
        discard: SHORT,
        ..PATIENT
    };
    let (listener, port) = listen();
    let mut client = ask(port, start);
    let endless = thread::spawn(move || while client.write_all(&piece).is_ok() {});
    answer_next(&listener, port, &key(), &short, &mut echo);
    endless.join().unwrap();
}

/// An answer that no buffer of the system holds.
fn large(_: Route, _: &[u8]) -> Answer {
    Answer {
        status: Status::Ok,
        content_type: ContentType::Text,
        body: vec![b'x'; 64 << 20],
    }
}

// REQ-SERVE-003: a client that takes nothing, or a little now and then, holds the server no longer than the limit.
#[test]
fn an_answer_has_one_deadline() {
    let short = Limits {
        take: SHORT,
        ..PATIENT
    };
    let (listener, port) = listen();
    let reads_nothing = ask(port, "GET /KEY/ HTTP/1.1\r\nHOST\r\n");
    answer_next(&listener, port, &key(), &short, &mut large);

    let mut slow = ask(port, "GET /KEY/ HTTP/1.1\r\nHOST\r\n");
    let drip = thread::spawn(move || {
        let mut one = [0];
        while slow.read(&mut one).is_ok_and(|read| read > 0) {
            thread::sleep(SHORT / 10);
        }
    });
    answer_next(&listener, port, &key(), &short, &mut large);

    let next = ask(port, "GET /KEY/ HTTP/1.1\r\nHOST\r\n");
    answer_next(&listener, port, &key(), &PATIENT, &mut echo);
    assert!(text_of(next).starts_with("HTTP/1.1 200 OK\r\n"));
    let cut = {
        let mut answer = Vec::new();
        // The end can also be a reset.
        let mut stream = reads_nothing;
        let _ = stream.read_to_end(&mut answer);
        answer.len()
    };
    assert!(cut < 64 << 20, "it was not cut");
    // The slow one reads what the system still holds for it, which can take long.
    drop(drip);
}

// REQ-SERVE-002: an answer of any size arrives whole.
#[test]
fn a_large_answer_arrives_whole() {
    let (listener, port) = listen();
    let server = thread::spawn(move || answer_next(&listener, port, &key(), &PATIENT, &mut large));
    let answer = all_of(ask(port, "GET /KEY/ HTTP/1.1\r\nHOST\r\n"));
    server.join().unwrap();
    let body = answer
        .windows(4)
        .position(|four| four == b"\r\n\r\n")
        .unwrap()
        + 4;
    assert_eq!(answer.len() - body, 64 << 20);
}

// REQ-SERVE-003: no client ends the loop, whatever it does.
#[test]
fn a_client_that_goes_changes_nothing() {
    let (listener, port) = listen();
    drop(connect(port));
    drop(ask(port, "GET /KEY/ HT"));
    drop(ask(port, "GET /KEY/ HTTP/1.1\r\nHOST\r\n"));
    let half = ask(port, "GET /KEY/ HT");
    half.shutdown(Shutdown::Write).unwrap();
    let last = ask(port, "GET /KEY/ HTTP/1.1\r\nHOST\r\n");
    for _ in 0..5 {
        answer_next(&listener, port, &key(), &PATIENT, &mut echo);
    }
    // Nobody waits for one that goes while it is answered.
    let mut gone = ask(port, "GET /KEY/ HTTP/1.1\r\nHOST\r\n");
    let gone = thread::spawn(move || gone.read_exact(&mut [0; 9]).unwrap());
    let since = Instant::now();
    answer_next(&listener, port, &key(), &PATIENT, &mut large);
    assert!(since.elapsed() < PATIENCE, "it waited");
    gone.join().unwrap();
    // Nothing that ends before its deadline is told that it was too slow.
    assert_eq!(text_of(half), "");
    assert!(text_of(last).starts_with("HTTP/1.1 200 OK\r\n"));
}

// REQ-SERVE-003: the limits of ARCHITECTURE section 5.12.
#[test]
fn the_limits_of_the_viewer() {
    let limits = Limits::VIEWER;
    assert_eq!(limits.request, RequestLimits::VIEWER);
    assert_eq!(limits.send, Duration::from_secs(5));
    assert_eq!(limits.take, Duration::from_secs(30));
    assert!(limits.discard <= Duration::from_secs(1));
}
