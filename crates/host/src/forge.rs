//! Asking a forge (ARCHITECTURE section 5.11). This is the only place that starts `gh`, `glab` or `curl`.
//!
//! The forge's own program has the login of the user, so it is taken when it is installed. `curl` gets a token out of the
//! environment. The token goes to its standard input, with everything else about the request: every user of a machine can read
//! the arguments of a program. What the programs write to standard error is not read, because it can quote anything
//! (REQ-NFR-006).

use std::fmt;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread::{Builder, sleep};
use std::time::{Duration, Instant};

use register_core::forge::question::MAX_ANSWER_BYTES;
use register_core::forge::{Project, name};
use register_core::record::Forge;

use crate::process::kill_all;
use crate::{Host, HostError, Output};

/// How long one question may take.
const TIME: Duration = Duration::from_secs(30);

/// The most bytes that may stand before an answer: the headers.
const MAX_HEAD_BYTES: usize = 64 * 1024;

/// How often a program that has written everything is asked whether it has ended.
const PAUSE: Duration = Duration::from_millis(2);

/// The status of an answer that the program calls a success without saying which one.
const OK: u16 = 200;

/// The status with which `curl` ends when the time is over.
const CURL_TIMED_OUT: i32 = 28;

/// How far a program may go before it is ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    /// The most bytes that it may write to standard output.
    pub bytes: u64,
    pub time: Duration,
}

/// What a request does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }
}

/// What a forge answered, whatever its status is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The status of HTTP, such as 200 or 404. It is also 200 when the forge's own program ended well and printed none: then only
    /// the shape of the body shows that it is an answer to the question.
    pub status: u16,
    pub body: Vec<u8>,
    /// Whether the headers name a next page of a list. None when they have no `Link`. The address in it is not kept: a page is
    /// asked for by its number.
    pub has_next: Option<bool>,
}

/// Why there is no answer. It holds no text that came from a program or a forge, and no token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgeError {
    /// Neither the forge's own program nor a token for this host is there. The variables are those that could hold one.
    NoWay {
        forge: Forge,
        variables: &'static str,
    },
    /// There is no more than the token of a GitLab job, which GitLab does not let read the commits of a merge request.
    JobToken,
    /// There is a token, and no program that could use it.
    NoCurl(Forge),
    /// The value of this variable is no token.
    NoToken { variable: &'static str },
    /// The program ended with this status and gave no answer of the forge.
    NoAnswer {
        program: &'static str,
        host: String,
        status: i32,
    },
    /// What the program printed has no status of HTTP where it has to be.
    NotUnderstood { program: &'static str },
    /// It took too long.
    TimedOut { program: &'static str, host: String },
    /// The answer is larger than 16 MiB.
    TooLarge { host: String },
    /// The headers of the answer are larger than 64 KiB, or do not end.
    HeadTooLarge { host: String },
    /// The machine did not start the program, or lost it.
    Host(HostError),
}

impl std::error::Error for ForgeError {}

impl fmt::Display for ForgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ForgeError::NoWay { forge, variables } => {
                let (name, program) = (name(*forge), own_program(*forge));
                write!(
                    f,
                    "{name} is asked with its program '{program}', or with a token, and neither is here. Install '{program}' and run '{program} auth login', or set {variables} in the environment"
                )
            }
            ForgeError::JobToken => write!(
                f,
                "a job token (CI_JOB_TOKEN) cannot do this: GitLab does not let it read the commits of a merge request. Set GITLAB_TOKEN in the environment, for example to a project access token"
            ),
            ForgeError::NoCurl(forge) => {
                let program = own_program(*forge);
                write!(
                    f,
                    "there is a token, and no program that can send it. Install 'curl', or '{program}'"
                )
            }
            ForgeError::NoToken { variable } => write!(
                f,
                "{variable} has a sign in it that no token has, such as a line end. Set it to the token alone"
            ),
            ForgeError::NoAnswer {
                program: "curl",
                host,
                status,
            } => write!(
                f,
                "{host} gave no answer: 'curl' ended with status {status}, which 'man curl' explains. Check the network and the address of the remote; a name that only the ssh configuration knows cannot be asked"
            ),
            ForgeError::NoAnswer {
                program,
                host,
                status,
            } => write!(
                f,
                "{host} gave no answer: '{program}' ended with status {status} and did not say what the forge answered. Check the network, with '{program} auth status' that you are logged in to {host}, and that your commits are pushed. A name that only the ssh configuration knows cannot be asked"
            ),
            ForgeError::NotUnderstood { program } => write!(
                f,
                "'{program}' printed something that gitregister does not understand. Check that '{program}' is a released version"
            ),
            ForgeError::TimedOut { program, host } => write!(
                f,
                "{host} did not answer '{program}' within {} seconds. Check the network and run the command again",
                TIME.as_secs()
            ),
            ForgeError::TooLarge { host } => write!(
                f,
                "an answer of {host} is larger than {} MiB, so it was not read. Check with register.<remote>.forge or register.forge that this host is the forge it is taken for",
                MAX_ANSWER_BYTES / (1024 * 1024)
            ),
            ForgeError::HeadTooLarge { host } => write!(
                f,
                "the headers of an answer of {host} are larger than {} KiB, so it was not read. Check with register.<remote>.forge or register.forge that this host is the forge it is taken for",
                MAX_HEAD_BYTES / 1024
            ),
            ForgeError::Host(error) => {
                let error = error.to_string();
                write!(f, "{}", error.trim_end_matches('.'))
            }
        }
    }
}

