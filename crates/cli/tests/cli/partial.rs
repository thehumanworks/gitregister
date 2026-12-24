//! Answers that cannot be whole: records of a newer format, and a register over its limits. Each says so.

use register_cli::output::print;
use register_cli::sessions::{Asked, run};
use register_core::json::Json;
use register_host::Limits;
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::disturbed::Disturbed;
use crate::import::EXAMPLE;
use crate::naming::two_alike;
use crate::plant::{git_with, object, point, record_path};
use crate::recorded::{key, tombstone};
use crate::{Fixture, git, make};

const KEY: &str = "my-agent:run_42";
const LINKED: &str = "codex:linked";
const LATER: &str = "The register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything.";

/// The value of `mayBeIncomplete` of a document, and of each session by its key.
fn flags(fixture: &Fixture, arguments: &[&str]) -> (bool, Vec<(String, bool)>) {
    let flag = |json: &Json| json.get("mayBeIncomplete").unwrap().as_bool().unwrap();
    let json = fixture.run(&[arguments, &["--json"]].concat()).json();
    let commits = json.get("commits").and_then(Json::as_array);
    let commits = commits.map_or(vec![&json], |commits| commits.iter().collect());
    let sessions = commits.iter().flat_map(|commit| {
        let sessions = commit.get("sessions").unwrap().as_array().unwrap();
        sessions.iter().map(|session| {
            let key = session.get("key").unwrap().as_str().unwrap();
            (key.to_string(), flag(session))
        })
    });
    (flag(&json), sessions.collect())
}

// REQ-NFR-007, REQ-QUERY-005, FORMATS section 3.0: a link or a withdrawal of a newer version says only which commit it is
// about. It touches the sessions of that commit, the ranges with it, and the links of every transcript.
#[test]
fn newer_links_and_withdrawals_are_not_passed_over() {
    for (class, kind) in [("links", "link"), ("voids", "void")] {
        let fixture = Fixture::with_store("sha1");
        fixture.imported(EXAMPLE);
        fixture.ok(&["link", "HEAD~1", KEY]);
        fixture.ok(&["link", "HEAD", LINKED]);
        let head = fixture.id("HEAD");
        let named = |one: bool, other: bool| vec![(KEY.to_string(), one), (LINKED.into(), other)];
        assert_eq!(flags(&fixture, &["sessions"]), (false, named(false, false)));
        assert!(!fixture.ok(&["sessions"]).contains(LATER));

        let record = format!("{{\"commit\":\"{head}\",\"t\":\"{kind}\",\"v\":2}}");
        fixture.plant(&[(&format!("{class}/{head}"), &record)]);
        assert_eq!(flags(&fixture, &["sessions"]), (true, named(false, true)));
        let out = fixture.ok(&["sessions"]);
        assert!(out.ends_with(&format!("{LATER}\n")), "{out}");
        assert!(
            out.contains("1 commit  never captured, may be incomplete\n"),
            "{out}"
        );
        assert_eq!(out.matches("may be incomplete").count(), 2, "{out}");

        // A range with the commit, and one without it.
        let both = flags(&fixture, &["sessions", "HEAD"]);
        assert_eq!(both, (true, named(false, true)));
        let before = flags(&fixture, &["sessions", "HEAD~1"]);
        assert_eq!(before, (false, vec![(KEY.to_string(), false)]));
        assert!(!fixture.ok(&["sessions", "HEAD~1"]).contains(LATER));
        // The filter leaves out what is known of the commit, and what is not known can be of any agent.
        let filtered = ["sessions", "HEAD~1..HEAD", "--provider", "my-agent"];
        assert_eq!(flags(&fixture, &filtered), (true, vec![]));

        // `show` says the same of the commit, its session and the document.
        assert_eq!(
            flags(&fixture, &["show", "HEAD"]),
            (true, vec![(LINKED.to_string(), true)])
        );
        assert_eq!(
            flags(&fixture, &["show", "HEAD~1"]),
            (false, vec![(KEY.to_string(), false)])
        );

        // It may be about any session, so no list of the commits of one is known to be whole.
        for form in ["text", "markdown", "html", "json"] {
            let ran = fixture.run(&["transcript", KEY, "--format", form]);
            assert_eq!(
                (ran.status, ran.err),
                (0, format!("gitregister: {LATER}\n"))
            );
        }
    }
}

