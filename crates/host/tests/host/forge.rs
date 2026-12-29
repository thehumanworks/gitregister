//! Asking a forge: which program does it, what it is given, and where a token stands. No forge is asked here.

use std::fs;
use std::time::{Duration, Instant};

use register_core::forge::{Project, Servers, Setting};
use register_core::record::Forge;
use register_host::fake::{Call, FakeHost};
use register_host::forge::{Answer, Bounds, ForgeError, Method, ask};
use register_host::{Host, HostError, Output};

use crate::support::TempDir;
use crate::{host, host_with};

/// Made up, and with the two signs that a configuration of `curl` gives a meaning.
const TOKEN: &str = r#"made-up"to\ken"#;
/// The same as such a file has it.
const WRITTEN: &str = r#"made-up\"to\\ken"#;
const LIMIT: usize = 16 * 1024 * 1024;

fn project(url: &str, forge: Forge) -> Project {
    Project::find(url, Some(Setting::Forge(forge)), &Servers::default()).unwrap()
}

fn github() -> Project {
    project("git@github.com:o/r.git", Forge::GitHub)
}

fn enterprise() -> Project {
    project("git@code.example.com:o/r.git", Forge::GitHub)
}

fn gitlab() -> Project {
    project("https://gitlab.example.com:8443/g/p.git", Forge::GitLab)
}

fn output(status: i32, stdout: &[u8]) -> Result<Output, HostError> {
    let (stdout, stderr) = (stdout.to_vec(), b"a secret".to_vec());
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// An answer that says nothing of pages.
fn plain(status: u16, body: &[u8]) -> Answer {
    Answer {
        status,
        body: body.to_vec(),
        has_next: None,
    }
}

fn missing(program: &str) -> Result<Output, HostError> {
    let program = program.to_string();
    Err(HostError::ProgramNotFound { program })
}

/// What the forge's own program is given for the question `x/y`.
fn own<'a>(program: &str, host: &'a str) -> (String, Vec<&'a str>) {
    let args = vec![
        "api",
        "--hostname",
        host,
        "--method",
        "GET",
        "--include",
        "x/y",
    ];
    (program.to_string(), args)
}

/// Asks with a host whose own program answers like this.
fn asked(project: &Project, answer: Result<Output, HostError>) -> Result<Answer, ForgeError> {
    let (program, name) = match project.forge() {
        Forge::GitHub => ("gh", "github.com"),
        Forge::GitLab => ("glab", "gitlab.example.com:8443"),
    };
    let mut host = FakeHost::new();
    // It is not needed when the program is there.
    host.env.insert("GITHUB_TOKEN".into(), TOKEN.into());
    let (program, args) = own(program, name);
    host.expect(Call::run(&program, &args, b""), answer);
    let answer = ask(&mut host, project, Method::Get, "x/y", "");
    assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
    answer
}

/// A project, the variables, the address of the question and the header with the token.
type Case<'a> = (Project, &'a [(&'a str, &'a str)], &'a str, &'a str);

/// Asks with `curl`, which gets this configuration and answers like this.
fn with_curl(
    project: &Project,
    variables: &[(&str, &str)],
    (method, body): (Method, &str),
    configuration: &str,
    answer: Result<Output, HostError>,
) -> Result<Answer, ForgeError> {
    let mut host = FakeHost::new();
    for (name, value) in variables {
        host.env.insert(name.to_string(), value.to_string());
    }
    let program = match project.forge() {
        Forge::GitHub => "gh",
        Forge::GitLab => "glab",
    };
    let mut args = own(program, project.host()).1;
    let of_method = format!("{method:?}").to_uppercase();
    args[4] = &of_method;
    if !body.is_empty() {
        let more = ["--input", "-", "--header", "Content-Type: application/json"];
        args.splice(6..6, more);
    }
    host.expect(Call::run(program, &args, body.as_bytes()), missing(program));
    let args = ["--disable", "--config", "-"];
    host.expect(Call::run("curl", &args, configuration.as_bytes()), answer);
    let answer = ask(&mut host, project, method, "x/y", body);
    assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
    answer
}

/// The configuration of a question.
fn configuration(url: &str, header: &str) -> String {
    format!(
        "silent\ninclude\ngloboff\nproto = \"=https\"\nmax-time = \"30\"\nurl = \"{url}\"\nheader = \"{header}\"\nwrite-out = \"\\n%{{http_code}}\"\n"
    )
}