fn own_program(forge: Forge) -> &'static str {
    match forge {
        Forge::GitHub => "gh",
        Forge::GitLab => "glab",
    }
}

/// The variable with the token for the host of a project, and the token. For GitHub these are the variables of `gh` with the
/// hosts that they are for: a token of github.com does not go to another host. `GITHUB_TOKEN` is for the server of the
/// pipeline, which is github.com when none is named (DECISIONS D67).
fn token(host: &impl Host, project: &Project) -> Result<(&'static str, String), ForgeError> {
    let forge = project.forge();
    let set = |name: &'static str| {
        let value = host.env(name).filter(|value| !value.is_empty())?;
        Some((name, value))
    };
    let is_on_server = match set("GITHUB_SERVER_URL") {
        Some((_, server)) => project.is_on(&server),
        None => project.is_public(),
    };
    let (names, variables): (&[&'static str], _) = match (forge, project.is_public()) {
        (Forge::GitHub, true) if is_on_server => (&["GH_TOKEN"], "GH_TOKEN or GITHUB_TOKEN"),
        (Forge::GitHub, true) => (&["GH_TOKEN"], "GH_TOKEN"),
        (Forge::GitHub, false) => (
            &["GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"],
            "GH_ENTERPRISE_TOKEN or GITHUB_ENTERPRISE_TOKEN",
        ),
        (Forge::GitLab, _) => (&["GITLAB_TOKEN"], "GITLAB_TOKEN"),
    };
    if let Some(found) = names.iter().find_map(|name| set(name)) {
        return Ok(found);
    }
    if forge == Forge::GitHub
        && is_on_server
        && let Some(found) = set("GITHUB_TOKEN")
    {
        return Ok(found);
    }
    if forge == Forge::GitLab && set("CI_JOB_TOKEN").is_some() {
        return Err(ForgeError::JobToken);
    }
    Err(ForgeError::NoWay { forge, variables })
}

/// Sends one request to the forge of a project. `question` is a path of the API, from [`Project`]; `body` is JSON, and empty
/// for a request without one. `curl` follows no redirect.
pub fn ask(
    host: &mut impl Host,
    project: &Project,
    method: Method,
    question: &str,
    body: &str,
) -> Result<Answer, ForgeError> {
    match with_own_program(host, project, method, question, body) {
        Err(ForgeError::Host(HostError::ProgramNotFound { .. })) => {}
        answer => return answer,
    }
    let forge = project.forge();
    let (variable, token) = token(host, project)?;
    // A line end would begin another option of `curl`, or another header.
    if !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(ForgeError::NoToken { variable });
    }
    let header = match forge {
        Forge::GitHub => "Authorization: Bearer ",
        Forge::GitLab => "PRIVATE-TOKEN: ",
    };
    let request = Request {
        url: project.url(question),
        method,
        token: [header, &token].concat(),
        body,
    };
    match with_curl(host, project, &request) {
        Err(ForgeError::Host(HostError::ProgramNotFound { .. })) => Err(ForgeError::NoCurl(forge)),
        answer => answer,
    }
}