// REQ-NFR-007, REQ-QUERY-005: the range has nothing but a record that this version cannot read.
#[test]
fn a_range_with_a_newer_link_alone_is_not_empty_for_certain() {
    for (class, kind) in [("links", "link"), ("voids", "void")] {
        let fixture = Fixture::with_store("sha1");
        let head = fixture.id("HEAD");
        let record = format!("{{\"commit\":\"{head}\",\"t\":\"{kind}\",\"v\":2}}");
        fixture.plant(&[(&format!("{class}/{head}"), &record)]);
        for arguments in [&["sessions", "HEAD~1..HEAD"][..], &["sessions"]] {
            assert_eq!(flags(&fixture, arguments), (true, vec![]));
            let out = fixture.ok(arguments);
            assert!(out.starts_with("No session is recorded"), "{out}");
            assert!(out.ends_with(&format!("{LATER}\n")), "{out}");
        }
        assert_eq!(flags(&fixture, &["sessions", "HEAD~1"]), (false, vec![]));
    }
}

// REQ-NFR-007, REQ-QUERY-006: a record of a newer version about a session. The document says it as the session does.
#[test]
fn a_newer_record_of_a_session_marks_the_document() {
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD", LINKED]);
    let id = key(LINKED).id().as_str().to_string();
    let record = format!("{{\"session\":\"{LINKED}\",\"t\":\"session\",\"v\":2}}");
    fixture.plant(&[(&format!("sessions/{id}"), &record)]);
    for arguments in [&["sessions"][..], &["sessions", "HEAD"], &["show", "HEAD"]] {
        let expected = (true, vec![(LINKED.to_string(), true)]);
        assert_eq!(flags(&fixture, arguments), expected);
    }
}

impl Fixture {
    /// Makes the ledger larger than what is read at once, with links of one commit that are as large as a record can be. They
    /// are never read.
    pub fn overfill(&self) {
        let store = self.store();
        let blob = object(&store, "blob", &[b' '; 65_536]);
        let commit = "cd".repeat(20);
        let mut stream = format!(
            "commit refs/planted\nmark :1\ncommitter gitregister <gitregister@localhost> 1 +0000\ndata 8\nrecords\n\nfrom {LEDGER_REF}^0\n"
        );
        // 8,192 of them are 512 MiB.
        for number in 0..8_193_u32 {
            let path = record_path("links", &commit, &number.to_be_bytes());
            stream += &format!("M 100644 {blob} {path}\n");
        }
        stream += "get-mark :1\n";
        let id = git_with(&store, &["fast-import", "--quiet"], stream.as_bytes());
        git_with(&store, &["update-ref", "-d", "refs/planted"], b"");
        point(&store, LEDGER_REF, &id);
    }
}

// REQ-NFR-005, REQ-NFR-007, REQ-QUERY-005, REQ-QUERY-006, FORMATS section 8: links that cannot be read are said to be
// unread, and never shown as none.
#[test]
fn a_register_over_the_limits_says_that_its_links_are_not_read() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    fixture.ok(&["link", "HEAD", LINKED]);
    let (whole, page) = (
        fixture.ok(&["sessions"]),
        fixture.ok(&["transcript", KEY, "--json"]),
    );
    assert!(whole.contains(LINKED) && page.contains("\"redacted\":[]"));
    fixture.overfill();

    let out = fixture.ok(&["sessions"]);
    let last = out.lines().last().unwrap();
    assert_eq!(
        last,
        "The register is too large for its links to be read, so commits are not counted and sessions that only a link names are not listed. 'gitregister sessions <range>' answers for the commits of a range."
    );
    assert!(out.contains(KEY) && !out.contains(LINKED), "{out}");
    let json = fixture.run(&["sessions", "--json"]).json();
    assert_eq!(json.get("linksNotRead"), Some(&Json::Bool(true)));
    let session = &json.get("sessions").unwrap().as_array().unwrap()[0];
    assert_eq!(session.get("commits"), None);
    // A range needs the links of its commits alone, and has them.
    let json = fixture.run(&["sessions", "HEAD", "--json"]).json();
    assert_eq!(json.get("linksNotRead"), Some(&Json::Bool(false)));
    let listed = json.get("sessions").unwrap().as_array().unwrap();
    assert_eq!(listed.len(), 2);

    let view = fixture.ok(&["transcript", KEY, "--json"]);
    let start = page.find("\"links\":[").unwrap();
    let end = start + page[start..].find("],").unwrap();
    let expected = format!("{}\"links\":[{}", &page[..start], &page[end..]);
    let expected = expected.replace("\"redacted\":[]", "\"redacted\":[\"links\"]");
    assert_eq!(view, expected);
    for form in ["text", "markdown", "html"] {
        let out = fixture.ok(&["transcript", KEY, "--format", form]);
        assert!(
            out.contains("not read, because the register is too large"),
            "{out}"
        );
        let head = &fixture.id("HEAD")[..12];
        assert!(!out.contains(head), "{out}");
    }
}

