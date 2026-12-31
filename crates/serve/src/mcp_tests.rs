//! Exercise the MCP binding with the real framer, decoder and writer.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::time::Duration;

use register_core::json::Json;
use register_core::mcp::{self, Message};

use super::{Key, answer_mcp};

const TOKEN: &str = "abababababababababababababababab";
const HEAD: &str = "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\n\
    Authorization: Bearer TOKEN\r\nContent-Type: application/json\r\n\
    MCP-Protocol-Version: 2026-07-28\r\nmCp-MeThOd: tools/call\r\nMcp-Name: list_sessions\r\n";
const CALL: &str = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"list_sessions","arguments":{},"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#;

fn exchange(listener: &TcpListener, head: &str, body: &str, status: u16) -> String {
    let port = listener.local_addr().unwrap().port();
    let key = Key::new([0xab; 16]);
    assert_eq!(
        key.mcp_address(port),
        format!("http://127.0.0.1:{port}/mcp Authorization: Bearer {TOKEN}"),
    );
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    client
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let wire = format!("{head}Content-Length: {}\r\n\r\n{body}", body.len())
        .replace("PORT", &port.to_string())
        .replace("TOKEN", TOKEN);
    client.write_all(wire.as_bytes()).unwrap();
    client.shutdown(Shutdown::Write).unwrap();

    let mut reads = 0;
    answer_mcp(
        listener,
        port,
        &key,
        &mut |bytes, mirrors| match mcp::decode(bytes, Some(mirrors), false) {
            Message::Call { id, .. } => {
                reads += 1;
                Some(mcp::complete(id, Ok(Json::Null)))
            }
            Message::Notice { .. } => None,
            Message::Reply(reply) => Some(reply),
        },
    );
    assert_eq!(reads, usize::from(status == 200), "{head:?}");
    let mut reply = String::new();
    client.read_to_string(&mut reply).unwrap();
    assert!(
        reply.starts_with(&format!("HTTP/1.1 {status} ")),
        "{head:?} got {reply}"
    );
    assert!(reply.contains("\r\nConnection: close\r\n"));
    assert!(reply.contains("\r\nCache-Control: no-store\r\n"));
    for absent in [TOKEN, "elsewhere", "cookie", "access-control-", "viewer"] {
        assert!(!reply.to_lowercase().contains(absent), "{reply}");
    }
    if status == 405 {
        assert!(reply.contains("\r\nAllow: POST\r\n"));
    }
    if status == 401 {
        assert!(reply.contains("\r\nWWW-Authenticate: Bearer\r\n"));
    }
    let (_, body) = reply.split_once("\r\n\r\n").unwrap();
    assert!(reply.contains(&format!("\r\nContent-Length: {}\r\n", body.len())));
    if body.starts_with('{') {
        assert!(reply.contains("\r\nContent-Type: application/json\r\n"));
    }
    body.to_owned()
}

// REQ-MCP-003, REQ-NFR-006, REQ-NFR-008
#[test]
fn admission_over_tcp() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let local =
        "Host: localhost:PORT\r\nOrigin: http://localhost:PORT\r\nSec-Fetch-Site: same-origin";
    let good = HEAD.replace("Host: 127.0.0.1:PORT", local);
    for (from, to, status) in [
        ("Host: localhost:PORT", "Host: elsewhere", 403),
        ("http://localhost:PORT", "https://elsewhere", 403),
        ("same-origin", "same-site", 403),
        ("Bearer TOKEN", "Bearer other", 401),
        ("Authorization: Bearer", "Cookie:", 401),
        (
            "Bearer TOKEN",
            "Bearer TOKEN\r\nAuthorization: Bearer TOKEN",
            400,
        ),
        ("/mcp", "/TOKEN/mcp", 404),
        ("/mcp", "/-/liveness", 404),
        ("/mcp", "/mcp?key=TOKEN", 404),
        ("POST", "GET", 405),
        ("Content-Type: application/json\r\n", "", 415),
        ("application/json", "text/plain", 415),
        (
            "application/json",
            "application/json\r\nTransfer-Encoding: chunked",
            400,
        ),
    ] {
        exchange(&listener, &good.replace(from, to), CALL, status);
    }
    exchange(&listener, &good, CALL, 200);
    let no_key = good.replace("Authorization: Bearer TOKEN\r\n", "");
    exchange(&listener, &no_key, CALL, 401);
    exchange(&listener, &no_key.replace("/mcp", "/TOKEN/mcp"), CALL, 401);
    exchange(
        &listener,
        &(good.clone() + &"X:\r\n".repeat(100)),
        CALL,
        431,
    );
    exchange(&listener, &good, &" ".repeat(65537), 413);
}

// REQ-MCP-001, REQ-MCP-003
#[test]
fn mirrors_and_protocol_statuses() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    for line in [
        "MCP-Protocol-Version: 2026-07-28",
        "mCp-MeThOd: tools/call",
        "Mcp-Name: list_sessions",
    ] {
        for bad in [
            HEAD.replace(&format!("{line}\r\n"), ""),
            HEAD.replace(line, &format!("{line}x")),
            format!("{HEAD}{}\r\n", line.to_ascii_lowercase()),
        ] {
            let body = exchange(&listener, &bad, CALL, 400);
            assert!(body.contains("\"code\":-32020"), "{body}");
        }
    }
    let encoded = HEAD.replace("list_sessions", "=?base64?bGlzdF9zZXNzaW9ucw==?=");
    assert!(exchange(&listener, &encoded, CALL, 200).contains("\"id\":7"));
    let unnamed = HEAD.replace("Mcp-Name: list_sessions\r\n", "");
    let ping = unnamed.replace("tools/call", "ping");
    let error = exchange(&listener, &ping, &CALL.replace("tools/call", "ping"), 404);
    assert!(error.contains("\"code\":-32601"));
    let notice = unnamed.replace("tools/call", "notifications/cancelled");
    let body = r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#;
    assert!(exchange(&listener, &notice, body, 202).is_empty());
}
