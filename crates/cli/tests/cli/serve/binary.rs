//! The built program.

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use super::*;
use crate::binary::{PROGRAM, path};
use crate::import::EXAMPLE;
use crate::running::Running;
use crate::{home_of, support};

/// The program on a free port, with what it says of itself.
struct Served {
    running: Running,
    port: u16,
    key: String,
}

fn start(fixture: &Fixture, port: &str) -> Running {
    let mut command = Command::new(PROGRAM);
    command
        .args(["serve", "--port", port])
        .current_dir(&fixture.code)
        .env_clear()
        .envs([support::ceiling()])
        .env("PATH", path())
        .env("HOME", home_of(&fixture.code))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Running::start(&mut command)
}

/// The first line that the program prints, or nothing when it ends without one.
fn first_line(running: &mut Running) -> String {
    let mut line = String::new();
    let out = running.stdout.as_mut().unwrap();
    BufReader::new(out).read_line(&mut line).unwrap();
    line
}

fn started(fixture: &Fixture) -> Served {
    let mut running = start(fixture, "0");
    // The line is there before anybody connects.
    let line = first_line(&mut running);
    let port = line.strip_prefix("http://127.0.0.1:").unwrap();
    let place = port.strip_suffix(" (read-only; Ctrl-C stops it)\n");
    let (port, key) = place.unwrap().split_once('/').unwrap();
    let key = key.strip_suffix('/').unwrap();
    assert!(key.len() == 32 && key.bytes().all(|byte| byte.is_ascii_hexdigit()));
    Served {
        running,
        port: port.parse().unwrap(),
        key: key.to_string(),
    }
}

fn ask(port: u16, path: &str, headers: &str) -> Reply {
    let request = format!("GET {path} HTTP/1.1\r\n{headers}\r\n");
    // A machine that does much else can keep the first byte back for longer than the program waits for it. The program then
    // closes the connection without an answer, and a browser asks again as well.
    let mut answers = std::iter::repeat_with(|| said(port, &request));
    Reply::new(&answers.find(|answer| !answer.is_empty()).unwrap())
}

/// Ends the program, and gives what it said since its first line, to standard output and to standard error.
fn said_since(mut running: Running) -> (String, String) {
    running.kill().unwrap();
    let (mut out, mut err) = (String::new(), String::new());
    let mut all = (
        running.stdout.take().unwrap(),
        running.stderr.take().unwrap(),
    );
    all.0.read_to_string(&mut out).unwrap();
    all.1.read_to_string(&mut err).unwrap();
    (out, err)
}

// REQ-SERVE-001, REQ-SERVE-003: the program says where it listens, on standard output and once, and answers there, and
// refuses what a page of another site can send. It says nothing of what it answers or refuses.
#[test]
fn the_program_serves() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", "my-agent:run_42"]);
    let served = started(&fixture);
    let (port, key) = (served.port, &served.key);
    let session = format!("/{key}/view/session/my-agent:run_42");
    for host in ["127.0.0.1", "localhost"] {
        let host = format!("Host: {host}:{port}\r\n");
        let first = ask(port, &format!("/{key}/"), &host).page();
        assert!(first.contains("my-agent:run_42") && !first.contains(key));
        let page = ask(port, &session, &host).page();
        assert!(page.contains("Pick up issue 1.") && !page.contains(key));
        let linked = format!("{host}Sec-Fetch-Site: cross-site\r\n");
        assert_eq!(ask(port, &session, &linked).page(), page);
        for headers in [
            "Host: attacker.example\r\n".to_string(),
            format!("{host}Origin: http://attacker.example\r\n"),
        ] {
            let refused = ask(port, &session, &headers);
            assert!(refused.of(403, TEXT).starts_with("Refused: the "));
        }
    }
    // Other addresses of this machine, which a server on every address would have too. A system that does not have the first
    // of them says nothing, however long one waits.
    for other in ["127.0.0.2", "::1"] {
        let other = SocketAddr::new(other.parse().unwrap(), port);
        assert!(TcpStream::connect_timeout(&other, Duration::from_secs(1)).is_err());
    }
    let nothing = (String::new(), String::new());
    assert_eq!(said_since(served.running), nothing);
}

// REQ-SERVE-001: the port has to be free on 127.0.0.1. A server on every address could take it beside the one that has it on
// this address, and would then print its own. The test waits for that line or for the end, whichever comes, so it ends
// either way.
#[test]
fn a_port_that_is_taken_is_refused() {
    let fixture = Fixture::with_store("sha1");
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let mut running = start(&fixture, &port);
    assert_eq!(first_line(&mut running), "", "it serves");
    let ended = Child::from(running).wait_with_output().unwrap();
    let said = String::from_utf8(ended.stderr).unwrap();
    assert_eq!((ended.status.code(), said.lines().count()), (Some(2), 1));
    let start = format!("gitregister: port {port} is taken: ");
    assert!(
        said.starts_with(&start) && said.contains("--port"),
        "{said}"
    );
}

// REQ-SERVE-003: a client that goes in the middle, or sends what is no request, does not end the program.
#[test]
fn the_program_outlives_its_clients() {
    let fixture = Fixture::with_store("sha1");
    let Served {
        mut running, port, ..
    } = started(&fixture);
    drop(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap());
    let mut half = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    half.write_all(b"GET / HT").unwrap();
    drop(half);
    assert_eq!(Reply::new(&said(port, "\0\0\0\r\n\r\n")).status, 400);
    let host = format!("Host: 127.0.0.1:{port}\r\n");
    assert_eq!(ask(port, "/-/liveness", &host).of(200, TEXT), "ok\n");
    assert!(running.try_wait().unwrap().is_none());
}

// REQ-SERVE-003: another user of the machine reads nothing: a request without the key gets the same whatever it asks for, and
// the key of another run is none.
#[test]
fn each_run_has_its_own_key() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let (one, other) = (started(&fixture), started(&fixture));
    assert_ne!(one.key, other.key);
    let host = format!("Host: 127.0.0.1:{}\r\n", other.port);
    let get = |path: &str, headers: &str| ask(other.port, path, &format!("{host}{headers}"));
    let session = |key: &str| format!("/{key}/view/session/my-agent:run_42");
    let refused = get("/view/session/my-agent:run_42", "");
    let foreign = format!("Authorization: Bearer {}\r\n", one.key);
    // A browser sends a cookie to every port, so what one says is no key either.
    let cookie = format!("Cookie: gitregister-{}={}\r\n", other.port, other.key);
    let document = "/agent_sessions/my-agent:run_42";
    for (path, headers) in [
        (session(&one.key), ""),
        (format!("/{}/", one.key), ""),
        ("/".to_string(), &cookie),
        (document.to_string(), &foreign),
        (document.to_string(), &cookie),
        ("/agent_sessions/codex:nobody".to_string(), ""),
    ] {
        assert_eq!(get(&path, headers), refused, "{path}");
    }
    let sentence = refused.of(401, TEXT);
    assert!(sentence.contains("'gitregister serve' printed"));

    let page = get(&session(&other.key), "").page();
    assert!(page.contains("Pick up issue 1.") && !page.contains(&other.key));
    let own = format!("Authorization: Bearer {}\r\n", other.key);
    assert!(get(document, &own).json(200).get("error").is_none());
    assert_eq!(get("/-/readiness", "").of(200, TEXT), "ok\n");
}