fn with_own_program(
    host: &mut impl Host,
    project: &Project,
    method: Method,
    question: &str,
    body: &str,
) -> Result<Answer, ForgeError> {
    let program = own_program(project.forge());
    let mut args = vec![
        "api",
        "--hostname",
        project.host(),
        "--method",
        method.as_str(),
        "--include",
    ];
    if !body.is_empty() {
        args.extend(["--input", "-", "--header", "Content-Type: application/json"]);
    }
    args.push(question);
    let output = run(host, program, project, &args, body.as_bytes())?;
    let (status, printed) = match printed(&output.stdout) {
        Err(NoHead::TooLong) => return Err(head_too_large(project)),
        Ok(printed) if printed.status.is_some() || output.status == 0 => {
            // The manual of `glab` promises the headers and not the line before them. A failure can then be anything, also of
            // the network, so it is no answer. What the program calls a success is one, and its reader judges the shape.
            (printed.status.unwrap_or(OK), printed)
        }
        _ if output.status != 0 => return Err(no_answer(program, project, &output)),
        _ => return Err(ForgeError::NotUnderstood { program }),
    };
    // It ends with a failure for every answer that is one. After any other answer it did not get to its end.
    if output.status != 0 && status < 400 && !is_redirect(status) {
        return Err(no_answer(program, project, &output));
    }
    answer(project, status, &printed)
}

fn is_redirect(status: u16) -> bool {
    (300..400).contains(&status)
}

/// What `curl` is told on its standard input.
struct Request<'a> {
    url: String,
    method: Method,
    /// The whole header with the token.
    token: String,
    body: &'a str,
}

impl Request<'_> {
    /// The lines of a configuration for `curl`. Nothing follows a redirect, whatever it leads to.
    fn configuration(&self) -> String {
        let mut lines = vec![
            "silent".to_string(),
            // The headers, which say whether a list has a next page.
            "include".to_string(),
            // Signs in the address stand for themselves.
            "globoff".to_string(),
            option("proto", "=https"),
            option("max-time", &TIME.as_secs().to_string()),
            option("url", &self.url),
            option("header", &self.token),
        ];
        if self.method != Method::Get {
            lines.push(option("request", self.method.as_str()));
        }
        if !self.body.is_empty() {
            lines.push(option("header", "Content-Type: application/json"));
            lines.push(option("data-raw", self.body));
        }
        // The status comes last, on a line of its own.
        lines.push(option("write-out", "\n%{http_code}"));
        lines.push(String::new());
        lines.join("\n")
    }
}

/// An option with its value as a file for `curl` has it.
fn option(name: &str, value: &str) -> String {
    let mut line = format!("{name} = \"");
    for sign in value.chars() {
        match sign {
            '\\' => line.push_str("\\\\"),
            '"' => line.push_str("\\\""),
            '\n' => line.push_str("\\n"),
            '\r' => line.push_str("\\r"),
            '\t' => line.push_str("\\t"),
            sign => line.push(sign),
        }
    }
    line.push('"');
    line
}

fn with_curl(
    host: &mut impl Host,
    project: &Project,
    request: &Request<'_>,
) -> Result<Answer, ForgeError> {
    // `--disable` has to be the first: the user's own file could ask for a trace, or to follow a redirect.
    let args = ["--disable", "--config", "-"];
    let input = request.configuration();
    let output = run(host, "curl", project, &args, input.as_bytes())?;
    match output.status {
        0 => {}
        CURL_TIMED_OUT => return Err(timed_out("curl", project)),
        _ => return Err(no_answer("curl", project, &output)),
    }
    let end = output.stdout.iter().rposition(|byte| *byte == b'\n');
    let parts = end.and_then(|end| {
        let status = status(output.stdout.get(end + 1..)?)?;
        Some((status, output.stdout.get(..end)?))
    });
    let not_understood = ForgeError::NotUnderstood { program: "curl" };
    let Some((status, printed)) = parts else {
        return Err(not_understood);
    };
    match last_head(printed, status) {
        Ok(printed) => answer(project, status, &printed),
        Err(NoHead::TooLong) => Err(head_too_large(project)),
        Err(NoHead::Other) => Err(not_understood),
    }
}

fn answer(project: &Project, status: u16, printed: &Printed<'_>) -> Result<Answer, ForgeError> {
    if printed.body.len() > MAX_ANSWER_BYTES {
        return Err(too_large(project));
    }
    Ok(Answer {
        status,
        body: printed.body.to_vec(),
        has_next: printed.has_next,
    })
}

fn too_large(project: &Project) -> ForgeError {
    let host = project.host().to_string();
    ForgeError::TooLarge { host }
}

fn head_too_large(project: &Project) -> ForgeError {
    let host = project.host().to_string();
    ForgeError::HeadTooLarge { host }
}

/// What a program printed: the headers, as far as they matter here, and what stands after them.
struct Printed<'a> {
    /// None when there is no line with it.
    status: Option<u16>,
    /// As [`Answer::has_next`].
    has_next: Option<bool>,
    /// Whether a header says that a body follows.
    announces_body: bool,
    body: &'a [u8],
}

/// Why what was printed has no headers that can be read.
enum NoHead {
    /// They are longer than any that a forge sends, or do not end.
    TooLong,
    Other,
}

