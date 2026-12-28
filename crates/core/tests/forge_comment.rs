//! What a forge is asked about the comments of a request, what its answers say, and what the hidden lines of gitregister's own
//! comment say (ARCHITECTURE section 5.11).

use std::collections::BTreeSet;

use register_core::forge::comments::{
    self, Comment, Listed, NoNumber, Pipeline, read_account, read_comment, read_comments,
    read_commit_count, read_listed, read_viewer, request_number, sent,
};
use register_core::forge::held::{Holding, RemoteCopy};
use register_core::forge::keeping::{
    Action, Bounds, End, Made, Next, NotDone, Page, Stop, Write, begin,
};
use register_core::forge::mark::{FIRST_LINE, FORMAT, Mark, Stamp, is_equal, is_marked};
use register_core::forge::shown::{Named, Shown, ShownCapture, ShownLink, shown_in};
use register_core::forge::way::{InAll, Way};
use register_core::forge::{Project, Servers, Setting, server_of_gitlab};
use register_core::ids::{CommitId, SessionKey, SnapshotId, Time};
use register_core::json::{Json, Limits, parse};
use register_core::ledger::{Content, Leaf, Ledger};
use register_core::message;
use register_core::record::{
    Body, Evidence, Forge, Link, LinkKind, Provider, Record, Scope, SessionBody, SessionEntry,
    SessionParts, Stats, StatsParts, Tombstone, TranscriptInfo, Void,
};
use register_kernel::names::LEDGER_FORMAT;
use register_kernel::sha256::hex_digest;

mod support;

/// What a text is made from when no session is held back.
fn stamp(ledger: &Ledger, commits: &[Listed]) -> Stamp {
    let holding = Holding {
        sessions: &BTreeSet::new(),
        remotes: &[],
    };
    Stamp::new(ledger, commits, &holding)
}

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

// REQ-FORGE-002, DECISIONS D81 point 3: two servers on one host. An address of ssh has no port of the web, so there the host says
// which it is.
#[test]
fn the_port_of_a_pipeline_of_gitlab_counts() {
    let host = "gitlab.example.com";
    let usual = "https://gitlab.example.com/g/p";
    let other = "https://gitlab.example.com:8443/g/p";
    let (ssh, scp) = (
        "ssh://git@gitlab.example.com:2222/g/p",
        "git@gitlab.example.com:g/p",
    );
    for (port, here, elsewhere) in [
        (Some("443"), &[usual, ssh, scp][..], &[other][..]),
        (Some("80"), &[usual, ssh, scp], &[other]),
        (Some("8443"), &[other, ssh, scp], &[usual]),
        (Some("8080"), &[ssh, scp], &[usual, other]),
        // None is given, so the host alone says it, and that is the one with the usual port.
        (None, &[usual, ssh, scp], &[other]),
        (Some(""), &[usual, ssh, scp], &[other]),
        (Some("x"), &[usual, ssh, scp], &[other]),
        (Some("0"), &[usual, ssh, scp], &[other]),
    ] {
        let server = server_of_gitlab(Some(host), port).unwrap();
        for (urls, expected) in [(here, Ok(12)), (elsewhere, Err(NoNumber::OfAnotherProject))] {
            for url in urls {
                let project = project(url, Forge::GitLab);
                let number = project.number_in(&pipeline(&server, "g/p", "12"));
                assert_eq!(number, expected, "{port:?} {url}");
                // The same server is known without a setting, and the other is not.
                let servers = Servers::new(None, Some(&server));
                let known = Project::find(url, None, &servers);
                assert_eq!(known.is_ok(), expected.is_ok(), "{port:?} {url}");
                // It is asked at the port of the pipeline, whose number is that of its request.
                if let Ok(known) = known {
                    assert_eq!(known.host(), server, "{port:?} {url}");
                    let number = known.number_in(&pipeline(&server, "g/p", "12"));
                    assert_eq!(number, Ok(12), "{port:?} {url}");
                }
            }
        }
    }
    assert_eq!(server_of_gitlab(None, Some("8443")), None);
    assert_eq!(server_of_gitlab(Some("a/b"), Some("8443")), None);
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
    entry_of(session, session, 1)
}

/// An entry whose snapshot is known by a name.
fn entry_of(session: &str, snapshot: &str, ended: u64) -> Record {
    let session = key(session);
    let digest = hex_digest(snapshot.as_bytes());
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
        ended: at(ended),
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
    let count = |ledger: &Ledger| stamp(ledger, &commits).records();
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
    assert_eq!(stamp(&ledger, &twice).records(), count(&ledger));
}

fn tombstone(session: &str) -> Record {
    Record::new(Body::Tombstone(Tombstone::new(key(session), None, at(9)))).unwrap()
}

fn ledger_of(records: &[Record]) -> Ledger {
    let mut ledger = Ledger::new();
    for record in records {
        assert!(ledger.insert(record.clone()));
    }
    ledger
}

fn copy(ledger: Ledger, is_shared_with: bool) -> RemoteCopy {
    RemoteCopy {
        ledger,
        is_shared_with,
    }
}

/// How many of the records count for these commits when the sessions are held back and the remote has `there`.
fn counted(commits: &[Listed], held: &[&str], here: &[Record], there: &[Record]) -> u64 {
    counted_with(commits, held, here, there, true)
}

