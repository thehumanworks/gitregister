//! HTTP admission before MCP classification (ARCHITECTURE section 5.13).

mod support;

use register_core::http::{Limits, Parsed, Status, read_request};
use support::{Rng, check};

const HEAD: &str = "POST /mcp HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test\r\nContent-Type: application/json\r\n";

fn admit(head: &str) -> Result<(), Status> {
    let bytes = format!("{head}\r\n");
    let Parsed::Request(request) = read_request(bytes.as_bytes(), &Limits::VIEWER) else {
        panic!("the viewer must still accept well-formed headers");
    };
    request.admit_mcp(80, |token| token == "test")
}

// REQ-MCP-003: only one JSON media type, optionally identifying its UTF-8 encoding.
#[test]
fn json_media_type() {
    for kind in [
        "application/json",
        "APPLICATION/JSON; charset=UTF-8",
        "application/json \t;\tCharset=\"utf-8\"",
    ] {
        assert_eq!(admit(&HEAD.replace("application/json", kind)), Ok(()));
    }
    for kind in [
        "",
        "text/plain",
        "application/jsonp",
        "application/json, text/plain",
        "application/json;charset=iso-8859-1",
        "application/json;charset=utf-8;charset=utf-8",
        "application/json;charset=\"utf-8",
        "application/json\r\nContent-Type: application/json",
    ] {
        assert_eq!(
            admit(&HEAD.replace("application/json", kind)),
            Err(Status::UnsupportedMediaType),
            "{kind:?}"
        );
    }
}

// REQ-MCP-003, REQ-VER-007: vary independent faults even after a success.
// model: McpRead.OnlyAdmittedCallsRead
#[test]
fn only_admitted_calls_read() {
    let generate = |rng: &mut Rng, size| {
        (0..size)
            .map(|_| {
                let faults = rng.below(128);
                *rng.pick(&[0, faults])
            })
            .collect::<Vec<_>>()
    };
    check(2000, 12, generate, |steps| {
        steps.iter().all(|&faults| {
            let mut head = HEAD.to_owned();
            for (bit, from, to) in [
                (1, "localhost", "elsewhere"),
                (2, "Host:", "Origin: null\r\nHost:"),
                (4, "Host:", "Sec-Fetch-Site: cross-site\r\nHost:"),
                (8, "Bearer test", "Bearer other"),
                (16, "/mcp", "/-/liveness"),
                (32, "POST", "GET"),
                (64, "application/json", "text/plain"),
            ] {
                if faults & bit != 0 {
                    head = head.replace(from, to);
                }
            }
            admit(&head).is_ok() == (faults == 0)
        })
    });
}
