//! The variables of each Git command, whole: the object directories are named for transport commands and for nothing else,
//! and every Git knows that gitregister started it.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{self, Receiver};

use register_core::sync::transport::{Ask, Change, RemoteRef};
use register_host::transport::TransportError;
use register_host::{Host, Repo};

use crate::support::git;
use crate::{Clone, Field, assert_same, each_git, passed, script};

/// The variables of a call that are about Git, but for those that every test has.
fn of_git(environment: &str) -> Vec<String> {
    let lines = environment.lines().filter(|line| {
        let is_known = line.starts_with("GIT_CONFIG_") || line.starts_with("GIT_NO_");
        (line.starts_with("GIT") && !is_known) || line.starts_with("LC_ALL")
    });
    let mut lines: Vec<String> = lines.map(str::to_string).collect();
    lines.sort();
    lines
}

/// A server on this machine that has nothing, and tells what it is asked.
fn server() -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/x", listener.local_addr().unwrap());
    let (tell, asked) = mpsc::channel();
    std::thread::spawn(move || {
        for connection in listener.incoming().take(8) {
            let mut connection = connection.unwrap();
            let mut request = [0; 4096];
            let size = connection.read(&mut request).unwrap_or(0);
            let request = String::from_utf8_lossy(&request[..size]).into_owned();
            if tell.send(request).is_err() {
                break;
            }
            let nothing = [
                "HTTP/1.1 404 Not Found",
                "Content-Length: 0",
                "Connection: close",
                "\r\n",
            ];
            let _ = connection.write_all(nothing.join("\r\n").as_bytes());
        }
    });
    (url, asked)
}

/// Pushes, and looks at a server with a header that holds a token. Nothing that is said has a trace in it.
fn says_no_trace(field: &Field, a: &mut Clone) {
    let one = a.commit(&[("one", "1\n")], &[]);
    let pushed = a.push(&[Change::write(RemoteRef::ledger(), one, None)]);
    assert_eq!(passed(&pushed.unwrap().words), "");

    let (url, asked) = server();
    git(&a.code, &["config", "remote.origin.url", &url]);
    let header = "Private-Token: SECRETtoken";
    field.configure("http.extraHeader", header);
    let error = a.look(&[Ask::Heads]).unwrap_err();
    let TransportError::Unreachable { words, .. } = error else {
        panic!("{error:?}");
    };
    let words = passed(&words);
    // A Git without support for http does not come that far.
    if !words.contains("remote helper") {
        let request = asked.try_recv().unwrap();
        assert!(request.contains(header), "it was sent");
        assert!(words.contains("not found"), "{words}");
    }
    let has_trace = words.contains("SECRETtoken") || words.contains("start git");
    assert!(!has_trace, "{words}");
}

// REQ-STORE-004, REQ-SYNC-006, REQ-SYNC-009
#[test]
fn only_transport_commands_reach_the_objects_of_both() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let two = a.commit(&[("two", "2\n")], &[&one]);
        a.publish(&one, None);
        git(
            &a.code,
            &[
                "fetch",
                "-q",
                "origin",
                &format!("{}:refs/kept", crate::LEDGER),
            ],
        );
        // It keeps the environment of the last call of each subcommand.
        let real = field.real_git();
        let seen = field.at("seen");
        std::fs::create_dir(&seen).unwrap();
        let body = format!(
            "for arg; do case $arg in ls-remote|fetch|push|config|rev-parse|rev-list|cat-file|pack-objects|index-pack)
            env > '{seen}'/$arg; break;; esac; done; exec '{real}' \"$@\""
        );
        script(&field.at("bin/git"), &body);
        let path = format!("{}:{}", field.at("bin"), field.path());
        // What a hook gets is not what these commands use.
        let code = field.at("a");
        let objects = format!("{code}/.git/objects");
        let wrong = [
            ("PATH", path.as_str()),
            ("GIT_OBJECT_DIRECTORY", &objects),
            ("GIT_SHALLOW_FILE", "x"),
            ("LC_ALL", "de_DE"),
        ];
        std::fs::remove_dir_all(a.layout.register()).unwrap();
        let mut a = field.open_with(&code, &wrong);
        // The helper makes no commits with the noted Git.
        let read = |name: &str| of_git(&std::fs::read_to_string(format!("{seen}/{name}")).unwrap());
        let own = "GITREGISTER_OWN_GIT=1";
        let prompt = "GIT_TERMINAL_PROMPT=0";
        let c = "LC_ALL=C";
        let shallow = "GIT_SHALLOW_FILE=";
        let of_code = format!("GIT_ALTERNATE_OBJECT_DIRECTORIES=\"{code}/.git/objects\"");
        let store = format!("{code}/.git/register/store.git/objects");
        assert!(read("rev-parse").contains(&own.to_string()));
        // Git from 2.45 on fetches nothing by itself then, in a clone that leaves files out.
        let is_told_not_to_fetch = |name: &str| {
            let seen = std::fs::read_to_string(format!("{seen}/{name}")).unwrap();
            seen.lines().any(|line| line == "GIT_NO_LAZY_FETCH=1")
        };

        assert_eq!(a.ledger(), Some(one.clone()));
        let [normal, event, perf] = ["", "_EVENT", "_PERF"].map(|of| format!("GIT_TRACE2{of}=0"));
        let (normal, event, perf) = (normal.as_str(), event.as_str(), perf.as_str());
        assert_eq!(
            read("ls-remote"),
            [own, prompt, normal, event, perf, c].map(str::to_string)
        );
        assert_eq!(read("config"), [own, prompt, "LC_ALL=de_DE"]);

        a.fetch_ledger(None);
        let objects = format!("GIT_OBJECT_DIRECTORY={store}");
        assert_eq!(
            read("fetch"),
            [
                own, &of_code, &objects, shallow, prompt, normal, event, perf, c
            ]
        );
        // Copying reads from both, and writes with the store alone in sight.
        let given = "LC_ALL=de_DE";
        assert_eq!(read("pack-objects"), [own, &of_code, prompt, given]);
        for name in ["cat-file", "index-pack", "rev-list"] {
            assert_eq!(read(name), [own, prompt, given], "{name}");
        }

        crate::make_commit(&a.layout.store(), &[("two", "2\n")], &[&one]);
        a.push(&[Change::write(
            RemoteRef::ledger(),
            two.clone(),
            Some(one.clone()),
        )])
        .unwrap();
        assert_eq!(
            read("push"),
            [
                own, &of_code, &objects, shallow, prompt, normal, event, perf, c
            ]
        );

        for name in ["ls-remote", "fetch", "push", "config", "pack-objects"] {
            assert!(is_told_not_to_fetch(name), "{name}");
        }

        a.host
            .git(Repo::Code, &["cat-file", "-e", "HEAD"], b"")
            .unwrap();
        assert_eq!(read("cat-file"), [own, prompt, "LC_ALL=de_DE"]);
        a.look(&[Ask::Heads]).unwrap();
    });
}