const OF_GITHUB: &str = "https://api.github.com/x/y";
const OF_ENTERPRISE: &str = "https://code.example.com/api/v3/x/y";
const OF_GITLAB: &str = "https://gitlab.example.com:8443/api/v4/x/y";

// REQ-FORGE-005, ARCHITECTURE section 5.11: the program of the forge has the user's login, so it comes first.
#[test]
fn the_program_of_the_forge_is_taken_when_it_is_there() {
    let printed = b"HTTP/2.0 200 OK\r\nX: HTTP/1.1 500\r\n\r\n[\n\n]\n";
    for project in [github(), gitlab()] {
        let answer = asked(&project, output(0, printed)).unwrap();
        assert_eq!((answer.status, &answer.body[..]), (200, &b"[\n\n]\n"[..]));
        // It says with its status that the forge refused.
        let printed = b"HTTP/2.0 404 Not Found\nX: y\n\n{}";
        let answer = asked(&project, output(1, printed)).unwrap();
        assert_eq!((answer.status, &answer.body[..]), (404, &b"{}"[..]));
    }
}

// REQ-FORGE-005, REQ-NFR-008: `glab` promises no line with the status. A success without one is taken for that, and a failure
// is never taken for an answer.
#[test]
fn a_status_that_is_not_printed_is_not_made_up() {
    let missing = &b"{\"message\":\"404 Not Found\"}"[..];
    for project in [github(), gitlab()] {
        for (head, body) in [
            (&b"Server: x\r\nX-Total: 1\r\n\r\n"[..], &b"[1]"[..]),
            (b"", b"[1]"),
            (b"", b"\n {}\n"),
            (b"", missing),
        ] {
            let printed = [head, body].concat();
            let answer = asked(&project, output(0, &printed)).unwrap();
            assert_eq!((answer.status, &answer.body[..]), (200, body));
            let program = match project.forge() {
                Forge::GitHub => "gh",
                Forge::GitLab => "glab",
            };
            let (host, status) = (project.host().to_string(), 1);
            let expected = ForgeError::NoAnswer {
                program,
                host,
                status,
            };
            let failed = asked(&project, output(1, &printed));
            assert_eq!(failed, Err(expected));
        }
    }
}

// REQ-NFR-006, DECISIONS D53 point 8: the token is given on standard input, once, and never as an argument.
#[test]
fn curl_gets_the_token_on_its_standard_input() {
    let bearer = format!("Authorization: Bearer {WRITTEN}");
    let private = format!("PRIVATE-TOKEN: {WRITTEN}");
    let here = ("GITHUB_SERVER_URL", "https://code.example.com");
    let cases: [Case<'_>; 10] = [
        (github(), &[("GITHUB_TOKEN", TOKEN)], OF_GITHUB, &bearer),
        (github(), &[("GH_TOKEN", TOKEN)], OF_GITHUB, &bearer),
        (
            github(),
            &[
                ("GITHUB_TOKEN", "other"),
                ("GH_TOKEN", TOKEN),
                ("GH_ENTERPRISE_TOKEN", "third"),
            ],
            OF_GITHUB,
            &bearer,
        ),
        (
            enterprise(),
            &[
                ("GH_ENTERPRISE_TOKEN", TOKEN),
                ("GITHUB_ENTERPRISE_TOKEN", "other"),
                ("GH_TOKEN", "third"),
                ("GITHUB_TOKEN", "fourth"),
                here,
            ],
            OF_ENTERPRISE,
            &bearer,
        ),
        (
            enterprise(),
            &[
                ("GITHUB_ENTERPRISE_TOKEN", TOKEN),
                ("GITHUB_TOKEN", "other"),
                here,
            ],
            OF_ENTERPRISE,
            &bearer,
        ),
        // The token of a pipeline is for its server, and `GH_TOKEN` is for github.com.
        (
            enterprise(),
            &[("GITHUB_TOKEN", TOKEN), ("GH_TOKEN", "other"), here],
            OF_ENTERPRISE,
            &bearer,
        ),
        (
            github(),
            &[("GH_TOKEN", TOKEN), ("GITHUB_TOKEN", "other"), here],
            OF_GITHUB,
            &bearer,
        ),
        (
            github(),
            &[
                ("GITHUB_TOKEN", TOKEN),
                ("GITHUB_SERVER_URL", "https://github.com"),
            ],
            OF_GITHUB,
            &bearer,
        ),
        (gitlab(), &[("GITLAB_TOKEN", TOKEN)], OF_GITLAB, &private),
        // The token of a job is not used, and that of another forge does not leave for this one.
        (
            gitlab(),
            &[
                ("GITLAB_TOKEN", TOKEN),
                ("CI_JOB_TOKEN", "other"),
                ("GITHUB_TOKEN", "third"),
            ],
            OF_GITLAB,
            &private,
        ),
    ];
    for (project, variables, url, header) in cases {
        let input = configuration(url, header);
        assert_eq!(input.matches(WRITTEN).count(), 1);
        let get = (Method::Get, "");
        let printed = output(0, b"HTTP/2 200 \r\nserver: x\r\n\r\n[1]\n\n200");
        let answer = with_curl(&project, variables, get, &input, printed);
        assert_eq!(answer, Ok(plain(200, b"[1]\n")));
    }
}