/// The same for a remote that this clone shares with or not. It shares with another one, which has nothing.
fn counted_with(
    commits: &[Listed],
    held: &[&str],
    here: &[Record],
    there: &[Record],
    is_shared_with: bool,
) -> u64 {
    let sessions = held.iter().map(|one| key(one).id().clone()).collect();
    let remotes = [
        copy(ledger_of(there), is_shared_with),
        copy(Ledger::new(), true),
    ];
    let holding = Holding {
        sessions: &sessions,
        remotes: &remotes,
    };
    Stamp::new(&ledger_of(here), commits, &holding).records()
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 3: of a session that is held back those records count that another clone can
// have. A remote has them, or it is a withdrawal or a tombstone, which go to a remote that knows what they are about.
#[test]
fn what_counts_of_a_held_session() {
    let commits = [listed('a', ""), listed('b', "")];
    let one = "codex:one";
    let (link_here, void_here) = (link('a', one), void('a', one));
    let here = [
        link_here.clone(),
        void_here.clone(),
        entry(one),
        tombstone(one),
        link('b', "codex:two"),
    ];
    let held = |there: &[Record]| counted(&commits, &[one], &here, there);
    assert_eq!(counted(&commits, &[], &here, &[]), 5);
    // Nothing but the link of the other.
    assert_eq!(held(&[]), 1);
    assert_eq!(held(&[link('b', "codex:two")]), 1);
    // The remote has the link, so the withdrawal goes there, and the tombstone too. The entry does not.
    assert_eq!(held(std::slice::from_ref(&link_here)), 4);
    assert_eq!(held(&[link_here.clone(), void_here, entry(one)]), 5);
    // It has a link of the session with the other commit: that is no link for the withdrawal, and nothing else names the
    // session here.
    assert_eq!(held(&[link('b', one)]), 1);
    // Another link of the same commit and session: the withdrawal is about it as well.
    let other = Link::new(
        id('a'),
        key(one),
        LinkKind::Manual,
        vec![],
        None,
        vec![],
        at(7),
    );
    let other = Record::new(Body::Link(other.unwrap())).unwrap();
    assert_eq!(held(&[other]), 3);
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 3: the entry is at the remote for the sake of an older commit, and the link
// to the commit of this request is only here. No other clone counts the entry for this request, so this one does not.
#[test]
fn an_entry_that_is_shared_for_another_commit_does_not_count() {
    let commits = [listed('a', "")];
    let one = "codex:one";
    let there = [link('c', one), entry(one), tombstone(one)];
    let here = [there.as_slice(), &[link('a', one), link('a', "codex:two")]].concat();
    assert_eq!(counted(&commits, &[one], &here, &there), 1);
    // A clone without the link has nothing that names the session.
    let other = [there.as_slice(), &[link('a', "codex:two")]].concat();
    assert_eq!(counted(&commits, &[], &other, &there), 1);
}

/// Every record that the ledgers of the next property can have: of two sessions, for two commits of the request and an older
/// one.
fn all_records() -> Vec<(&'static str, Record)> {
    let mut all = Vec::new();
    for name in ["codex:one", "codex:two"] {
        let manual = LinkKind::Manual;
        let other = Link::new(id('a'), key(name), manual, vec![], None, vec![], at(7));
        all.extend([
            (name, link('a', name)),
            (name, Record::new(Body::Link(other.unwrap())).unwrap()),
            (name, link('b', name)),
            (name, link('c', name)),
            (name, void('a', name)),
            (name, void('c', name)),
            (name, entry(name)),
            (name, tombstone(name)),
        ]);
    }
    all
}

/// Whether a remote that is shared with gets a record of a session that is held back: a withdrawal goes where a link of the same commit and session
/// is, and a tombstone where any record of the session is (ARCHITECTURE section 5.5).
fn goes_all_the_same(name: &str, record: &Record, there: &[(&str, Record)]) -> bool {
    let mut there = there.iter();
    match record.body() {
        Body::Void(void) => there.any(|(_, one)| match one.body() {
            Body::Link(link) => (link.commit(), link.session()) == (void.commit(), void.session()),
            _ => false,
        }),
        Body::Tombstone(_) => there.any(|(of, _)| *of == name),
        Body::Link(_) | Body::Session(_) => false,
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 3: a clone that holds sessions back counts what a clone counts that has the
// same ledger without the records of these sessions that no remote has or gets, and that holds nothing back. So the number says
// nothing of how the count is made, and a comment never stands in the way of a clone that has more to say.
// model: Comment.TheLastRunWins
#[test]
fn a_clone_that_holds_back_counts_as_another_does() {
    let all = all_records();
    let some = |bits: usize| {
        let records = all.iter().enumerate();
        let records = records.filter(move |(at, _)| bits >> at & 1 == 1);
        records.map(|(_, one)| one.clone()).collect::<Vec<_>>()
    };
    let bare = |records: &[(&str, Record)]| -> Vec<Record> {
        records.iter().map(|(_, one)| one.clone()).collect()
    };
    let of_held: [&[&str]; 3] = [&["codex:one"], &["codex:two"], &["codex:one", "codex:two"]];
    let messages = ["x", "x\n\nAgent-Session: codex:one"];
    let generate = |rng: &mut support::Rng, _: usize| {
        let here = rng.below(1 << 16);
        let there = here & rng.below(1 << 16);
        let is_shared_with = rng.below(3) > 0;
        (
            here,
            there,
            is_shared_with,
            *rng.pick(&of_held),
            *rng.pick(&messages),
        )
    };
    support::check(
        4_000,
        1,
        generate,
        |(here, there, is_shared_with, held, message)| {
            let (here, there) = (some(*here), some(*there));
            let commits = [listed('a', message), listed('b', "")];
            let mut other = here.clone();
            other.retain(|one| {
                let (name, record) = one;
                let goes = || *is_shared_with && goes_all_the_same(name, record, &there);
                !held.contains(name) || there.contains(one) || goes()
            });
            let (here, other, there) = (bare(&here), bare(&other), bare(&there));
            let own = counted_with(&commits, held, &here, &there, *is_shared_with);
            own == counted(&commits, &[], &other, &there)
        },
    );
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 3
#[test]
fn an_entry_counts_when_the_link_is_shared_or_a_message_names_it() {
    let one = "codex:one";
    let both = [link('c', one), entry(one), tombstone(one)];
    let here = [both.as_slice(), &[link('a', one)]].concat();
    let count = |message, there: &[Record]| counted(&[listed('a', message)], &[one], &here, there);
    assert_eq!(count("", &here), 3);
    assert_eq!(count("x\n\nAgent-Session: codex:one", &both), 2);
    assert_eq!(count("x\n\nAgent-Session: codex:one", &[]), 0);
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 3: a record of a newer format is not sent by this version, so it counts when
// a remote has it, whatever is held back.
#[test]
fn a_record_of_a_newer_format_counts_when_a_remote_has_it() {
    let commit = "a".repeat(40);
    let bytes = format!(r#"{{"commit":"{commit}","new":1,"t":"link","v":2}}"#);
    let path = format!("links/aa/{commit}/{}", hex_digest(bytes.as_bytes()));
    let files = [("format", LEDGER_FORMAT), (&path, bytes.as_bytes())];
    let newer = Ledger::read(files.map(|(path, bytes)| Leaf {
        path,
        mode: 0o100644,
        content: Content::Bytes(bytes),
    }));
    let newer = newer.unwrap();
    assert_eq!(newer.records_under("").count(), 1);
    let sessions = BTreeSet::new();
    let commits = [listed('a', "")];
    for (remotes, expected) in [
        (vec![], 0),
        (vec![copy(Ledger::new(), true)], 0),
        (
            vec![copy(Ledger::new(), true), copy(newer.clone(), false)],
            1,
        ),
    ] {
        let holding = Holding {
            sessions: &sessions,
            remotes: &remotes,
        };
        let stamp = Stamp::new(&newer, &commits, &holding);
        assert_eq!(stamp.records(), expected);
    }
}

/// What a clone holds back and no remote has: the links by commit and time, and the snapshots of the entries.
fn alone(held: &[&str], here: &[Record], there: &[Record]) -> (Vec<(String, u64)>, Vec<String>) {
    let sessions = held.iter().map(|one| key(one).id().clone()).collect();
    let (ledger, remotes) = (ledger_of(here), [copy(ledger_of(there), false)]);
    let holding = Holding {
        sessions: &sessions,
        remotes: &remotes,
    };
    let alone = holding.alone(&ledger);
    let links = alone.links.iter();
    let links = links.map(|link| (link.commit().as_str()[..1].to_string(), link.at().seconds()));
    let mut links = Vec::from_iter(links);
    links.sort();
    let entries = alone.entries.iter();
    (
        links,
        entries
            .map(|entry| entry.snapshot().as_str().to_string())
            .collect(),
    )
}

// REQ-FORGE-001, REQ-PRIV-001, DECISIONS D91 point 5: only what this clone has and no remote has is a sign of this clone.
#[test]
fn which_links_only_this_clone_has() {
    let one = "codex:one";
    let with = |commit, evidence: Vec<Evidence>, seconds| {
        let kind = LinkKind::Agent;
        let link = Link::new(
            id(commit),
            key(one),
            kind,
            evidence,
            None,
            vec![],
            at(seconds),
        );
        Record::new(Body::Link(link.unwrap())).unwrap()
    };
    let here = [
        link('a', one),
        link('b', one),
        link('c', one),
        link('a', "codex:two"),
        with('a', vec![Evidence::ToolCommit], 8),
    ];
    let of = |held: &[&str], there: &[Record]| alone(held, &here, there).0;
    let time = |seconds| at(seconds).seconds();
    assert_eq!(of(&[], &[]), []);
    // Of every commit, whether the request has it or not (DECISIONS D95 point 1).
    let all = [("a", 5), ("a", 8), ("b", 5), ("c", 5)];
    let all = all.map(|(commit, one)| (commit.to_string(), time(one)));
    assert_eq!(of(&[one], &[]), all);
    assert_eq!(of(&[one], &here), []);
    assert_eq!(of(&[one], &[link('a', one)]), all[1..]);
    // The remote has a link that looks the same in the comment, from other evidence.
    let there = [with('a', vec![Evidence::Files(3), Evidence::ToolCommit], 8)];
    let rest = [all[0].clone(), all[2].clone(), all[3].clone()];
    assert_eq!(of(&[one], &there), rest);
}

// REQ-FORGE-001, REQ-PRIV-001, DECISIONS D95 point 2: a capture is known by its snapshot, whatever else its entry says, and is
// this clone's own when no remote has it for that session.
#[test]
fn which_captures_only_this_clone_has() {
    let (one, two) = ("codex:one", "codex:two");
    let here = [
        entry_of(one, "first", 1),
        entry_of(one, "second", 2),
        entry_of(two, "third", 3),
    ];
    let of = |held: &[&str], there: &[Record]| {
        let mut found = alone(held, &here, there).1;
        found.sort();
        found
    };
    let digests = |names: &[&str]| {
        let mut digests = Vec::from_iter(names.iter().map(|name| hex_digest(name.as_bytes())));
        digests.sort();
        digests
    };
    assert_eq!(of(&[], &[]), [""; 0]);
    assert_eq!(of(&[one], &[]), digests(&["first", "second"]));
    assert_eq!(of(&[one, two], &here), [""; 0]);
    let there = [entry_of(one, "first", 9)];
    assert_eq!(of(&[one], &there), digests(&["second"]));
    let of_another = [entry_of(two, "first", 1)];
    assert_eq!(of(&[one], &of_another), digests(&["first", "second"]));
}

fn shown(commit: &str, session: &str, words: &str) -> ShownLink {
    ShownLink {
        commit: commit.to_string(),
        session: session.to_string(),
        words: words.to_string(),
    }
}

fn capture(session: &str, capture: &str) -> ShownCapture {
    ShownCapture {
        session: session.to_string(),
        capture: capture.to_string(),
    }
}

// REQ-FORGE-001, REQ-PRIV-001, REQ-NFR-008: which lines show a link or a capture, whatever stands in them.
#[test]
fn how_a_line_shows_a_link() {
    let text = "- `aaa`: `git register show aaa`
  - `codex`, `m`, session `111`, capture `c1`, agent link of T1, manual link of T2: `git register transcript 111`
  - `codex`, ``x, session `999`, capture `c9`, agent link of T9: `y` ``, session `222`, derived link of T3, purged; also recorded by a newer gitregister: update to see everything
  - session `333`
  - `codex`, session `444`, capture `c4`, named in the message, not recorded: `git register transcript 444`
- `bbb`: no session recorded
  - `codex`, session `111`, assisted link, never captured
  - `codex`, session `555`, some link of T4, agent linked, agent link T5, linkage, capture c5, capture `, capture ``, a capture `c5`
x
, session `666`, agent link of T6
  - , session `777, agent link of T7";
    let expected = Shown {
        links: BTreeSet::from([
            shown("aaa", "111", "agent link of T1"),
            shown("aaa", "111", "manual link of T2"),
            shown("aaa", "222", "derived link of T3"),
            shown("bbb", "111", "assisted link"),
        ]),
        captures: BTreeSet::from([capture("111", "c1"), capture("444", "c4")]),
    };
    assert_eq!(shown_in(text), expected);
    assert_eq!(shown_in(&text.replace('\n', "\r\n")), expected);
    for text in [
        "",
        "\n",
        "- `",
        "  - ",
        "  - , session `",
        "- ``\n  - , session ``",
    ] {
        assert_eq!(shown_in(text), Shown::default(), "{text:?}");
    }
}

// REQ-FORGE-001, REQ-FORGE-002: the digits are those of the IDs in the order of the forge, a line for each.
#[test]
fn the_second_line() {
    let commits = [listed('b', ""), listed('a', "")];
    let lines = format!("{}\n{}\n", "b".repeat(40), "a".repeat(40));
    let digest = &hex_digest(lines.as_bytes())[..16];
    let stamp = stamp(&Ledger::new(), &commits);
    // A text is taken as two bodies are compared: without carriage returns and what is blank at the end of a line.
    let of_text = &hex_digest(b"\nx\n y")[..16];
    let line = format!("<!-- format=1 commits={digest} records=0 text={of_text} -->");
    for text in ["\nx\n y", "\r\nx \r\n y\t\r\n\n"] {
        assert_eq!(stamp.line(text), line);
        let mark = Mark::read(&format!("{FIRST_LINE}\r\n{line} \r\n{text}"));
        let expected = (Some(FORMAT), Some(stamp.clone()));
        assert_eq!((mark.format, mark.stamp), expected);
    }
    // Somebody changed the text.
    for text in ["", "x\n y", "\nx\ny", "\nx\n y\nz"] {
        let mark = Mark::read(&format!("{FIRST_LINE}\n{line}\n{text}"));
        assert_eq!(mark.stamp, None, "{text:?}");
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 4: a comment of a newer format is left whatever else it says, and so is one
// for the same commits from as many records or from more; what cannot be read is replaced.
#[test]
fn a_second_line_that_is_different() {
    let commits = [listed('a', "")];
    let mut ledger = Ledger::new();
    let none = stamp(&ledger, &commits);
    ledger.insert(link('a', "codex:one"));
    let own = stamp(&ledger, &commits);
    ledger.insert(link('a', "codex:two"));
    let more = stamp(&ledger, &commits);
    let of_another = stamp(&ledger, &[listed('a', ""), listed('b', "")]);
    let line = more.line("x");
    for (line, is_left) in [
        (none.line("x"), false),
        (own.line("x"), true),
        (line.clone(), true),
        (own.line("y"), false),
        (of_another.line("x"), false),
        ("<!-- format=2 -->".to_string(), true),
        ("<!-- format=2 anything at all -->".to_string(), true),
        ("<!-- format=0 commits=x records=9 -->".to_string(), false),
        (line.replace("format=1", "format=+2"), false),
        (line.replace("records=2", "records=+2"), false),
        (line.replace("records=2", "records="), false),
        (line.replace(" -->", " x -->"), false),
        (line.replace("commits=", "commits=A"), false),
        // As a version before the first release wrote it.
        (
            line.split(" text=").next().unwrap().to_string() + " -->",
            false,
        ),
        ("words".to_string(), false),
        (String::new(), false),
    ] {
        let mut made = made();
        (made.stamp, made.body) = (own.clone(), "own".to_string());
        let next = after_with(vec![posted(4, &format!("{FIRST_LINE}\n{line}\nx"))], made);
        let is_replaced =
            matches!(next, Next::Send(sending) if sending.write() == Write::Replace(4));
        assert_eq!(is_replaced, !is_left, "{line}");
    }
    assert_eq!(Mark::read(FIRST_LINE), Mark::default());
    assert_eq!(Mark::read(""), Mark::default());
    // What a person changed is told from what a newer version wrote.
    for (line, is_changed) in [
        (own.line("x"), false),
        (own.line("y"), true),
        ("words".to_string(), true),
        ("<!-- format=2 -->".to_string(), false),
    ] {
        let mark = Mark::read(&format!("{FIRST_LINE}\n{line}\nx"));
        assert_eq!(mark.is_changed(), is_changed, "{line}");
    }
    // A number that no counter has.
    let line = more
        .line("")
        .replace("records=2", &format!("records={}", "9".repeat(30)));
    assert_eq!(Mark::read(&format!("{FIRST_LINE}\n{line}")).stamp, None);
}

/// A comment from so many records, with these lines.
fn with_lines(id: u64, records: usize, lines: &str) -> Comment {
    posted(id, &body_of(records, lines))
}

fn body_of(records: usize, lines: &str) -> String {
    let names = (0..records).map(|number| link('a', &format!("codex:{number}")));
    let ledger = ledger_of(&Vec::from_iter(names));
    let line = stamp(&ledger, &[listed('a', "")]).line(lines);
    format!("{FIRST_LINE}\n{line}\n{lines}")
}

/// What a clone would write that holds back the session `111` and is alone with a link of it.
fn made_alone(records: usize) -> Made {
    let body = body_of(records, "- `aaa`: x\n  - session `111`");
    Made {
        stamp: Mark::read(&body).stamp.unwrap(),
        body,
        alone: Shown {
            links: BTreeSet::from([shown("aaa", "111", "agent link of T1")]),
            captures: BTreeSet::from([capture("111", "c1")]),
        },
        held: BTreeSet::from(["111".to_string()]),
        in_all: InAll {
            records: records as u64 + 1,
            is_holding: true,
        },
    }
}

/// The writes of a run and its end, when the forge does what it is asked.
fn writes(comments: Vec<Comment>, made: Made) -> (Vec<Write>, End) {
    let (mut next, mut writes) = (after_with(comments, made), Vec::new());
    loop {
        next = match next {
            Next::Send(sending) => {
                writes.push(sending.write());
                match sending.write() {
                    Write::Replace(id) => {
                        let answer = format!(r#"{{"id":{id}}}"#);
                        sending.answered(200, answer.as_bytes()).unwrap()
                    }
                    _ => sending.answered(204, b"").unwrap(),
                }
            }
            Next::End(end) => return (writes, end),
            next => panic!("{next:?}"),
        };
    }
}

const OWN_LINK: &str = "- `aaa`: x\n  - `codex`, session `111`, agent link of T1: `y`";

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, DECISIONS D91 point 5: the link goes from the page before any rule on numbers. The
// comment that is kept gets the text of the run, and a second one is deleted.
#[test]
fn a_link_that_only_this_clone_has_goes() {
    let (sent, end) = writes(vec![with_lines(4, 9, OWN_LINK)], made_alone(2));
    assert_eq!(
        (sent, end.action),
        (vec![Write::Replace(4)], Action::Replaced)
    );
    let kept = with_lines(4, 5, "x");
    let (sent, end) = writes(
        vec![kept.clone(), with_lines(5, 9, OWN_LINK)],
        made_alone(2),
    );
    assert_eq!((sent, end.action), (vec![Write::Remove(5)], Action::Left));
    assert!(end.stay.is_empty() && end.showing_held.is_empty());
    // Another clone has a newer text in the second. That stays, and the link goes all the same.
    let comments = vec![with_lines(4, 9, OWN_LINK), with_lines(5, 7, "x")];
    let (sent, end) = writes(comments, made_alone(2));
    assert_eq!(
        (sent, end.action),
        (vec![Write::Replace(4)], Action::Replaced)
    );
    assert_eq!(end.stay.iter().map(|one| one.id).collect::<Vec<_>>(), [5]);
    // A newer version wrote it, and nobody knows here what its lines say.
    let text = format!("{FIRST_LINE}\n<!-- format=2 -->\n{OWN_LINK}");
    let (sent, end) = writes(vec![posted(4, &text)], made_alone(2));
    assert_eq!(
        (sent, end.action, end.showing_held),
        (vec![], Action::Left, vec![])
    );
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, DECISIONS D95 point 2: a capture is a sign like a link, under whatever commit it
// stands. Another one is left, and said to be of a session that is held back here.
#[test]
fn a_capture_that_only_this_clone_has_goes() {
    let line = |session, capture| {
        format!(
            "- `bbb`: x\n  - `codex`, `m`, session `{session}`, capture `{capture}`, agent link of T2: `y`"
        )
    };
    let newer = with_lines(5, 7, "x");
    for (there, sent, showing_held) in [
        (line("111", "c1"), vec![Write::Replace(4)], vec![]),
        (line("111", "c2"), vec![], vec![4]),
        (line("222", "c1"), vec![], vec![]),
    ] {
        let there = with_lines(4, 6, &there);
        for comments in [vec![there.clone()], vec![there, newer.clone()]] {
            let (writes, end) = writes(comments, made_alone(2));
            assert_eq!(
                (writes, end.showing_held),
                (sent.clone(), showing_held.clone())
            );
        }
    }
    let named =
        "- `aaa`: x\n  - `codex`, session `111`, capture `c1`, named in the message, not recorded";
    let (sent, _) = writes(vec![with_lines(4, 9, named)], made_alone(2));
    assert_eq!(sent, [Write::Replace(4)]);
}

/// What a clone would write that is alone with a link or a capture of the session with these digits.
fn made_alone_with(digits: &str, has_link: bool) -> Made {
    let mut made = made_alone(2);
    made.held = BTreeSet::from([digits.to_string()]);
    made.alone = match has_link {
        true => Shown {
            links: BTreeSet::from([shown("ccc", digits, "agent link of T1")]),
            ..Shown::default()
        },
        false => Shown {
            captures: BTreeSet::from([capture(digits, "c1")]),
            ..Shown::default()
        },
    };
    made
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, DECISIONS D95 point 3: a person changed the text, so that its lines can say anything.
// It goes when it has the digits of such a session, wherever they stand, also beside a newer second comment, and as that one.
#[test]
fn a_changed_text_with_the_digits_of_a_held_session_goes() {
    let digits = "0a1b2c3d4e5f";
    let newer = with_lines(9, 7, "x");
    for has_link in [true, false] {
        let made = || made_alone_with(digits, has_link);
        for (lines, has_them) in [
            (format!("* `codex` in session {digits}"), true),
            (format!("x{digits}y"), true),
            ("nothing of it".to_string(), false),
            (format!("0{}", &digits[2..]), false),
        ] {
            let mut changed = with_lines(4, 3, &lines);
            let (left, _) = writes(vec![changed.clone(), newer.clone()], made());
            // A text that nobody changed says only what its lines say.
            assert_eq!(left, [], "{lines}");
            changed.body.push_str("\nchanged");
            let (sent, end) = writes(vec![changed.clone(), newer.clone()], made());
            let ids = Vec::from_iter(end.stay.iter().map(|one| one.id));
            match has_them {
                true => assert_eq!((sent, ids), (vec![Write::Replace(4)], vec![9])),
                false => assert_eq!((sent, ids), (vec![], vec![4])),
            }
            // Alone, or as a later one, a changed text goes in any case.
            let (sent, _) = writes(vec![changed.clone()], made());
            assert_eq!(sent, [Write::Replace(4)]);
            changed.id = 10;
            let (sent, _) = writes(vec![newer.clone(), changed], made());
            assert_eq!(sent, [Write::Remove(10)]);
        }
        // Nobody knows here what a newer version wrote.
        let text = format!("{FIRST_LINE}\n<!-- format=2 -->\n{digits}");
        let (sent, _) = writes(vec![posted(4, &text)], made());
        assert_eq!(sent, []);
    }
}

// REQ-FORGE-001, REQ-PRIV-001, DECISIONS D95 points 1 and 3: when the ledger has to be asked about more than the commits of the
// request, and about which sessions.
#[test]
fn what_the_comments_name() {
    let (one, two) = (key("codex:one"), key("codex:two"));
    let digits = |key: &SessionKey| key.id().as_str()[..12].to_string();
    let line = |commit: char, session: &SessionKey, rest: &str| {
        let commit = commit.to_string().repeat(12);
        format!(
            "- `{commit}`: x\n  - `codex`, session `{}`{rest}",
            digits(session)
        )
    };
    let (commits, sessions) = ([listed('a', "")], BTreeSet::from([one.clone()]));
    let link = ", agent link of T1";
    for (lines, is_beyond) in [
        (line('a', &one, link), false),
        (line('b', &one, link), true),
        (line('a', &two, link), true),
        (
            line(
                'a',
                &two,
                ", capture `c1`, named in the message, not recorded",
            ),
            true,
        ),
        // It shows nothing of the session.
        (
            line('b', &two, ", named in the message, not recorded"),
            false,
        ),
        (
            format!("- `{}`: no session recorded", "b".repeat(12)),
            false,
        ),
    ] {
        let body = with_lines(4, 1, &lines).body;
        let named = Named::in_texts([body.as_str()].into_iter());
        assert_eq!(named.is_beyond(&commits, &sessions), is_beyond, "{lines}");
        let among = named.among([&two].into_iter());
        assert_eq!(among.len(), lines.matches(&digits(&two)).count());
        let changed = format!("{body}\nchanged");
        let named = Named::in_texts([body.as_str(), changed.as_str()].into_iter());
        assert!(named.is_beyond(&commits, &sessions));
    }
    // Anywhere in the text, also where other digits stand beside them.
    for (text, has) in [
        (format!("0{}f", digits(&two)), true),
        (format!("x\u{e9}{}\u{e9}", digits(&two)), true),
        (digits(&two)[..11].to_string(), false),
        (String::new(), false),
        (
            format!("{FIRST_LINE}\n<!-- format=2 -->\n{}", digits(&two)),
            false,
        ),
    ] {
        let named = Named::in_texts([text.as_str()].into_iter());
        let among = named.among([&one, &two].into_iter());
        let expected = BTreeSet::from_iter(has.then_some(&two));
        assert_eq!(among, expected, "{text}");
    }
    assert_eq!(Named::in_texts([].into_iter()), Named::default());
}

// REQ-FORGE-001, DECISIONS D95 point 4: what a clone has in all, and which way the end of a run names.
#[test]
fn the_way_past_a_text_that_stays() {
    let (one, two) = ("codex:one", "codex:two");
    let here = ledger_of(&[link('a', one), entry(one), link('b', two), entry(two)]);
    let in_all = |held: &str, message: &str| {
        let sessions = BTreeSet::from([key(held).id().clone()]);
        let holding = Holding {
            sessions: &sessions,
            remotes: &[],
        };
        InAll::new(&here, &[listed('a', message)], &holding)
    };
    let of = |records, is_holding| InAll {
        records,
        is_holding,
    };
    assert_eq!(in_all(one, ""), of(2, true));
    assert_eq!(in_all(two, ""), of(2, false));
    assert_eq!(in_all(two, "x\n\nAgent-Session: codex:two"), of(3, true));

    let mut made = made_alone(1);
    for (is_holding, there, way) in [
        (true, 4, Way::Fetch),
        (true, 3, Way::Delete),
        (true, 1, Way::Delete),
        (false, 4, Way::Fetch),
        (false, 3, Way::PerhapsFetch),
    ] {
        made.in_all = of(3, is_holding);
        let (_, end) = writes(vec![with_lines(4, there, "x")], made.clone());
        let left = end.newest_left().map(|(one, records)| (one.id, records));
        assert_eq!(left, Some((4, there as u64)));
        assert_eq!(end.way_past(there as u64), way, "{is_holding} {there}");
    }
    // Of those that stay beside the one that got the text it is the newest.
    let first = with_lines(4, 1, OWN_LINK);
    let comments = vec![first, with_lines(5, 9, "x"), with_lines(6, 7, "x")];
    let (_, end) = writes(comments, made.clone());
    assert_eq!(end.newest_left().map(|(one, _)| one.id), Some(5));
    let newer_format = format!("{FIRST_LINE}\n<!-- format=2 -->");
    let (_, end) = writes(vec![posted(4, &newer_format)], made.clone());
    assert_eq!((end.action, end.newest_left()), (Action::Left, None));
    let (_, end) = writes(vec![posted(4, &made.body)], made);
    assert_eq!((end.action, end.newest_left()), (Action::Unchanged, None));
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 points 2 and 5: the session is marked private while the run is at work, between its
// comment and its second look, and another clone has posted a newer text meanwhile (seed 50869 of `a_newer_text_is_left`).
#[test]
fn the_link_goes_from_the_comment_that_the_run_created() {
    let shows = with_lines(8, 2, OWN_LINK);
    let first = Made {
        body: shows.body.clone(),
        stamp: Mark::read(&shows.body).stamp.unwrap(),
        ..made()
    };
    let Next::Send(create) = after_with(vec![], first) else {
        panic!("nothing is sent");
    };
    assert_eq!(create.write(), Write::Create);
    let Next::Read(reading) = create.answered(201, br#"{"id":8}"#).unwrap() else {
        panic!("nothing is read");
    };
    let comments = vec![shows, with_lines(9, 4, "x")];
    let Next::Make(making) = reading.read(page(comments)) else {
        panic!("more is read");
    };
    let Next::Send(replace) = making.made(made_alone(2)) else {
        panic!("nothing is sent");
    };
    assert_eq!(replace.write(), Write::Replace(8));
    let Next::End(end) = replace.answered(200, br#"{"id":8}"#).unwrap() else {
        panic!("it goes on");
    };
    assert_eq!(
        (end.action, end.found, end.is_listed),
        (Action::Created, None, true)
    );
    assert_eq!(end.stay.iter().map(|one| one.id).collect::<Vec<_>>(), [9]);
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 5: every clone writes such a line for a session that a message names. Two
// clones would replace the text of each other for ever.
#[test]
fn a_line_that_only_names_the_session_is_not_taken_for_ours() {
    for line in [
        "  - `codex`, session `111`, named in the message, not recorded",
        "  - session `111`",
    ] {
        let there = with_lines(4, 2, &format!("- `aaa`: x\n{line}\nz"));
        let (sent, end) = writes(vec![there], made_alone(2));
        assert_eq!((sent, end.action), (vec![], Action::Left), "{line}");
        assert!(end.showing_held.is_empty());
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 5: another clone wrote it. When it shows a session that is held back here,
// the end says so.
#[test]
fn a_link_that_this_clone_does_not_have_is_left() {
    for link in [
        "agent link of T2",
        "manual link of T1",
        "agent link of T1 or so",
    ] {
        let line = format!("- `aaa`: x\n  - `codex`, session `111`, {link}: `y`");
        let (sent, end) = writes(vec![with_lines(4, 2, &line)], made_alone(2));
        assert_eq!((sent, end.action), (vec![], Action::Left), "{link}");
        assert_eq!(end.showing_held, [4]);
    }
    // The same words about another commit or another session.
    for (line, showing_held) in [
        (OWN_LINK.replace("aaa", "bbb"), vec![4]),
        (OWN_LINK.replace("111", "222"), vec![]),
    ] {
        let (sent, end) = writes(vec![with_lines(4, 2, &line)], made_alone(2));
        assert_eq!((sent, end.action), (vec![], Action::Left), "{line}");
        assert_eq!(end.showing_held, showing_held, "{line}");
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 5: the entry of a clone in which the session goes on names a model too.
#[test]
fn the_name_of_the_model_alone_is_no_reason() {
    let line = "- `aaa`: x\n  - `codex`, `a-model`, session `111`, agent link of T2: `y`";
    let (sent, end) = writes(vec![with_lines(4, 2, line)], made_alone(2));
    assert_eq!((sent, end.action), (vec![], Action::Left));
    let line =
        "- `aaa`: x\n  - `codex`, `a-model`, session `111`, named in the message, not recorded";
    let (sent, end) = writes(vec![with_lines(4, 2, line)], made_alone(2));
    assert_eq!((sent, end.action), (vec![], Action::Left));
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 2: the newer text in a later comment is not lost. Nothing is replaced then,
// and only the rest goes.
#[test]
fn a_newer_second_comment_stays() {
    let of = |id, records| with_lines(id, records, &format!("made {records}"));
    let run = |comments, records| {
        let body = body_of(records, "own");
        let stamp = Mark::read(&body).stamp.unwrap();
        let (sent, end) = writes(
            comments,
            Made {
                body,
                stamp,
                ..made()
            },
        );
        let stay: Vec<u64> = end.stay.iter().map(|one| one.id).collect();
        (sent, end.action, end.found.unwrap().id, stay)
    };
    let (left, replaced) = (Action::Left, Action::Replaced);
    let edited = posted(4, FIRST_LINE);
    let newer_format = |id| posted(id, &format!("{FIRST_LINE}\n<!-- format=2 -->"));
    let remove = |ids: &[u64]| Vec::from_iter(ids.iter().map(|id| Write::Remove(*id)));
    // The first is older than this run, and the second newer.
    let both = vec![of(4, 1), of(5, 3)];
    assert_eq!(run(both.clone(), 2), (vec![], left, 5, vec![4]));
    // With as many records, or more, the first gets the text and the second goes.
    let write = [Write::Replace(4), Write::Remove(5)].to_vec();
    assert_eq!(run(both, 3), (write, replaced, 4, vec![]));
    // The first has a text that stays, and another one has a newer one.
    let three = vec![of(4, 3), of(5, 3), of(6, 4), of(7, 1)];
    assert_eq!(run(three, 2), (remove(&[5, 7]), left, 6, vec![4]));
    // Two are newer: the newest is the one that is named.
    let two = vec![edited.clone(), of(5, 4), of(6, 3), of(7, 2)];
    assert_eq!(run(two, 2), (remove(&[7]), left, 5, vec![6, 4]));
    // Nobody here can read what a newer version wrote, so it is not deleted.
    let one = vec![edited, newer_format(5)];
    assert_eq!(run(one, 2), (vec![], left, 5, vec![4]));
    let first = vec![newer_format(4), of(5, 1), of(6, 3)];
    assert_eq!(run(first, 2), (remove(&[5]), left, 4, vec![6]));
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
    let stamp = stamp(&Ledger::new(), &[listed('a', "")]);
    let body = format!("{FIRST_LINE}\n{}\nx", stamp.line("x"));
    Made {
        body,
        stamp,
        alone: Shown::default(),
        held: BTreeSet::new(),
        in_all: InAll {
            records: 0,
            is_holding: false,
        },
    }
}

/// A page of a forge that says nothing of pages.
fn page(comments: Vec<Comment>) -> Page {
    Page {
        comments,
        has_next: None,
    }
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
    after_with(comments, made())
}

fn after_with(comments: Vec<Comment>, made: Made) -> Next {
    let Next::Read(reading) = begin(7, Bounds::OF_A_RUN) else {
        panic!("it begins with the comments");
    };
    let Next::Make(making) = reading.read(page(comments)) else {
        panic!("that is the whole list");
    };
    making.made(made)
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
                reading.read(page(listed(listings)))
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
        let Next::Make(making) = again.read(page(after)) else {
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
        next = reading.read(page(full.clone()));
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
    let Next::Read(second) = first.read(page(there[..100].to_vec())) else {
        panic!("there is a second page");
    };
    // Now one goes away, and the second page is empty.
    there.remove(0);
    let Next::Read(last) = second.read(page(vec![])) else {
        panic!("it reads back");
    };
    assert_eq!(last.page(), 2);
    let Next::Read(back) = last.read(page(vec![])) else {
        panic!("it reads back");
    };
    assert_eq!(back.page(), 1);
    let Next::Make(making) = back.read(page(there)) else {
        panic!("it has read all");
    };
    let Next::End(end) = making.made(made()) else {
        panic!("there is nothing to send");
    };
    assert_eq!(end.found.unwrap().id, 101);
}

// REQ-FORGE-001, REQ-FORGE-002: the way to the last page only counts them. The comment that it saw there is deleted before the
// reading that counts, so a new one is created, and none is said to have the text already.
// model: Comment.ACommentIsThere
#[test]
fn a_comment_that_goes_between_the_two_readings_is_not_there() {
    let mut there: Vec<Comment> = (1..=101).map(|id| posted(id, "x")).collect();
    there[0].body = made().body;
    let pages = [&there[..100], &there[100..], &[], &there[1..]];
    let mut next = begin(7, Bounds::OF_A_RUN);
    for one in pages {
        let Next::Read(reading) = next else {
            panic!("it reads on");
        };
        next = reading.read(page(one.to_vec()));
    }
    let Next::Make(making) = next else {
        panic!("it has read all");
    };
    let Next::Send(sending) = making.made(made()) else {
        panic!("nothing is sent");
    };
    assert_eq!(sending.write(), Write::Create);
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D81 point 4: a list goes on while the forge names a next page, also after a page that
// is not full, and ends when it names none, also after a full one.
#[test]
fn the_list_ends_where_the_forge_says() {
    let of = |ids: std::ops::RangeInclusive<u64>, has_next| Page {
        comments: ids.map(|id| posted(id, "x")).collect(),
        has_next,
    };
    for (page, goes_on) in [
        (of(1..=100, None), true),
        (of(1..=99, None), false),
        (of(1..=100, Some(true)), true),
        (of(1..=3, Some(true)), true),
        (of(1..=1, Some(true)), true),
        (of(1..=100, Some(false)), false),
        (of(1..=3, Some(false)), false),
        // Nothing of the page may be read.
        (
            Page {
                comments: vec![],
                has_next: Some(true),
            },
            true,
        ),
    ] {
        let Next::Read(reading) = begin(7, Bounds::OF_A_RUN) else {
            panic!("it begins with the comments");
        };
        let next = reading.read(page.clone());
        let is_second = matches!(&next, Next::Read(reading) if reading.page() == 2);
        assert_eq!(
            (is_second, matches!(next, Next::Make(_))),
            (goes_on, !goes_on)
        );
        assert_eq!(
            register_core::forge::question::goes_on(page.has_next, page.comments.len(), 100),
            goes_on
        );
    }
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D91 point 5: every comment that keeps its text is looked at, not the one alone
// that the run is about. `shared` is a link of the held session that a remote has, so nothing takes it off.
#[test]
fn every_comment_that_stays_is_looked_at() {
    let shared = "- `aaa`: x\n  - `codex`, session `111`, agent link of T9: `y`";
    let newer_format = format!("{FIRST_LINE}\n<!-- format=2 -->\nx");
    let held = |comments| {
        let (sent, end) = writes(comments, made_alone(2));
        (sent, end.action, end.stay.len(), end.showing_held)
    };
    // The first stays beside a newer one, which the run is about. Then the second shows it, and then both.
    for (first, second, ids) in [
        (shared, "x", vec![4]),
        ("x", shared, vec![5]),
        (shared, shared, vec![4, 5]),
    ] {
        let comments = vec![with_lines(4, 1, first), with_lines(5, 7, second)];
        assert_eq!(held(comments), (vec![], Action::Left, 1, ids));
    }
    // The first is replaced and shows nothing any more; the newer one stays.
    for (second, ids) in [("x", vec![]), (shared, vec![5])] {
        let comments = vec![with_lines(4, 1, OWN_LINK), with_lines(5, 7, second)];
        let replaced = (vec![Write::Replace(4)], Action::Replaced, 1, ids);
        assert_eq!(held(comments), replaced);
    }
    // One that is replaced or deleted says nothing.
    let comments = vec![with_lines(4, 1, shared), with_lines(5, 1, shared)];
    let (sent, action, stay, ids) = held(comments);
    assert_eq!(
        (sent.len(), action, stay, ids),
        (2, Action::Replaced, 0, vec![])
    );
    // A third, of a newer format, is what the run is about.
    let comments = vec![
        with_lines(4, 1, shared),
        with_lines(5, 7, shared),
        posted(6, &newer_format),
    ];
    assert_eq!(held(comments), (vec![], Action::Left, 2, vec![4, 5]));
    // The IDs come in rising order, whatever the numbers of records are.
    for (second, third) in [(7, 9), (9, 7)] {
        let comments = vec![
            with_lines(4, 1, shared),
            with_lines(5, second, shared),
            with_lines(6, third, shared),
        ];
        assert_eq!(held(comments), (vec![], Action::Left, 2, vec![4, 5, 6]));
    }
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-SYNC-001, DECISIONS D91 point 3: a withdrawal and a tombstone of a held session go to a remote that
// is shared with, and to no other. What a remote has counts all the same.
#[test]
fn a_withdrawal_counts_only_when_it_goes() {
    let one = "codex:one";
    let commits = [listed('a', "")];
    let there = [link('a', one), entry(one)];
    let here = [there.as_slice(), &[void('a', one), tombstone(one)]].concat();
    let count =
        |there: &[Record], is_shared| counted_with(&commits, &[one], &here, there, is_shared);
    assert_eq!((count(&there, false), count(&there, true)), (2, 4));
    assert_eq!((count(&here, false), count(&here, true)), (4, 4));
}