// REQ-NFR-007, REQ-QUERY-005: records of a newer format are looked for as far as they can be, also when no session is
// captured.
#[test]
fn newer_records_in_a_register_over_the_limits() {
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD", LINKED]);
    let (commit, id) = (fixture.id("HEAD"), key(KEY).id().as_str().to_string());
    let list = |is_flagged: bool| {
        let json = fixture.run(&["sessions", "--json"]).json();
        assert_eq!(json.get("linksNotRead"), Some(&Json::Bool(true)));
        assert_eq!(json.get("mayBeIncomplete"), Some(&Json::Bool(is_flagged)));
        fixture.ok(&["sessions"])
    };
    let before = git(fixture.store(), &["rev-parse", LEDGER_REF]);
    fixture.overfill();
    let out = list(false);
    assert!(
        out.starts_with("No session is captured or purged that fits.\nThe register is too large"),
        "{out}"
    );

    // A class that this version does not know.
    point(&fixture.store(), LEDGER_REF, before.trim());
    fixture.plant(&[(&format!("notes/{commit}"), "{\"t\":\"note\",\"v\":1}")]);
    fixture.overfill();
    assert!(list(true).ends_with(&format!("{LATER}\n")));

    // A session record, and beside it one that this version reads.
    point(&fixture.store(), LEDGER_REF, before.trim());
    fixture.imported(EXAMPLE);
    let record = format!("{{\"session\":\"{KEY}\",\"t\":\"session\",\"v\":2}}");
    fixture.plant(&[(&format!("sessions/{id}"), &record)]);
    fixture.overfill();
    list(true);
    let ran = fixture.run(&["transcript", KEY]);
    assert_eq!(
        (ran.status, ran.err),
        (0, format!("gitregister: {LATER}\n"))
    );
}

// REQ-LINK-009, REQ-NFR-007: digits that only an unread link may explain are not said to name nothing.
#[test]
fn digits_in_a_register_over_the_limits() {
    let ([purged, other], start) = two_alike();
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", LINKED]);
    fixture.add(vec![tombstone(purged.as_str(), None)]);
    fixture.overfill();
    let [linked, captured] = [LINKED, KEY].map(|name| key(name).id().as_str()[..8].to_string());
    let (linked, captured) = (linked.as_str(), captured.as_str());
    for arguments in [
        &["transcript", linked][..],
        &["link", "HEAD", linked],
        &["unlink", "HEAD", linked],
    ] {
        let refs = fixture.refs();
        assert_eq!(
            fixture.refused(arguments),
            format!(
                "gitregister: no captured or purged session has an ID that starts with '{linked}', and the register is too large to look for it among the links. Give the key of the session, such as my-agent:run_42.\n"
            )
        );
        assert_eq!(fixture.refs(), refs);
    }
    // What was captured or purged is found, and a key needs nothing.
    assert!(fixture.ok(&["transcript", captured]).contains("Pick up"));
    for (name, session) in [
        (captured, KEY),
        (&start, purged.as_str()),
        (LINKED, LINKED),
        (other.as_str(), other.as_str()),
    ] {
        let out = fixture.ok(&["link", "HEAD~1", name]);
        assert!(out.starts_with(&format!("linked  {session}  to ")), "{out}");
    }
}