// REQ-NFR-006: a body is one value of the configuration, whatever is in it.
#[test]
fn a_body_goes_to_the_program_as_it_is() {
    let body = "{\"a\":\"\\\"b\\n@c\"}\nurl = \"https://evil.example\"";
    let header = format!("Authorization: Bearer {WRITTEN}");
    let end = "write-out";
    let of_body = r#"request = "PATCH"
header = "Content-Type: application/json"
data-raw = "{\"a\":\"\\\"b\\n@c\"}\nurl = \"https://evil.example\""
write-out"#;
    let input = configuration(OF_GITHUB, &header).replace(end, of_body);
    let variables = [("GH_TOKEN", TOKEN)];
    let sent = (Method::Patch, body);
    let printed = output(0, b"HTTP/2 201 \r\n\r\n\n201");
    let answer = with_curl(&github(), &variables, sent, &input, printed);
    assert_eq!(answer, Ok(plain(201, b"")));
}

// REQ-FORGE-001, REQ-FORGE-002: a deletion has no body, and neither has its answer.
#[test]
fn a_deletion_is_sent_as_one() {
    let deleted = plain(204, b"");
    for (project, program) in [(github(), "gh"), (gitlab(), "glab")] {
        let mut host = FakeHost::new();
        let mut args = own(program, project.host()).1;
        args[4] = "DELETE";
        let printed = b"HTTP/2.0 204 No Content\r\nX: y\r\n\r\n";
        host.expect(Call::run(program, &args, b""), output(0, printed));
        let answer = ask(&mut host, &project, Method::Delete, "x/y", "");
        assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
        assert_eq!(answer, Ok(deleted.clone()));
    }
    let bearer = format!("Authorization: Bearer {WRITTEN}");
    let private = format!("PRIVATE-TOKEN: {WRITTEN}");
    for (project, variable, url, header) in [
        (github(), "GH_TOKEN", OF_GITHUB, bearer),
        (gitlab(), "GITLAB_TOKEN", OF_GITLAB, private),
    ] {
        let input = configuration(url, &header);
        let input = input.replace("write-out", "request = \"DELETE\"\nwrite-out");
        let sent = (Method::Delete, "");
        let printed = output(0, b"HTTP/2 204 \r\nx: y\r\n\r\n\n204");
        let answer = with_curl(&project, &[(variable, TOKEN)], sent, &input, printed);
        assert_eq!(answer, Ok(deleted.clone()));
    }
}

// REQ-NFR-006: a line end in a token would be another option of `curl`, or another header.
#[test]
fn a_token_with_other_signs_is_refused() {
    for token in ["a\nurl = \"x\"", "a\r", "a b", "tökén", "a\0", " "] {
        let mut host = FakeHost::new();
        host.env.insert("GITLAB_TOKEN".into(), token.into());
        let args = own("glab", "gitlab.example.com:8443").1;
        host.expect(Call::run("glab", &args, b""), missing("glab"));
        let error = ask(&mut host, &gitlab(), Method::Get, "x/y", "").unwrap_err();
        let variable = "GITLAB_TOKEN";
        assert_eq!(error, ForgeError::NoToken { variable });
        assert!(host.unexpected().is_empty(), "nothing was sent");
        assert!(error.to_string().starts_with("GITLAB_TOKEN has a sign"));
    }
}