/// Reads the line with the status, the headers and an empty line, of which `gh` or `glab` can leave the first out, or the body
/// alone, which is JSON.
fn printed(printed: &[u8]) -> Result<Printed<'_>, NoHead> {
    let mut lines = printed.split_inclusive(|byte| *byte == b'\n').peekable();
    let first = *lines.peek().ok_or(NoHead::Other)?;
    let start = printed.trim_ascii_start().first().ok_or(NoHead::Other)?;
    let mut head = Printed {
        status: None,
        has_next: None,
        announces_body: false,
        body: printed,
    };
    if matches!(start, b'[' | b'{') {
        return Ok(head);
    }
    let mut at = 0;
    if let Some(line) = first.strip_prefix(b"HTTP/") {
        let digits = line.split(|byte| byte.is_ascii_whitespace()).nth(1);
        head.status = Some(digits.and_then(status).ok_or(NoHead::Other)?);
        at = first.len();
        lines.next();
    }
    let mut is_empty = false;
    for line in lines {
        at += line.len();
        if at > MAX_HEAD_BYTES {
            return Err(NoHead::TooLong);
        }
        if line == b"\n" || line == b"\r\n" {
            head.announces_body &= !is_empty;
            head.body = printed.get(at..).ok_or(NoHead::Other)?;
            return Ok(head);
        }
        // A sentence of the program is no header.
        let colon = line.iter().position(|byte| *byte == b':');
        let (name, value) = line
            .split_at_checked(colon.ok_or(NoHead::Other)?)
            .ok_or(NoHead::Other)?;
        let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || b"-_".contains(byte);
        if name.is_empty() || !name.iter().all(is_name) {
            return Err(NoHead::Other);
        }
        let value = value.strip_prefix(b":").unwrap_or(value).trim_ascii();
        match name.to_ascii_lowercase().as_slice() {
            b"link" => head.has_next = Some(head.has_next == Some(true) || names_next(value)),
            b"content-length" => {
                head.announces_body = true;
                is_empty = value == b"0";
            }
            b"content-type" | b"transfer-encoding" => head.announces_body = true,
            _ => {}
        }
    }
    match at > MAX_HEAD_BYTES {
        true => Err(NoHead::TooLong),
        false => Err(NoHead::Other),
    }
}

/// The headers and the body of what `curl` printed, whose status is known. The heads of a proxy and of a `100 Continue` stand
/// before the real one. Each of them is followed by another one, and it has another status or announces no body: a body that
/// begins like a head stays a body.
fn last_head(all: &[u8], status: u16) -> Result<Printed<'_>, NoHead> {
    let mut rest = all;
    loop {
        let head = printed(rest)?;
        let is_before = head.status != Some(status) || !head.announces_body;
        let is_followed = head.body.starts_with(b"HTTP/")
            && printed(head.body).is_ok_and(|next| next.status.is_some());
        if head.status.is_some() && is_before && is_followed {
            rest = head.body;
            continue;
        }
        if all.len() - head.body.len() > MAX_HEAD_BYTES {
            return Err(NoHead::TooLong);
        }
        return match head.status == Some(status) {
            true => Ok(head),
            false => Err(NoHead::Other),
        };
    }
}

/// Whether one of the links of a `Link` header has the relation `next` (RFC 8288): `<address>; rel="next", <address>; …`. An
/// address and a quoted value can have the signs that separate the others.
fn names_next(value: &[u8]) -> bool {
    let mut parameter = Vec::new();
    let (mut in_address, mut in_quotes, mut is_escaped) = (false, false, false);
    // The last parameter ends with the header.
    for byte in value.iter().chain(b",") {
        let is_plain = !in_address && !in_quotes;
        match byte {
            _ if is_escaped => is_escaped = false,
            b'\\' if in_quotes => is_escaped = true,
            b'"' if !in_address => in_quotes = !in_quotes,
            b'<' if is_plain => in_address = true,
            b'>' if in_address => in_address = false,
            b';' | b',' if is_plain => {
                if is_next(&parameter) {
                    return true;
                }
                parameter.clear();
                continue;
            }
            _ => {}
        }
        if !in_address {
            parameter.push(*byte);
        }
    }
    false
}

/// Whether a parameter of a link is `rel` with `next` among its relations. The case of the letters means nothing.
fn is_next(parameter: &[u8]) -> bool {
    let mut parts = parameter.splitn(2, |byte| *byte == b'=');
    let name = parts.next().unwrap_or_default().trim_ascii();
    let value = parts.next().unwrap_or_default().trim_ascii();
    let value = value.strip_prefix(b"\"").unwrap_or(value);
    let value = value.strip_suffix(b"\"").unwrap_or(value);
    let mut relations = value.split(|byte| byte.is_ascii_whitespace());
    name.eq_ignore_ascii_case(b"rel") && relations.any(|one| one.eq_ignore_ascii_case(b"next"))
}