// REQ-NFR-007, REQ-QUERY-005: a session tree with as many files as it can have is read, and with one more it is damaged
// like any other tree that cannot be read.
#[test]
fn a_session_tree_at_its_limit_and_over_it() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let name = session_ref(key(KEY).id().as_str()).unwrap();
    let store = fixture.store();
    let mut files = vec![crate::plant::session_format()];
    let snapshot = fixture.snapshots(KEY)[0].as_str().to_string();
    for part in ["manifest", "transcript"] {
        let path = format!("snapshots/{snapshot}/{part}");
        let content = git(&store, &["cat-file", "blob", &format!("{name}:{path}")]);
        files.push(crate::plant::file(path, content));
    }
    for number in 1..511 {
        let manifest = make::manifest(&key(KEY), number, b"other");
        let path = format!("snapshots/{}", manifest.snapshot_id().as_str());
        files.push(crate::plant::file(
            format!("{path}/manifest"),
            manifest.encode(),
        ));
        files.push(crate::plant::file(format!("{path}/transcript"), "other"));
    }
    assert_eq!(files.len(), 1_023);
    fixture.replace_session(KEY, &files);
    assert!(fixture.ok(&["transcript", KEY]).contains("Pick up"));

    files.push(crate::plant::file("snapshots/more", ""));
    fixture.replace_session(KEY, &files);
    for form in ["text", "markdown", "html"] {
        let err = fixture.refused(&["transcript", KEY, "--format", form]);
        assert!(err.contains("of my-agent:run_42 is damaged"), "{err}");
        assert!(
            err.contains("is larger than the limit of 1023")
                && err.ends_with("Run 'gitregister doctor' to check the register.\n"),
            "{err}"
        );
    }
    let ran = fixture.run(&["transcript", KEY, "--json"]);
    let json = ran.json();
    let state = json.get("transcript").unwrap().get("state").unwrap();
    assert_eq!((ran.status, state.as_str()), (2, Some("damaged")));
    let session = json.get("session").unwrap().get("key").unwrap();
    assert_eq!(session.as_str(), Some(KEY));
    let error = json.get("error").unwrap().as_str().unwrap();
    assert_eq!(ran.err, format!("gitregister: {error}\n"));
}

impl Fixture {
    /// Points a session at a tree with these files, in the commit that the format fixes for it.
    fn replace_session(&self, session: &str, files: &[crate::plant::File]) {
        let store = self.store();
        let name = session_ref(key(session).id().as_str()).unwrap();
        let old = git(&store, &["cat-file", "commit", &name]);
        let planted = crate::plant::commit(&store, files);
        let tree = format!("{}^{{tree}}", planted.as_str());
        let tree = git(&store, &["rev-parse", &tree]);
        let (_, rest) = old.split_once('\n').unwrap();
        let commit = format!("tree {}\n{rest}", tree.trim());
        point(&store, &name, &object(&store, "commit", commit.as_bytes()));
    }
}

// REQ-QUERY-005, REQ-NFR-005: the same with limits that a test sets, down to one session at a time.
#[test]
fn the_document_of_a_list_without_links() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    let list = |limits: Limits, range| {
        let asked = Asked {
            range,
            ..Asked::default()
        };
        let mut machine = Disturbed::new(&fixture.code);
        let answer = run(&mut &mut machine, &asked, limits, "gitregister");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let status = print(answer, true, &mut out, &mut err);
        (status, String::from_utf8(out).unwrap())
    };
    let small = Limits {
        ledger_files: 2,
        ..Limits::default()
    };
    let says = |limits, range, member: &str| {
        let (status, out) = list(limits, range);
        assert!(status == 0 && out.contains(member), "{out}");
    };
    says(Limits::default(), None, "\"linksNotRead\":false");
    says(small, None, "\"linksNotRead\":true");
    says(Limits::default(), Some("HEAD"), "\"linksNotRead\":false");
    // A range is never answered in part.
    let (status, out) = list(
        Limits {
            ledger_files: 0,
            ..Limits::default()
        },
        Some("HEAD"),
    );
    assert!(status == 2 && !out.contains("sessions\":"), "{out}");
}
