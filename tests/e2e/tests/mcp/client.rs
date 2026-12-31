//! Compare the two transports on the wire, including repeated IDs and errors.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use e2e::viewer::{Answer, Request, read_to_end};
use e2e::{Json, Repo};

pub(super) const VERSION: &str = "2026-07-28";
const WAIT: Duration = Duration::from_secs(15);

pub(super) fn request(method: &str, extra: &str) -> String {
    let id = match method {
        "tools/call" => r#""id":"lookup","#,
        "notifications/cancelled" => "",
        _ => r#""id":7,"#,
    };
    format!(
        r#"{{"jsonrpc":"2.0",{id}"method":"{method}","params":{{"_meta":{{"io.modelcontextprotocol/protocolVersion":"{VERSION}","io.modelcontextprotocol/clientCapabilities":{{}}}}{extra}}}}}"#
    )
}

pub(super) fn call(name: &str, args: &str) -> String {
    request(
        "tools/call",
        &format!(r#","name":"{name}","arguments":{args}"#),
    )
}

struct Server {
    child: Child,
    lines: Receiver<String>,
}

impl Server {
    fn start(repo: &Repo, flags: &[&str], transcripts: bool) -> Self {
        let mut cmd = repo.env.command("git", &repo.dir);
        cmd.process_group(0).args(["register", "mcp"]).args(flags);
        if transcripts {
            cmd.arg("--transcripts");
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self { child, lines }
    }

    fn line(&self) -> String {
        let mut line = self.lines.recv_timeout(WAIT).expect("a flushed MCP line");
        assert_eq!(line.pop(), Some('\n'));
        line
    }

    fn finish(mut self, http: bool) {
        drop(self.child.stdin.take());
        if http {
            assert!(e2e::kill_group(self.child.id()));
        }
        let status = e2e::eventually("MCP ended", || self.child.try_wait().unwrap(), String::new);
        assert!(http || status.success());
        assert!(
            matches!(
                self.lines.recv_timeout(WAIT),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ),
            "unexpected stdout"
        );
        let mut err = Vec::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_end(&mut err)
            .unwrap();
        assert!(err.is_empty(), "unexpected MCP diagnostics");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            e2e::kill_group(self.child.id());
            drop(self.child.wait());
        }
    }
}

pub(super) struct Pair {
    stdio: Server,
    http: Server,
    port: u16,
    key: String,
}

impl Pair {
    pub(super) fn start(repo: &Repo, transcripts: bool) -> Self {
        let stdio = Server::start(repo, &[], transcripts);
        let http = Server::start(repo, &["--http"], transcripts);
        let line = http.line();
        let (port, key) = line
            .strip_prefix("http://127.0.0.1:")
            .unwrap()
            .split_once("/mcp Authorization: Bearer ")
            .unwrap();
        assert!(key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit()));
        Self {
            stdio,
            http,
            port: port.parse().unwrap(),
            key: key.to_owned(),
        }
    }

    pub(super) fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    pub(super) fn post(&self, body: &str) -> Request {
        let rpc = Json::parse(body).unwrap();
        let mut request = Request {
            method: "POST".into(),
            target: "/mcp".into(),
            headers: Vec::new(),
            body: body.as_bytes().to_vec(),
        }
        .header("Host", &self.host())
        .header("Authorization", &format!("Bearer {}", self.key))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header(
            "MCP-Protocol-Version",
            rpc.at("params._meta")
                .get("io.modelcontextprotocol/protocolVersion")
                .unwrap()
                .text(),
        )
        .header("Mcp-Method", rpc.at("method").text());
        if let Some(name) = rpc.at("params").get("name") {
            request = request.header("Mcp-Name", name.text());
        }
        request
    }

    pub(super) fn exchange(&self, request: &Request) -> Answer {
        let mut tcp = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        tcp.set_read_timeout(Some(WAIT)).unwrap();
        tcp.set_write_timeout(Some(WAIT)).unwrap();
        drop(tcp.write_all(&request.bytes()));
        let response = read_to_end(&mut tcp);
        assert!(!String::from_utf8_lossy(&response).contains(&self.key));
        let answer = Answer::parse(&response, false);
        assert!(answer.header("Access-Control-Allow-Origin").is_none());
        answer
    }

    pub(super) fn send(&mut self, body: &str, status: u16) -> Json {
        writeln!(self.stdio.child.stdin.as_mut().unwrap(), "{body}").unwrap();
        let reply = Json::parse(&self.stdio.line()).unwrap();
        let answer = self.exchange(&self.post(body));
        assert_eq!(answer.is(status).json(), reply);
        assert_eq!(reply.at("id"), Json::parse(body).unwrap().at("id"));
        reply
    }

    pub(super) fn tools(&mut self, expected: &[&str]) {
        let reply = self.send(&request("tools/list", ""), 200);
        let tools = check_static(&reply).at("tools").items();
        assert_eq!(
            tools
                .iter()
                .map(|tool| tool.at("name").text())
                .collect::<Vec<_>>(),
            expected
        );
        for tool in tools {
            assert_eq!(
                tool.at("inputSchema.additionalProperties"),
                &Json::Bool(false)
            );
            assert_eq!(tool.at("annotations.readOnlyHint"), &Json::Bool(true));
        }
    }

    pub(super) fn data(&mut self, name: &str, args: &str) -> Json {
        let reply = self.send(&call(name, args), 200);
        let result = check_result(&reply);
        assert_ne!(result.get("isError"), Some(&Json::Bool(true)));
        assert_eq!(result.at("content.0.type").text(), "text");
        let data = Json::parse(result.at("content.0.text").text()).unwrap();
        assert_eq!(data.canonical(), result.at("structuredContent").canonical());
        data
    }
    pub(super) fn failure(&mut self, name: &str, args: &str) -> Json {
        let reply = self.send(&call(name, args), 200);
        let result = check_result(&reply);
        assert_eq!(result.at("isError"), &Json::Bool(true));
        assert!(!result.at("content.0.text").text().is_empty());
        assert!(result.get("structuredContent").is_none());
        reply
    }

    pub(super) fn finish(self) {
        self.stdio.finish(false);
        self.http.finish(true);
    }
}

fn check_result(reply: &Json) -> &Json {
    assert_eq!(reply.at("jsonrpc").text(), "2.0");
    assert!(reply.get("error").is_none());
    let result = reply.at("result");
    assert_eq!(result.at("resultType").text(), "complete");
    let info = result
        .at("_meta")
        .get("io.modelcontextprotocol/serverInfo")
        .unwrap();
    assert_eq!(info.at("name").text(), "gitregister");
    assert_eq!(info.at("version").text(), env!("CARGO_PKG_VERSION"));
    result
}

pub(super) fn check_static(reply: &Json) -> &Json {
    let result = check_result(reply);
    assert_eq!(result.at("ttlMs").number(), 0);
    assert_eq!(result.at("cacheScope").text(), "private");
    result
}
