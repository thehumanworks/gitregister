//! What a forge is asked about the comments of a request, what its answers say, and what the hidden lines of gitregister's own
//! comment say (ARCHITECTURE section 5.11).

use std::collections::BTreeSet;

use register_core::forge::comments::{
    self, Comment, Listed, NoNumber, Pipeline, read_account, read_comment, read_comments,
    read_commit_count, read_listed, read_viewer, request_number, sent,
};
use register_core::forge::keeping::{Action, Bounds, Made, Next, NotDone, Stop, Write, begin};
use register_core::forge::mark::{FIRST_LINE, FORMAT, Mark, Stamp, is_equal, is_marked};
use register_core::forge::{Project, Servers, Setting};
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId, Time};
use register_core::json::{Json, Limits, parse};
use register_core::ledger::Ledger;
use register_core::message;
use register_core::record::{
    Body, Evidence, Forge, Link, LinkKind, Provider, Record, Scope, SessionBody, SessionEntry,
    SessionParts, Stats, StatsParts, Tombstone, TranscriptInfo, Void,
};
use register_kernel::sha256::hex_digest;

/// No session is held back.
const NONE: BTreeSet<SessionId> = BTreeSet::new();

fn id(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

fn key(name: &str) -> SessionKey {
    SessionKey::new(name).unwrap()
}

fn listed(digit: char, message: &str) -> Listed {
    Listed {
        id: id(digit),
        said: message::read(message.as_bytes()),
    }
}

fn project(url: &str, forge: Forge) -> Project {
    Project::find(url, Some(Setting::Forge(forge)), &Servers::default()).unwrap()
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D81 point 3: whether the number of a pipeline with this server and this project of
// the request is that of a request of the project that a remote leads to.
#[test]
fn whose_request_the_number_of_a_pipeline_is() {
    let (hub, lab) = (Forge::GitHub, Forge::GitLab);
    let (hub_url, lab_url) = ("https://git.test/o/r.git", "https://git.test/g/s/p.git");
    let on_port = "https://git.test:8443/o/r.git";
    let (server, with_port) = ("https://git.test", "https://git.test:8443");
    for (forge, remote, server, whose, is_its_own) in [
        // The end `.git` belongs to the address of a remote, not to the name of the project.
        (hub, hub_url, server, "o/r", true),
        (hub, "https://git.test/o/r", server, "o/r", true),
        (hub, "https://git.test/o/r.git/", server, "o/r", true),
        (hub, "git@git.test:o/r.git", server, "o/r", true),
        (hub, hub_url, server, "o/r.git", false),
        (lab, "https://git.test/g/s/p", "git.test", "g/s/p", true),
        (lab, lab_url, "git.test", "g/s/p.git", false),
        // An address of the web says on which port the server is. The other kinds do not.
        (hub, on_port, with_port, "o/r", true),
        (hub, on_port, server, "o/r", false),
        (hub, hub_url, with_port, "o/r", false),
        (hub, "https://git.test:443/o/r.git", server, "o/r", true),
        (hub, "ssh://git@git.test:2222/o/r.git", server, "o/r", true),
        (
            lab,
            "https://git.test:8443/g/p.git",
            "git.test",
            "g/p",
            false,
        ),
        (lab, "https://git.test:443/g/p.git", "git.test", "g/p", true),
        (
            lab,
            "ssh://git@git.test:2222/g/p.git",
            "git.test",
            "g/p",
            true,
        ),
        // A group in a group, and a part of the path.
        (lab, lab_url, "git.test", "g/s/p", true),
        (lab, lab_url, "git.test", "g/p", false),
        (lab, lab_url, "git.test", "g/s", false),
        (lab, lab_url, "git.test", "s/p", false),
        (lab, lab_url, "git.test", "p", false),
        (lab, lab_url, "git.test", "g/s/p/x", false),
        (lab, lab_url, "git.test", "/g/s/p", false),
        (lab, "https://git.test/g/s.git", "git.test", "g/s/p", false),
        // Of the server's address only the host counts, and that as a whole.
        (hub, hub_url, "https://git.test/", "o/r", true),
        (hub, hub_url, "https://git.test/some/path", "o/r", true),
        (hub, hub_url, "https://other.test/git.test", "o/r", false),
        (hub, hub_url, "https://git.test.other.test", "o/r", false),
        // What is empty is not said.
        (hub, hub_url, "", "o/r", false),
        (hub, hub_url, server, "", false),
        (hub, hub_url, "", "", false),
        (lab, lab_url, "", "g/s/p", false),
        (lab, lab_url, "git.test", "", false),
        (lab, lab_url, "", "", false),
        // The pipeline of a fork runs for a request of the project that it was made from.
        (hub, "https://git.test/above/r.git", server, "above/r", true),
        (hub, "https://git.test/fork/r.git", server, "above/r", false),
        (lab, "https://git.test/above/p", "git.test", "above/p", true),
        (lab, "https://git.test/fork/p", "git.test", "above/p", false),
    ] {
        let of_remote = project(remote, forge);
        let of = |number| of_remote.number_in(&pipeline(server, whose, number));
        let number = match forge {
            Forge::GitHub => "refs/pull/12/merge",
            Forge::GitLab => "12",
        };
        let expected = match is_its_own {
            true => Ok(12),
            false => Err(NoNumber::OfAnotherProject),
        };
        assert_eq!(of(number), expected, "{remote} {server} {whose}");
        assert_eq!(of(""), Err(NoNumber::None), "{remote} {server} {whose}");
    }
}

// REQ-FORGE-001, REQ-PRIV-001: a question has the project and numbers in it.
#[test]
fn the_questions_of_github() {
    let hub = project("git@github.com:o/r.git", Forge::GitHub);
    let comments = "repos/o/r/issues/7/comments";
    assert_eq!(
        hub.comments_of(7, 2),
        format!("{comments}?per_page=100&page=2")
    );
    assert_eq!(hub.new_comment(7), comments);
    assert_eq!(hub.comment(7, 12), "repos/o/r/issues/comments/12");
    assert_eq!(hub.url(comments::GRAPHQL), "https://api.github.com/graphql");
    let own = project("https://git.example.com/o/r", Forge::GitHub);
    assert_eq!(
        own.url(comments::GRAPHQL),
        "https://git.example.com/api/graphql"
    );
    assert_eq!(own.url("user"), "https://git.example.com/api/v3/user");
}

// REQ-FORGE-002, REQ-PRIV-001: GitLab lists the newest first unless it is asked for the oldest.
#[test]
fn the_questions_of_gitlab() {
    let lab = project("git@gitlab.com:g/p.git", Forge::GitLab);
    let notes = "projects/g%2Fp/merge_requests/7/notes";
    assert_eq!(
        lab.comments_of(7, 2),
        format!("{notes}?per_page=100&page=2&sort=asc&order_by=created_at")
    );
    assert_eq!(lab.new_comment(7), notes);
    assert_eq!(lab.comment(7, 12), format!("{notes}/12"));
}

// REQ-FORGE-001, REQ-FORGE-002
#[test]
fn what_is_sent_is_json() {
    let body = "a \"b\"\n\\ <!-- é -->";
    let sent = sent(body);
    let back = parse(sent.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
    assert_eq!(back.get("body").and_then(Json::as_str), Some(body));
    assert!(parse(comments::VIEWER.as_bytes(), Limits::TRANSCRIPT_LINE).is_ok());
}

// REQ-FORGE-001, REQ-FORGE-002
#[test]
fn the_number_of_a_request() {
    let most = ((1_u64 << 53) - 1).to_string();
    for (given, number) in [
        ("1", Some(1)),
        ("0042", Some(42)),
        (most.as_str(), Some((1 << 53) - 1)),
        ("0", None),
        ("", None),
        ("+1", None),
        ("-1", None),
        (" 1", None),
        ("1 ", None),
        ("9007199254740992", None),
        ("99999999999999999999999", None),
        ("main..dev", None),
    ] {
        assert_eq!(request_number(given), number, "{given:?}");
    }
}

/// The environment of a pipeline: its server, the project of the request and what has the number.
fn pipeline<'a>(server: &'a str, project: &'a str, number: &'a str) -> Pipeline<'a> {
    Pipeline {
        server: Some(server),
        project: Some(project),
        number: Some(number),
    }
}

// REQ-FORGE-001, DECISIONS D81 point 3
#[test]
fn the_number_of_a_pipeline_of_github() {
    let hub = project("git@github.com:o/r.git", Forge::GitHub);
    let of = |server, project, number| hub.number_in(&pipeline(server, project, number));
    let (server, merge) = ("https://github.com", "refs/pull/12/merge");
    assert_eq!(of(server, "o/r", merge), Ok(12));
    assert_eq!(of(server, "o/r", "refs/pull/12/head"), Ok(12));
    // Neither the host nor the project has a case.
    assert_eq!(of("https://GitHub.com/", "O/R", merge), Ok(12));
    for name in [
        "refs/pull/12",
        "refs/pull//merge",
        "refs/pull/0/merge",
        "refs/heads/pull/12/merge",
        "refs/heads/main",
        "",
    ] {
        assert_eq!(of(server, "o/r", name), Err(NoNumber::None), "{name:?}");
    }
    for (server, project) in [
        (server, "x/r"),
        (server, "o/r2"),
        (server, "o"),
        (server, ""),
        ("https://git.example.com", "o/r"),
        ("github.com", "o/r"),
        ("", "o/r"),
    ] {
        let number = of(server, project, merge);
        assert_eq!(
            number,
            Err(NoNumber::OfAnotherProject),
            "{server} {project}"
        );
    }
    // What is not said is not taken for the same.
    for missing in [
        Pipeline {
            server: None,
            ..pipeline(server, "o/r", merge)
        },
        Pipeline {
            project: None,
            ..pipeline(server, "o/r", merge)
        },
    ] {
        assert_eq!(hub.number_in(&missing), Err(NoNumber::OfAnotherProject));
    }
    let nothing = Pipeline {
        number: None,
        ..pipeline(server, "o/r", merge)
    };
    assert_eq!(hub.number_in(&nothing), Err(NoNumber::None));
}

// REQ-FORGE-002, DECISIONS D81 point 3
#[test]
fn the_number_of_a_pipeline_of_gitlab() {
    let lab = project("https://gitlab.example.com/g/s/p.git", Forge::GitLab);
    let of = |server, project, number| lab.number_in(&pipeline(server, project, number));
    assert_eq!(of("gitlab.example.com", "g/s/p", "12"), Ok(12));
    assert_eq!(of("GitLab.example.com", "G/s/P", "12"), Ok(12));
    for number in ["", "0", "+1", "x", "refs/pull/12/merge"] {
        let number = of("gitlab.example.com", "g/s/p", number);
        assert_eq!(number, Err(NoNumber::None));
    }
    for (server, project) in [
        ("gitlab.example.com", "fork/p"),
        ("gitlab.example.com", "s/p"),
        ("gitlab.com", "g/s/p"),
        ("", "g/s/p"),
    ] {
        let number = of(server, project, "12");
        assert_eq!(
            number,
            Err(NoNumber::OfAnotherProject),
            "{server} {project}"
        );
    }
    // Something else can answer on another port.
    let other = project("https://gitlab.example.com:8443/g/p", Forge::GitLab);
    let number = other.number_in(&pipeline("gitlab.example.com", "g/p", "12"));
    assert_eq!(number, Err(NoNumber::OfAnotherProject));
}

// REQ-FORGE-001, REQ-FORGE-002
#[test]
fn whose_the_token_is() {
    assert_eq!(read_account(br#"{"id":7,"login":"x"}"#), Ok(7));
    let viewer = br#"{"data":{"viewer":{"databaseId":9}}}"#;
    assert_eq!(read_viewer(viewer), Ok(9));
    for refused in [
        &b""[..],
        b"null",
        b"[]",
        br#"{"message":"Resource not accessible by integration"}"#,
        br#"{"id":"7"}"#,
        br#"{"id":0}"#,
        br#"{"id":-7}"#,
        br#"{"data":{"viewer":null},"errors":[{}]}"#,
        br#"{"data":null}"#,
        b"\xff\xfe",
    ] {
        assert!(read_account(refused).is_err());
        assert!(read_viewer(refused).is_err());
    }
}

// REQ-FORGE-001, REQ-FORGE-002: a note that GitLab wrote says so. One that does not say it is not guessed about.
#[test]
fn a_page_of_comments() {
    let one = |author, is_system, body: &str| Comment {
        id: 3,
        author,
        is_system,
        body: body.to_string(),
    };
    let hub = |text: &str| read_comments(Forge::GitHub, text.as_bytes());
    let lab = |text: &str| read_comments(Forge::GitLab, text.as_bytes());
    let read = hub(r#"[{"id":3,"user":{"id":7},"body":"a\r\nb"},{"id":3,"user":null}]"#);
    assert_eq!(
        read.unwrap(),
        [one(Some(7), false, "a\r\nb"), one(None, false, "")]
    );
    let read = lab(
        r#"[{"id":3,"author":{"id":7},"system":true,"body":"x"},{"id":3,"system":false,"body":null}]"#,
    );
    assert_eq!(
        read.unwrap(),
        [one(Some(7), true, "x"), one(None, false, "")]
    );
    assert_eq!(hub("[]"), Ok(vec![]));
    for odd in [
        "",
        "{}",
        r#"{"message":"404 Not found"}"#,
        r#"[{"user":{"id":7},"body":"x"}]"#,
        r#"[{"id":3,"user":{},"body":"x","author":{}}]"#,
        r#"[{"id":3,"user":{"id":7},"author":{"id":7},"body":1,"system":false}]"#,
        "[1]",
    ] {
        assert!(hub(odd).is_err(), "{odd}");
        assert!(lab(odd).is_err(), "{odd}");
    }
    assert!(lab(r#"[{"id":3,"author":{"id":7},"body":"x"}]"#).is_err());
    assert_eq!(read_comment(br#"{"id":3}"#), Ok(3));
    assert!(read_comment(br#"[{"id":3}]"#).is_err());
}

// REQ-FORGE-001, REQ-FORGE-002: the message is the forge's, so two clones with one ledger read the same of it.
#[test]
fn a_page_of_commits_with_what_they_name() {
    let id = "a".repeat(40);
    let message = r#"x\n\nAgent-Session: codex:one\n"#;
    let hub = format!(r#"[{{"sha":"{id}","commit":{{"message":"{message}"}}}}]"#);
    let lab = format!(r#"[{{"id":"{id}","message":"{message}"}}]"#);
    let hub = read_listed(Forge::GitHub, hub.as_bytes(), 40).unwrap();
    assert_eq!(hub[0].id.as_str(), id);
    assert_eq!(hub[0].said.sessions, [key("codex:one")]);
    assert_eq!(read_listed(Forge::GitLab, lab.as_bytes(), 40).unwrap(), hub);
    for odd in [
        lab.replace(&id, "main"),
        lab.replace(&id, &"a".repeat(64)),
        format!(r#"[{{"id":"{id}"}}]"#),
        r#"[{"message":"x"}]"#.to_string(),
        "{}".to_string(),
    ] {
        assert!(
            read_listed(Forge::GitLab, odd.as_bytes(), 40).is_err(),
            "{odd}"
        );
    }
    let long = format!(r#"[{{"id":"{}","message":""}}]"#, "a".repeat(64));
    assert!(read_listed(Forge::GitLab, long.as_bytes(), 64).is_ok());
    assert_eq!(read_commit_count(br#"{"commits":251}"#), Ok(251));
    assert!(read_commit_count(br#"{"commits":[]}"#).is_err());
}

fn at(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

fn link(commit: char, session: &str) -> Record {
    let evidence = vec![Evidence::ToolCommit];
    let (kind, at) = (LinkKind::Agent, at(5));
    let link = Link::new(id(commit), key(session), kind, evidence, None, vec![], at);
    Record::new(Body::Link(link.unwrap())).unwrap()
}

fn void(commit: char, session: &str) -> Record {
    Record::new(Body::Void(Void::new(id(commit), key(session), at(6)))).unwrap()
}

fn entry(session: &str) -> Record {
    let session = key(session);
    let digest = hex_digest(session.as_str().as_bytes());
    let counts = StatsParts {
        prompts: 0,
        responses: 0,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let body = SessionBody::new(SessionParts {
        parent: None,
        provider: Provider::new(session.provider(), None, None, None, None).unwrap(),
        session,
        started: None,
        ended: at(1),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(1, "generic-jsonl", &digest).unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    let snapshot = SnapshotId::new(&digest).unwrap();
    Record::new(Body::Session(
        SessionEntry::new(snapshot, body.unwrap()).unwrap(),
    ))
    .unwrap()
}

// REQ-FORGE-001, REQ-FORGE-002: the number is that of the links and withdrawals of the commits, and of the entries and
// tombstones of the sessions that these and the messages name. It grows with every record of them, also with a withdrawal.
#[test]
fn what_the_second_line_counts() {
    let commits = [
        listed('a', "x\n\nAgent-Session: codex:named"),
        listed('b', ""),
    ];
    let mut ledger = Ledger::new();
    let count = |ledger: &Ledger| Stamp::new(ledger, &commits, &NONE).records();
    assert_eq!(count(&ledger), 0);
    let tombstone = Tombstone::new(key("codex:one"), None, at(9));
    let steps = [
        (link('a', "codex:one"), 1),
        (entry("codex:one"), 2),
        // The withdrawal hides the session, and what is there of it still counts.
        (void('a', "codex:one"), 3),
        (entry("codex:named"), 4),
        (link('b', "codex:two"), 5),
        // Of another commit, and of a session that no commit names.
        (link('c', "codex:three"), 5),
        (entry("codex:three"), 5),
    ];
    for (record, expected) in steps {
        assert!(ledger.insert(record));
        assert_eq!(count(&ledger), expected);
    }
    assert!(ledger.insert(Record::new(Body::Tombstone(tombstone)).unwrap()));
    assert_eq!(count(&ledger), 6);
    // A commit that comes twice counts once.
    let twice = [commits.as_slice(), &commits].concat();
    assert_eq!(Stamp::new(&ledger, &twice, &NONE).records(), count(&ledger));
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D81 point 2: no other clone can have the records of a session that is held back.
#[test]
fn records_of_a_held_session_do_not_count() {
    let commits = [
        listed('a', "x\n\nAgent-Session: codex:named"),
        listed('b', ""),
    ];
    let mut ledger = Ledger::new();
    for record in [
        link('a', "codex:one"),
        link('b', "codex:two"),
        void('b', "codex:two"),
        link('b', "codex:one"),
        entry("codex:one"),
        entry("codex:two"),
        entry("codex:named"),
        Record::new(Body::Tombstone(Tombstone::new(
            key("codex:two"),
            None,
            at(9),
        )))
        .unwrap(),
    ] {
        assert!(ledger.insert(record));
    }
    let count = |held: &[&str]| {
        let held = held.iter().map(|one| key(one).id().clone()).collect();
        Stamp::new(&ledger, &commits, &held).records()
    };
    assert_eq!(count(&[]), 8);
    assert_eq!(count(&["codex:one"]), 5);
    assert_eq!(count(&["codex:two"]), 4);
    assert_eq!(count(&["codex:named"]), 7);
    assert_eq!(count(&["codex:one", "codex:two", "codex:named"]), 0);
    assert_eq!(count(&["codex:other"]), 8);
}

// REQ-FORGE-001, REQ-FORGE-002: the digits are those of the IDs in the order of the forge, a line for each.
#[test]
fn the_second_line() {
    let commits = [listed('b', ""), listed('a', "")];
    let lines = format!("{}\n{}\n", "b".repeat(40), "a".repeat(40));
    let digest = &hex_digest(lines.as_bytes())[..16];
    let stamp = Stamp::new(&Ledger::new(), &commits, &NONE);
    let line = format!("<!-- format=1 commits={digest} records=0 -->");
    assert_eq!(stamp.line(), line);
    let mark = Mark::read(&format!("{FIRST_LINE}\r\n{line}\r\nx"));
    assert_eq!((mark.format, mark.stamp), (Some(FORMAT), Some(stamp)));
}

// REQ-FORGE-001, REQ-FORGE-002: a comment of a newer format is left whatever else it says; what cannot be read is replaced.
#[test]
fn a_second_line_that_is_different() {
    let commits = [listed('a', "")];
    let mut ledger = Ledger::new();
    let none = Stamp::new(&ledger, &commits, &NONE);
    ledger.insert(link('a', "codex:one"));
    let own = Stamp::new(&ledger, &commits, &NONE);
    ledger.insert(link('a', "codex:two"));
    let more = Stamp::new(&ledger, &commits, &NONE);
    let of_another = Stamp::new(&ledger, &[listed('a', ""), listed('b', "")], &NONE);
    let line = more.line();
    for (line, is_newer) in [
        (none.line(), false),
        (own.line(), false),
        (line.clone(), true),
        (of_another.line(), false),
        ("<!-- format=2 -->".to_string(), true),
        ("<!-- format=2 anything at all -->".to_string(), true),
        ("<!-- format=0 commits=x records=9 -->".to_string(), false),
        (line.replace("format=1", "format=+2"), false),
        (line.replace("records=2", "records=+2"), false),
        (line.replace("records=2", "records="), false),
        (line.replace(" -->", " x -->"), false),
        (line.replace("commits=", "commits=A"), false),
        ("words".to_string(), false),
        (String::new(), false),
    ] {
        let mark = Mark::read(&format!("{FIRST_LINE}\n{line}\nx"));
        assert_eq!(mark.is_newer_than(&own), is_newer, "{line}");
    }
    assert_eq!(Mark::read(FIRST_LINE), Mark::default());
    // A number that no counter has.
    let line = more.line().replace("records=2", &"9".repeat(30));
    assert_eq!(Mark::read(&format!("{FIRST_LINE}\n{line}")).stamp, None);
}

// REQ-FORGE-001, REQ-FORGE-002: GitLab takes line feeds at the end away, and a forge can store other line ends.
#[test]
fn what_a_forge_does_to_a_text_changes_nothing() {
    let body = format!("{FIRST_LINE}\na\n\nb");
    for there in [
        body.replace('\n', "\r\n"),
        format!("{body}\n\n"),
        body.replace("a\n", "a  \t\n"),
    ] {
        assert!(is_equal(&there, &body));
        assert!(is_marked(&there));
    }
    assert!(!is_equal(&body, &body.replace('a', " a")));
    assert!(!is_equal(&body, &body.replace("\n\n", "\n")));
    for other in [
        "",
        "x",
        " <!-- gitregister:comment -->",
        "x\n<!-- gitregister:comment -->",
    ] {
        assert!(!is_marked(other), "{other:?}");
    }
}

fn made() -> Made {
    let stamp = Stamp::new(&Ledger::new(), &[listed('a', "")], &NONE);
    let body = format!("{FIRST_LINE}\n{}\nx", stamp.line());
    Made { body, stamp }
}

fn posted(id: u64, body: &str) -> Comment {
    Comment {
        id,
        author: Some(7),
        is_system: false,
        body: body.to_string(),
    }
}

/// A run that has read these comments and made its text.
fn after(comments: Vec<Comment>) -> Next {
    let Next::Read(reading) = begin(7, Bounds::OF_A_RUN) else {
        panic!("it begins with the comments");
    };
    let Next::Make(making) = reading.read(comments) else {
        panic!("that is the whole list");
    };
    making.made(made())
}

// REQ-FORGE-001, REQ-FORGE-002: a write counts only when its answer names the comment. A program can end well after a refusal
// and print no status.
#[test]
fn a_write_that_was_not_answered_ends_the_run() {
    let refused = r#"{"message":"Resource not accessible by integration"}"#;
    let sending = |next: Next| match next {
        Next::Send(sending) => sending,
        next => panic!("{next:?}"),
    };
    let create = sending(after(vec![]));
    assert_eq!(create.write(), Write::Create);
    let replace = sending(after(vec![posted(4, FIRST_LINE)]));
    assert_eq!(replace.write(), Write::Replace(4));
    let remove = sending(after(vec![posted(4, &made().body), posted(5, FIRST_LINE)]));
    assert_eq!(remove.write(), Write::Remove(5));
    for (sending, status, answer) in [
        (&create, 200, refused),
        (&create, 201, ""),
        (&create, 403, r#"{"id":1}"#),
        (&create, 404, refused),
        (&create, 302, r#"{"id":1}"#),
        (&replace, 200, refused),
        (&replace, 200, r#"{"id":5}"#),
        (&replace, 403, r#"{"id":4}"#),
        (&replace, 502, ""),
        (&remove, 200, refused),
        (&remove, 200, ""),
        (&remove, 403, ""),
        (&remove, 502, ""),
    ] {
        let answered = sending.clone().answered(status, answer.as_bytes());
        assert_eq!(answered, Err(NotDone), "{:?} {status}", sending.write());
    }
    assert!(create.answered(201, br#"{"id":1}"#).is_ok());
    // It is gone, so the comments are listed again.
    let again = replace.clone().answered(404, b"").unwrap();
    assert!(matches!(again, Next::Read(_)));
    assert!(matches!(
        replace.answered(200, br#"{"id":4}"#),
        Ok(Next::End(_))
    ));
    for (status, deleted, missing) in [(204, 1, 0), (404, 0, 1)] {
        let Ok(Next::End(end)) = remove.clone().answered(status, b"") else {
            panic!("it was the last write");
        };
        assert_eq!(end.action, Action::Unchanged);
        assert_eq!((end.deleted, end.not_there), (deleted, missing));
    }
}

// REQ-FORGE-001, REQ-FORGE-002: what `--dry-run` says.
#[test]
fn how_a_run_would_end() {
    let outlook = |comments| match after(comments) {
        Next::Send(sending) => sending.outlook(),
        next => panic!("{next:?}"),
    };
    let end = outlook(vec![]);
    assert_eq!(
        (end.action, end.deleted, end.found),
        (Action::Created, 0, None)
    );
    let end = outlook(vec![
        posted(9, FIRST_LINE),
        posted(4, "x"),
        posted(6, FIRST_LINE),
    ]);
    let found = end.found.unwrap();
    assert_eq!(
        (end.action, end.deleted, found.id),
        (Action::Replaced, 1, 6)
    );
    let end = outlook(vec![
        posted(6, &made().body),
        posted(7, FIRST_LINE),
        posted(8, FIRST_LINE),
    ]);
    assert_eq!((end.action, end.deleted), (Action::Unchanged, 2));
}

/// Answers every write of a run with "no such comment", and lists what `listed` gives for each listing.
fn with_no_such_comment(listed: impl Fn(usize) -> Vec<Comment>) -> Next {
    let mut next = begin(7, Bounds::OF_A_RUN);
    let mut listings = 0;
    loop {
        next = match next {
            Next::Read(reading) => {
                listings += 1;
                reading.read(listed(listings))
            }
            Next::Make(making) => making.made(made()),
            Next::Send(sending) => sending.answered(404, b"").unwrap(),
            end => return end,
        };
    }
}

// REQ-FORGE-001, REQ-FORGE-002: a token without the right to change a comment can get the answer of one that is gone. It is
// told from a comment that somebody else takes away by what the forge still lists.
#[test]
fn a_comment_that_is_listed_and_cannot_be_changed() {
    let next = with_no_such_comment(|_| vec![posted(4, FIRST_LINE)]);
    assert_eq!(next, Next::Stop(Stop::StillListed));
    // Each time another one.
    let next = with_no_such_comment(|listing| vec![posted(listing as u64, FIRST_LINE)]);
    assert_eq!(next, Next::Stop(Stop::TooOften));
    assert_ne!(Stop::StillListed, Stop::TooOften);
}

// REQ-FORGE-001, REQ-FORGE-002: whether the forge lists the comment that the run created.
#[test]
fn a_created_comment_that_is_not_listed() {
    for (after, is_listed) in [(vec![], false), (vec![posted(9, &made().body)], true)] {
        let Next::Send(create) = after_none() else {
            panic!("there is none");
        };
        let Ok(Next::Read(again)) = create.answered(201, br#"{"id":9}"#) else {
            panic!("it lists once more");
        };
        let Next::Make(making) = again.read(after) else {
            panic!("that is the whole list");
        };
        let Next::End(end) = making.made(made()) else {
            panic!("there is nothing to send");
        };
        assert_eq!((end.action, end.is_listed), (Action::Created, is_listed));
    }
    let Next::End(end) = after(vec![posted(4, &made().body)]) else {
        panic!("there is nothing to send");
    };
    assert_eq!((end.action, end.is_listed), (Action::Unchanged, true));
}

fn after_none() -> Next {
    after(vec![])
}

// REQ-FORGE-001, REQ-NFR-008: a list with more pages than are read stops the run before any write.
#[test]
fn a_list_that_does_not_end() {
    let mut next = begin(7, Bounds::OF_A_RUN);
    let full: Vec<Comment> = (1..=100).map(|id| posted(id, "x")).collect();
    let mut pages = 0;
    while let Next::Read(reading) = next {
        pages += 1;
        assert_eq!(reading.page(), pages);
        next = reading.read(full.clone());
    }
    assert_eq!((pages, next), (100, Next::Stop(Stop::TooLong)));
}

// REQ-FORGE-001, REQ-FORGE-002: a comment on the second page is found when one of the first is deleted between the readings.
#[test]
fn the_pages_are_read_back() {
    let Next::Read(first) = begin(7, Bounds::OF_A_RUN) else {
        panic!("it begins with the comments");
    };
    let mut there: Vec<Comment> = (1..=100).map(|id| posted(id, "x")).collect();
    there.push(posted(101, &made().body));
    let Next::Read(second) = first.read(there[..100].to_vec()) else {
        panic!("there is a second page");
    };
    // Now one goes away, and the second page is empty.
    there.remove(0);
    let Next::Read(last) = second.read(vec![]) else {
        panic!("it reads back");
    };
    assert_eq!(last.page(), 2);
    let Next::Read(back) = last.read(vec![]) else {
        panic!("it reads back");
    };
    assert_eq!(back.page(), 1);
    let Next::Make(making) = back.read(there) else {
        panic!("it has read all");
    };
    let Next::End(end) = making.made(made()) else {
        panic!("there is nothing to send");
    };
    assert_eq!(end.found.unwrap().id, 101);
}