/// The three digits of a status.
fn status(digits: &[u8]) -> Option<u16> {
    let is_status = digits.len() == 3 && digits.iter().all(u8::is_ascii_digit);
    let status: u16 = std::str::from_utf8(digits).ok()?.parse().ok()?;
    Some(status).filter(|status| is_status && *status >= 100)
}

fn run(
    host: &mut impl Host,
    program: &'static str,
    project: &Project,
    args: &[&str],
    stdin: &[u8],
) -> Result<Output, ForgeError> {
    let bounds = Bounds {
        bytes: (MAX_ANSWER_BYTES + MAX_HEAD_BYTES) as u64,
        time: TIME,
    };
    let output = host.run_within(program, args, stdin, bounds);
    output.map_err(|error| match error {
        HostError::OutputTooLarge { .. } => too_large(project),
        HostError::Io {
            kind: ErrorKind::TimedOut,
            ..
        } => timed_out(program, project),
        error => ForgeError::Host(error),
    })
}

fn timed_out(program: &'static str, project: &Project) -> ForgeError {
    let host = project.host().to_string();
    ForgeError::TimedOut { program, host }
}

fn no_answer(program: &'static str, project: &Project, output: &Output) -> ForgeError {
    ForgeError::NoAnswer {
        program,
        host: project.host().to_string(),
        status: output.status,
    }
}

/// Runs `command` and gives what it wrote to standard output. Past one of the bounds it is ended as [`capture_each`] does it:
/// nobody waits for one that no signal reaches, or for what it started itself.
///
/// [`capture_each`]: crate::process::capture_each
pub(crate) fn capture_within(
    mut command: Command,
    program: &str,
    stdin: &[u8],
    bounds: Bounds,
) -> Result<Output, HostError> {
    let end = Instant::now() + bounds.time;
    let input = match stdin {
        [] => Stdio::null(),
        _ => Stdio::piped(),
    };
    let mut child = command
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(HostError::io("start", program))?;
    let output = converse(&mut child, program, stdin, bounds.bytes, end);
    if output.is_err() {
        kill_all([&mut child].into_iter());
    }
    output
}

/// Writes the input and reads the output at the same time. Nobody waits for the threads: a program that the child started
/// can hold its streams open after the time is over.
fn converse(
    child: &mut Child,
    program: &str,
    stdin: &[u8],
    most: u64,
    end: Instant,
) -> Result<Output, HostError> {
    let failed = |operation| HostError::io(operation, program);
    if let Some(mut pipe) = child.stdin.take() {
        let input = stdin.to_vec();
        // A program may end without reading all of its input. What it says then is the answer.
        Builder::new()
            .spawn(move || drop(pipe.write_all(&input)))
            .map_err(failed("start a thread for"))?;
    }
    let (sender, receiver) = channel();
    if let Some(pipe) = child.stdout.take() {
        let read = move || {
            let mut stdout = Vec::new();
            let read = pipe.take(most.saturating_add(1)).read_to_end(&mut stdout);
            // Nobody listens any more when the time is over.
            let _ = sender.send(read.map(|_| stdout));
        };
        Builder::new()
            .spawn(read)
            .map_err(failed("start a thread for"))?;
    }
    let too_late = || failed("wait for")(ErrorKind::TimedOut.into());
    let left = end.saturating_duration_since(Instant::now());
    let stdout = match receiver.recv_timeout(left) {
        Ok(read) => read.map_err(failed("read the output of"))?,
        Err(RecvTimeoutError::Timeout) => return Err(too_late()),
        Err(RecvTimeoutError::Disconnected) => {
            return Err(failed("read the output of")(io::ErrorKind::Other.into()));
        }
    };
    if stdout.len() as u64 > most {
        return Err(HostError::OutputTooLarge {
            program: program.to_string(),
            limit: most,
        });
    }
    // Mostly it ends with its output.
    let status = loop {
        match child.try_wait().map_err(failed("wait for"))? {
            Some(status) => break status,
            None if Instant::now() >= end => return Err(too_late()),
            None => sleep(PAUSE),
        }
    };
    match status.signal() {
        Some(signal) => Err(HostError::Killed {
            program: program.to_string(),
            signal,
        }),
        None => Ok(Output {
            status: status.code().unwrap_or(-1),
            stdout,
            stderr: Vec::new(),
        }),
    }
}