// REQ-FORGE-005: without a way to ask, it says what to provide.
#[test]
fn it_says_which_program_or_token_is_missing() {
    let without = |project: &Project, program: &str, variables: &[(&str, &str)]| {
        let mut host = FakeHost::new();
        for (name, value) in variables {
            host.env.insert(name.to_string(), value.to_string());
        }
        let args = own(program, project.host()).1;
        host.expect(Call::run(program, &args, b""), missing(program));
        let error = ask(&mut host, project, Method::Get, "x/y", "").unwrap_err();
        assert!(host.unexpected().is_empty(), "nothing was sent");
        error
    };
    let elsewhere = ("GITHUB_SERVER_URL", "https://github.com");
    let of_github = [("GITHUB_TOKEN", TOKEN), ("GH_TOKEN", TOKEN), elsewhere];
    for (project, program, variables, names) in [
        (github(), "gh", &[][..], "GH_TOKEN or GITHUB_TOKEN"),
        (
            github(),
            "gh",
            &[("GH_ENTERPRISE_TOKEN", TOKEN), ("GH_TOKEN", "")],
            "GH_TOKEN or GITHUB_TOKEN",
        ),
        // The token of another server does not go to github.com.
        (
            github(),
            "gh",
            &[
                ("GITHUB_TOKEN", TOKEN),
                ("GITHUB_SERVER_URL", "https://code.example.com"),
            ],
            "GH_TOKEN",
        ),
        // Those of github.com do not leave for another host.
        (
            enterprise(),
            "gh",
            &of_github,
            "GH_ENTERPRISE_TOKEN or GITHUB_ENTERPRISE_TOKEN",
        ),
        (gitlab(), "glab", &[("CI_JOB_TOKEN", "")], "GITLAB_TOKEN"),
    ] {
        let error = without(&project, program, variables);
        let (forge, says) = (project.forge(), format!("set {names} in"));
        let variables = names;
        assert_eq!(error, ForgeError::NoWay { forge, variables });
        let words = error.to_string();
        assert!(words.contains(&says), "{words}");
        assert!(words.contains(&format!("Install '{program}'")), "{words}");
    }
    // GitLab lets the token of a job read too little (DECISIONS D68).
    let error = without(&gitlab(), "glab", &[("CI_JOB_TOKEN", TOKEN)]);
    assert_eq!(error, ForgeError::JobToken);
    let words = error.to_string();
    assert!(words.contains("job token (CI_JOB_TOKEN) cannot"), "{words}");
    assert!(words.contains("Set GITLAB_TOKEN"), "{words}");

    let input = configuration(OF_GITHUB, &format!("Authorization: Bearer {WRITTEN}"));
    let variables = [("GH_TOKEN", TOKEN)];
    let get = (Method::Get, "");
    let error = with_curl(&github(), &variables, get, &input, missing("curl"));
    assert_eq!(error, Err(ForgeError::NoCurl(Forge::GitHub)));
}