// REQ-PRIV-001, REQ-NFR-006, ARCHITECTURE section 7.1: what a transport command writes to standard error is shown and
// stored. A trace that the user asked Git for would be in it, and one of curl has the headers with their tokens.
#[test]
fn no_trace_is_in_what_a_transport_command_says() {
    let traces = [
        "GIT_TRACE",
        "GIT_TRACE_CURL",
        "GIT_TRACE_PACKET",
        "GIT_TRACE2",
        "GIT_TRACE2_EVENT",
        "GIT_CURL_VERBOSE",
    ];
    let traced: Vec<(&str, &str)> = traces.iter().map(|name| (*name, "1")).collect();
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let a = field.clone("a");
        says_no_trace(&field, &mut field.open_with(&a.code, &traced));
    });
}

// The same for a trace that the configuration of the user asks for. With `trace2.configParams` it has the header.
#[test]
fn no_trace_of_the_configuration_is_in_what_a_transport_command_says() {
    each_git(|program| {
        for target in ["normalTarget", "eventTarget", "perfTarget"] {
            let field = Field::new(program, "sha1");
            let a = field.clone("a");
            field.configure("trace2.configParams", "http.*");
            field.configure(&format!("trace2.{target}"), "2");
            // An empty variable would leave it to the configuration.
            for given in [&[][..], &[("GIT_TRACE2", ""), ("GIT_TRACE2_PERF", "2")]] {
                let code = &a.code;
                git(code, &["config", "remote.origin.url", &field.url()]);
                let mut a = field.open_with(code, given);
                git(
                    "/",
                    &["-C", &field.remote, "update-ref", "-d", crate::LEDGER],
                );
                says_no_trace(&field, &mut a);
            }
        }
    });
}

// REQ-STORE-004: a form that the core does not build is refused, whoever asks.
#[test]
fn no_other_form_of_a_transport_command_runs() {
    let field = Field::new("", "sha1");
    let mut a = field.clone("a");
    let before = a.footprint();
    let common = [
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "maintenance.auto=false",
        "-c",
        "gc.auto=0",
    ];
    for args in [
        &["ls-remote"][..],
        &["ls-remote", "origin"],
        &["fetch", "origin"],
        &["push", "origin", "HEAD:refs/heads/x"],
        &["push", "--mirror", "origin"],
        &["-c", "gc.auto=0", "fetch", "origin"],
        &[&common[..], &["push", "--", "origin", "HEAD:refs/heads/x"]].concat(),
        &[&common[..], &["ls-remote", "--", "origin"]].concat(),
        &[&common[..], &["ls-remote", "--", "origin", "refs/x"]].concat(),
        &[&common[..], &["config", "a.b", "c"]].concat(),
    ] {
        assert!(a.host.git(Repo::Code, args, b"").is_err(), "{args:?}");
    }
    assert_same(&before, &a.footprint());
}