// REQ-NFR-006, ARCHITECTURE section 7.2: what is no answer is an error, whose words are none of the program's.
#[test]
fn what_a_program_says_without_an_answer_is_not_passed_on() {
    let of_program = |status, printed: &[u8]| asked(&github(), output(status, printed));
    let host = || "github.com".to_string();
    let no_answer = |program, status| {
        let host = host();
        Err(ForgeError::NoAnswer {
            program,
            host,
            status,
        })
    };
    assert_eq!(of_program(4, b"a secret: log in"), no_answer("gh", 4));
    assert_eq!(of_program(1, b""), no_answer("gh", 1));
    // The connection broke in the middle.
    let half = b"HTTP/2.0 200 OK\n\n[{\"a\":";
    assert_eq!(of_program(1, half), no_answer("gh", 1));
    let program = "gh";
    for printed in [
        &b""[..],
        b"\n",
        b"ok",
        b"Server: x\n",
        b"Done: see the page\nno header\n\n[]",
        b": x\n\n[]",
        b"HTTP/2.0 200 OK",
        b"HTTP/2.0 200 OK\nX: y\n",
        b"HTTP/2.0 OK\n\n[]",
        b"HTTP/2.0 2000 OK\n\n[]",
        b"HTTP/2.0 099 OK\n\n[]",
        b"HTTP/2.0\n\n[]",
    ] {
        let error = of_program(0, printed);
        assert_eq!(error, Err(ForgeError::NotUnderstood { program }));
    }

    let input = configuration(OF_GITHUB, &format!("Authorization: Bearer {WRITTEN}"));
    let of_curl = |status, printed: &[u8]| {
        let variables = [("GH_TOKEN", TOKEN)];
        let get = (Method::Get, "");
        with_curl(&github(), &variables, get, &input, output(status, printed))
    };
    assert_eq!(of_curl(6, b"\n000"), no_answer("curl", 6));
    let (program, host) = ("curl", host());
    let late = Err(ForgeError::TimedOut { program, host });
    assert_eq!(of_curl(28, b"[\n200"), late);
    for printed in [
        &b""[..],
        b"200",
        b"[]",
        b"HTTP/2 200\n\n[]\n000",
        b"HTTP/2 200\n\n[]\n20",
        b"HTTP/2 200\n\n[]\n2000",
        // It was asked for the headers, so they are there, and with the same status.
        b"[]\n200",
        b"x: y\n\n[]\n200",
        b"HTTP/2 200\nx: y\n200",
        b"HTTP/2 200\nno header\n\n[]\n200",
        b"HTTP/2 500\n\n[]\n200",
        b"HTTP/2 200\n\nHTTP/2 500\n\n[]\n200",
    ] {
        let error = of_curl(0, printed);
        assert_eq!(error, Err(ForgeError::NotUnderstood { program }));
    }
    for error in [of_program(4, b"a secret"), of_curl(6, b"a secret\n000")] {
        let words = error.unwrap_err().to_string();
        assert!(!words.contains("secret") && !words.contains("made-up"));
        assert!(words.contains("github.com gave no answer"), "{words}");
    }
}

// REQ-NFR-008, ARCHITECTURE section 5.11: 16 MiB an answer, whatever its headers are.
#[test]
fn an_answer_has_at_most_16_mib() {
    let head = b"HTTP/2.0 200 OK\nX: y\n\n";
    let of = |size| [&head[..], &vec![b' '; size]].concat();
    let answer = asked(&gitlab(), output(0, &of(LIMIT))).unwrap();
    assert_eq!(answer.body.len(), LIMIT);
    let host = "gitlab.example.com:8443".to_string();
    let too_large = Err(ForgeError::TooLarge { host });
    assert_eq!(asked(&gitlab(), output(0, &of(LIMIT + 1))), too_large);
    let (program, limit) = ("glab".to_string(), 1);
    let ended = Err(HostError::OutputTooLarge { program, limit });
    assert_eq!(asked(&gitlab(), ended), too_large);
}

/// Asks github.com with `curl`, which prints this.
fn curl_prints(printed: &[u8]) -> Result<Answer, ForgeError> {
    let input = configuration(OF_GITHUB, &format!("Authorization: Bearer {WRITTEN}"));
    let (variables, get) = ([("GH_TOKEN", TOKEN)], (Method::Get, ""));
    with_curl(&github(), &variables, get, &input, output(0, printed))
}

// REQ-FORGE-001, REQ-LINEAGE-004, DECISIONS D81 point 4: whether a `Link` header names a next page, with each of the programs. The
// address in it goes nowhere.
#[test]
fn a_link_header_says_whether_a_page_follows() {
    let next = r#"<https://evil.test/x?page=2>; rel="next""#;
    let last = r#"<https://evil.test/x?page=9>; rel="last""#;
    let link = |value: &str| format!("Link: {value}\r\n");
    for (headers, has_next) in [
        (String::new(), None),
        ("X-Link: <a>; rel=\"next\"\r\n".to_string(), None),
        ("X: Link: <a>; rel=\"next\"\r\n".to_string(), None),
        (link(next), Some(true)),
        (link(last), Some(false)),
        (link(""), Some(false)),
        (link(&format!("{last}, {next}")), Some(true)),
        (link(&format!("{next}, {last}")), Some(true)),
        (link(&format!("{next},{last}")), Some(true)),
        // The name and the relation in any letters, with and without quotes and spaces.
        ("LINK: <a>; rel=\"next\"\r\n".to_string(), Some(true)),
        ("link:<a>;rel=next\r\n".to_string(), Some(true)),
        (link("<a> ; REL = \"NEXT\""), Some(true)),
        (link(r#"<a>; rel="last next""#), Some(true)),
        (link(r#"<a>; title="x"; rel=next; type=y"#), Some(true)),
        // Several headers are one list.
        (link(next) + &link(last), Some(true)),
        (link(last) + "X: y\r\n" + &link(next), Some(true)),
        (link(last) + &link(last), Some(false)),
        // The word in another place says nothing.
        (link("<a?rel=next>; rel=last"), Some(false)),
        (link("<a;rel=next,b>; rel=last"), Some(false)),
        (link(r#"<a>; title="; rel=next""#), Some(false)),
        (link(r#"<a>; title="\"; rel=next; x""#), Some(false)),
        (link(r#"<a>; title="x, <b>; rel=next""#), Some(false)),
        (link(r#"<a>; rel="nextpage""#), Some(false)),
        (link("<a>; rel=prev; x=next"), Some(false)),
        (link("<a>; rev=next"), Some(false)),
        // One that is not whole.
        (link("<a; rel=next"), Some(false)),
        (link("<a>; rel"), Some(false)),
        (link("<a>; rel=\"next"), Some(false)),
    ] {
        let printed = format!("HTTP/2.0 200 OK\r\nServer: x\r\n{headers}X: y\r\n\r\n[1]");
        let expected = Answer {
            has_next,
            ..plain(200, b"[1]")
        };
        for project in [github(), gitlab()] {
            let answer = asked(&project, output(0, printed.as_bytes()));
            assert_eq!(answer.as_ref(), Ok(&expected), "{headers}");
        }
        let answer = curl_prints(format!("{printed}\n200").as_bytes());
        assert_eq!(answer, Ok(expected), "{headers}");
    }
    // Without the line with the status, and without any header.
    let answer = asked(
        &gitlab(),
        output(0, format!("{}\r\n[]", link(next)).as_bytes()),
    );
    assert_eq!(answer.unwrap().has_next, Some(true));
    assert_eq!(asked(&gitlab(), output(0, b"[]")).unwrap().has_next, None);
}

// REQ-FORGE-005, REQ-NFR-008: `curl` prints the head of a proxy and that of a `100 Continue` too. Only the last one is that of the
// answer, and the body after it is what the forge sent, to the byte.
#[test]
fn the_head_before_the_real_one_is_left_out() {
    let link = "Link: <a>; rel=\"next\"\r\n";
    let real = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{link}\r\n");
    let with_length = format!("HTTP/1.1 200 OK\r\ncontent-length: 41\r\n{link}\r\n");
    let bare = format!("HTTP/2 200 \r\n{link}\r\n");
    let like_a_head = "HTTP/1.1 500 X\r\nContent-Type: x\r\n\r\n[1]";
    let proxy = "HTTP/1.1 200 Connection established\r\nLink: <a>; rel=last\r\n\r\n";
    let continues = "HTTP/1.1 100 Continue\r\n\r\n";
    let refused = "HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 9\r\n\r\n";
    let empty = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
    for (before, head, body) in [
        ("", &real, "[1]"),
        (proxy, &real, "[1]\r\n\n"),
        (continues, &real, "[1]"),
        (empty, &real, "[1]"),
        (&[proxy, continues][..].concat(), &real, "[1]"),
        (&[refused, proxy][..].concat(), &real, "[1]"),
        (proxy, &bare, "[1]"),
        // A body that begins like a head stays one.
        ("", &real, like_a_head),
        ("", &with_length, like_a_head),
        (proxy, &real, like_a_head),
        ("", &real, "HTTP/1.1 200 OK\r\n\r\n"),
        ("", &bare, "HTTP/1.1 is no head"),
        ("", &real, "Link: <a>; rel=last\r\n\r\n[1]"),
        ("", &real, ""),
        ("", &real, "\n\n"),
    ] {
        let printed = format!("{before}{head}{body}\n200");
        let expected = Answer {
            has_next: Some(true),
            ..plain(200, body.as_bytes())
        };
        assert_eq!(curl_prints(printed.as_bytes()), Ok(expected), "{printed}");
    }
    // Any bytes at all.
    let body: Vec<u8> = (0..=255).collect();
    let printed = [real.as_bytes(), &body, b"\n200"].concat();
    assert_eq!(curl_prints(&printed).unwrap().body, body);
}

/// The settings that say which forge a host is.
const SETTINGS: &str = "Check with register.<remote>.forge or register.forge that";

// REQ-NFR-008, REQ-NFR-006, REQ-FORGE-005: headers that are too long, or that do not end, are refused like an answer that is too large, and no
// word of them is in the sentence.
#[test]
fn headers_have_a_limit() {
    let head = |filler: usize| {
        let start = "HTTP/1.1 200 OK\r\nContent-Type: x\r\nX: secret";
        let rest = "x".repeat(filler - start.len() - 4);
        format!("{start}{rest}\r\n\r\n")
    };
    let most = 64 * 1024;
    let too_large = |host: &str| {
        let host = host.to_string();
        Err(ForgeError::HeadTooLarge { host })
    };
    let (own, by_curl) = ("gitlab.example.com:8443", "github.com");
    let printed = head(most) + "[]";
    assert_eq!(
        asked(&gitlab(), output(0, printed.as_bytes())),
        Ok(plain(200, b"[]"))
    );
    assert_eq!(
        curl_prints(format!("{printed}\n200").as_bytes()),
        Ok(plain(200, b"[]"))
    );
    let endless = format!("HTTP/1.1 200 OK\r\n{}", "X: secret\r\n".repeat(10_000));
    for printed in [head(most + 1) + "[]", endless] {
        let answer = asked(&gitlab(), output(0, printed.as_bytes()));
        assert_eq!(answer, too_large(own));
        assert_eq!(
            asked(&gitlab(), output(1, printed.as_bytes())),
            too_large(own)
        );
        let answer = curl_prints(format!("{printed}\n200").as_bytes());
        assert_eq!(answer, too_large(by_curl));
        let words = answer.unwrap_err().to_string();
        assert!(words.contains("larger than 64 KiB"), "{words}");
        assert!(words.contains(SETTINGS), "{words}");
        assert!(!words.contains("secret") && !words.contains("MiB"));
    }
    // All heads together.
    let printed = format!(
        "{}{}[]\n200",
        head(most / 2).replace("200", "100"),
        head(most / 2 + 1)
    );
    assert_eq!(curl_prints(printed.as_bytes()), too_large(by_curl));
    // A body of the most bytes is still taken with them.
    let printed = [head(most).as_bytes(), &vec![b' '; LIMIT], b"\n200"].concat();
    assert_eq!(curl_prints(&printed).unwrap().body.len(), LIMIT);
    let printed = [head(200).as_bytes(), &vec![b' '; LIMIT + 1], b"\n200"].concat();
    let host = by_curl.to_string();
    let too_large = curl_prints(&printed).unwrap_err();
    assert_eq!(too_large, ForgeError::TooLarge { host });
    assert!(too_large.to_string().contains(SETTINGS), "{too_large}");
}

fn bounds(bytes: u64, time: Duration) -> Bounds {
    Bounds { bytes, time }
}

const LONG: Duration = Duration::from_secs(120);

// ARCHITECTURE section 5.11: a program that hangs, or whose output does, is ended.
#[test]
fn a_program_that_takes_too_long_is_ended() {
    let dir = TempDir::new();
    // The second closes its output and stays; the third leaves a child that holds the output.
    for script in [
        "echo $$ > pid; exec sleep 20",
        "echo $$ > pid; exec sleep 20 >&-",
        "echo $$ > pid; sleep 20 & wait",
    ] {
        let mut host = host(dir.path());
        let start = Instant::now();
        let bounds = bounds(10, Duration::from_millis(1_500));
        let error = host.run_within("/bin/sh", &["-c", script], b"x", bounds);
        let error = error.unwrap_err();
        assert!(start.elapsed() >= Duration::from_millis(1_500), "{script}");
        assert!(start.elapsed() < Duration::from_secs(19), "{script}");
        let HostError::Io { kind, .. } = error else {
            panic!("{error:?}");
        };
        assert_eq!(kind, std::io::ErrorKind::TimedOut);
        let pid = fs::read_to_string(dir.at("pid")).unwrap();
        let check = ["-c", "kill -s 0 \"$0\" 2>/dev/null", pid.trim_end()];
        let alive = host.run("/bin/sh", &check, b"").unwrap();
        assert_ne!(alive.status, 0, "it is still there: {script}");
    }
}

// REQ-NFR-008
#[test]
fn a_program_is_read_up_to_its_bound() {
    let mut host = host("/");
    let mut run = |script: &str, input: &[u8], most| {
        let args = ["-c", script];
        host.run_within("/bin/sh", &args, input, bounds(most, LONG))
    };
    let large = vec![b'x'; 1_000_000];
    // It is asked a lot and says a lot at once.
    let output = run("cat", &large, 1_000_000).unwrap();
    assert!(output.stdout == large && output.status == 0);
    let (program, limit) = ("/bin/sh".to_string(), 999_999);
    let error = run("cat", &large, 999_999).unwrap_err();
    assert_eq!(error, HostError::OutputTooLarge { program, limit });
    // What it says as errors is not read, and neither has it to read its input.
    let script = "yes | head -c 1000000 >&2; echo done; exit 3";
    let output = run(script, &large, 5).unwrap();
    assert_eq!((output.status, &output.stdout[..]), (3, &b"done\n"[..]));
    assert_eq!(output.stderr, b"");
    let (program, signal) = ("/bin/sh".to_string(), 9);
    let error = run("kill -9 $$", b"", 5).unwrap_err();
    assert_eq!(error, HostError::Killed { program, signal });
    let error = host.run_within("no-such-program", &[], b"", bounds(5, LONG));
    let program = "no-such-program".to_string();
    assert_eq!(error, Err(HostError::ProgramNotFound { program }));
}

// REQ-STORE-004, REQ-PRIV-001, ARCHITECTURE section 5.11: the program needs the login of the user and nothing of ours.
#[test]
fn a_program_of_a_forge_gets_the_environment_of_the_user() {
    let given = [
        ("GH_TOKEN", "t"),
        ("GLAB_CONFIG_DIR", "/c"),
        ("GIT_SSH_COMMAND", "s"),
        ("GIT_DIR", "/x"),
        ("GIT_INDEX_FILE", "/x"),
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "a.b"),
        ("GIT_CONFIG_VALUE_0", "c"),
        ("GIT_NO_REPLACE_OBJECTS", "1"),
        ("GIT_NO_LAZY_FETCH", "1"),
        ("GITREGISTER_OWN_GIT", "1"),
    ];
    let mut host = host_with("/", &given);
    let output = host.run_within("env", &[], b"", bounds(1 << 20, LONG));
    let text = String::from_utf8(output.unwrap().stdout).unwrap();
    let names = text.lines().filter_map(|line| line.split('=').next());
    // Programs of Nix on macOS are given this one by the system.
    let names = names.filter(|name| *name != "__CF_USER_TEXT_ENCODING");
    let mut names = Vec::from_iter(names);
    names.sort_unstable();
    let expected = [
        "GH_TOKEN",
        // Every process of a test has it.
        "GIT_CEILING_DIRECTORIES",
        "GIT_CONFIG_NOSYSTEM",
        "GIT_SSH_COMMAND",
        "GLAB_CONFIG_DIR",
        "HOME",
        "PATH",
    ];
    assert_eq!(names, expected);
}

// REQ-NFR-008. Neither the caller nor a sibling may be killed. Run this test in its own process group.
#[test]
fn a_forge_client_cannot_leave_a_child_holding_both_pipes() {
    use crate::running::{Running, not_reaped, signal};
    use std::process::Command;

    const TEST: &str = "GITREGISTER_TEST_FORGE_GROUP";
    if std::env::var_os(TEST).is_none() {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "forge::a_forge_client_cannot_leave_a_child_holding_both_pipes",
            ])
            .env(TEST, "yes")
            .envs([crate::support::ceiling()]);
        assert!(Running::start(&mut command).wait().unwrap().success());
        return;
    }

    let dir = TempDir::new();
    let mut host = host(dir.path());
    let mut sibling = Command::new("sleep").arg("60").spawn().unwrap();
    // This one keeps both pipes even after its parent has exited. Its input is larger than the pipe.
    let script = "exec 3<&0; sleep 60 <&3 & echo $! > pid";
    let end = Duration::from_millis(1_500);
    let answer = host.run_within(
        "/bin/sh",
        &["-c", script],
        &vec![0; 1_000_000],
        bounds(10, end),
    );
    assert!(sibling.try_wait().unwrap().is_none());
    sibling.kill().unwrap();
    sibling.wait().unwrap();
    assert!(matches!(
        answer,
        Err(HostError::Io {
            kind: std::io::ErrorKind::TimedOut,
            ..
        })
    ));
    let pid = fs::read_to_string(dir.at("pid")).unwrap();
    let pid = pid.trim_end();
    let start = Instant::now();
    while signal("0", pid) && not_reaped(&[pid]).is_empty() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "still running: {pid}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
