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

const UNREAD: &str = "some records of links are of a newer format and may be about this session: update gitregister to read them";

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
            // Those that could be read are there, and the page says that they may not be all.
            let read = fixture.id("HEAD~1");
            assert!(ran.out.contains(&read[..12]), "{}", ran.out);
            assert!(!ran.out.contains("because the register is too large"));
            let says = match form {
                "json" => "\"redacted\":[\"links\"]",
                _ => UNREAD,
            };
            assert_eq!(ran.out.matches(says).count(), 1, "{}", ran.out);
        }
    }
}

// REQ-NFR-007, REQ-QUERY-006, FORMATS section 8: `access.redacted` speaks of links, so records of other kinds that a newer
// version wrote do not touch it.
#[test]
fn other_newer_records_say_nothing_of_the_links() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    let whole = fixture.ok(&["transcript", KEY, "--json"]);
    assert!(whole.contains("\"redacted\":[]"), "{whole}");
    assert!(!fixture.ok(&["transcript", KEY]).contains(UNREAD));
    let id = key(LINKED).id().as_str().to_string();
    let record = format!("{{\"session\":\"{LINKED}\",\"t\":\"session\",\"v\":2}}");
    fixture.plant(&[(&format!("sessions/{id}"), &record)]);
    assert_eq!(fixture.ok(&["transcript", KEY, "--json"]), whole);
}

// REQ-NFR-007, REQ-QUERY-005, REQ-QUERY-006: no link of the session can be read, which is not the same as none.
#[test]
fn a_transcript_with_a_newer_link_alone() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let head = fixture.id("HEAD");
    let record = format!("{{\"commit\":\"{head}\",\"t\":\"link\",\"v\":2}}");
    fixture.plant(&[(&format!("links/{head}"), &record)]);
    let json = fixture.run(&["transcript", KEY, "--json"]).json();
    assert_eq!(json.get("links"), Some(&Json::Array(vec![])));
    let redacted = json.get("access").unwrap().get("redacted").unwrap();
    assert_eq!(redacted.as_array().unwrap(), [Json::String("links".into())]);
    let text = fixture.run(&["transcript", KEY]).out;
    assert!(
        text.contains("  Linked commits  none that this version can read\n"),
        "{text}"
    );
    assert!(text.contains(UNREAD), "{text}");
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
        self.overfill_for(&"cd".repeat(20));
    }

    fn overfill_for(&self, commit: &str) {
        let store = self.store();
        let blob = object(&store, "blob", &[b' '; 65_536]);
        let mut stream = format!(
            "commit refs/planted\nmark :1\ncommitter gitregister <gitregister@localhost> 1 +0000\ndata 8\nrecords\n\nfrom {LEDGER_REF}^0\n"
        );
        // 8,192 of them are 512 MiB.
        for number in 0..8_193_u32 {
            let path = record_path("links", commit, &number.to_be_bytes());
            stream += &format!("M 100644 {blob} {path}\n");
        }
        stream += "get-mark :1\n";
        let id = git_with(&store, &["fast-import", "--quiet"], stream.as_bytes());
        git_with(&store, &["update-ref", "-d", "refs/planted"], b"");
        point(&store, LEDGER_REF, &id);
    }
}

// REQ-QUERY-002, REQ-QUERY-006, REQ-NFR-005, REQ-NFR-008, FORMATS section 8: unreadable links in the first batch
// cannot be shown as an empty sessions column.
#[test]
fn a_commit_whose_links_alone_exceed_the_limit() {
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD", KEY]);
    let old = fixture.id("HEAD");
    fixture.overfill_for(&old);
    git(
        &fixture.code,
        &["commit", "-q", "--allow-empty", "-m", "later"],
    );
    let ledger = git_with(&fixture.store(), &["rev-parse", LEDGER_REF], b"");
    let error = format!(
        "The tree of {ledger} is larger than the limit of 536870912, so it was not read. Run 'gitregister doctor' to check the register."
    );
    let diagnostic = format!("gitregister: {error}\n");
    assert_eq!(fixture.refused(&["log"]), diagnostic);
    let ran = fixture.run(&["log", "--json"]);
    assert_eq!(ran.status, 2);
    assert_eq!(ran.err, diagnostic);
    assert_eq!(ran.out, format!("{{\"error\":\"{error}\"}}\n"));

    // The newer commit really has no sessions. Its range needs none of the oversized links.
    let head = fixture.id("HEAD");
    let range = "HEAD~1..HEAD";
    assert_eq!(
        fixture.ok(&["log", range]),
        format!("{}  {:22}  later\n", &head[..12], "-")
    );
    let ran = fixture.run(&["log", "--json", range]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let json = ran.json();
    let commits = json.get("commits").unwrap().as_array().unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].get("id").unwrap().as_str(), Some(head.as_str()));
    assert_eq!(commits[0].get("subject").unwrap().as_str(), Some("later"));
    assert_eq!(commits[0].get("sessions"), Some(&Json::Array(vec![])));
    assert_eq!(json.get("hasMore"), Some(&Json::Bool(false)));
    assert_eq!(json.get("mayBeIncomplete"), Some(&Json::Bool(false)));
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
        "The register is too large for its links to be read, so commits are not counted and sessions that only a link names are not listed. How many sessions one started is not counted either. 'gitregister sessions <range>' answers for the commits of a range."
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
        assert!(!out.contains(UNREAD), "{out}");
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

// REQ-LINK-009, REQ-QUERY-005, REQ-NFR-007, ARCHITECTURE section 7.5: without the links nobody can tell that the start of an
// ID names one session only. The one that is captured and the one that is only linked have the same first eight digits, and
// the start may not name the captured one.
#[test]
fn the_start_of_an_id_names_nothing_in_a_register_over_the_limits() {
    let ([captured, linked], start) = two_alike();
    let fixture = Fixture::with_store("sha1");
    fixture.record(captured.as_str(), "A prompt", 1);
    fixture.ok(&["link", "HEAD", linked.as_str()]);
    fixture.overfill();
    let id = captured.id().as_str();
    let all_but_one = &id[..63];
    // A start that fits nothing captured gets the same advice, without a session that fits.
    let (nothing, of_the_linked) = ("0123456789", &linked.id().as_str()[..63]);
    for (name, fits) in [
        (start.as_str(), true),
        (&start.to_ascii_uppercase(), true),
        (all_but_one, true),
        (of_the_linked, false),
        (nothing, false),
    ] {
        for arguments in [
            &["unlink", "HEAD", name][..],
            &["link", "HEAD~1", name],
            &["transcript", name],
            &["transcript", name, "--format", "html"],
        ] {
            let refs = fixture.refs();
            let mut expected = format!(
                "gitregister: '{}' is only the start of a session ID, and the register is too large for its links to be read: a session that only a link names may have the same start. Give the key of the session, such as my-agent:run_42, or the whole ID of 64 digits of one that was captured or purged.",
                name.to_ascii_lowercase()
            );
            if fits {
                expected += &format!(
                    " Captured or purged with this start: {} ({}).",
                    captured.as_str(),
                    &id[..12]
                );
            }
            assert_eq!(fixture.refused(arguments), expected + "\n");
            assert_eq!(fixture.refs(), refs, "{arguments:?}");
        }
    }

    // The whole ID of the captured one names it, and a key names its session, whatever the links say.
    for (name, result) in [(id, "linked"), (captured.as_str(), "already linked")] {
        assert!(fixture.ok(&["transcript", name]).contains("A prompt"));
        let out = fixture.ok(&["link", "HEAD~1", name]);
        let start_of_line = format!("{result}  {}  to ", captured.as_str());
        assert!(out.starts_with(&start_of_line), "{out}");
    }
    let out = fixture.ok(&["unlink", "HEAD~1", id]);
    let start_of_line = format!("withdrawn  {}  from ", captured.as_str());
    assert!(out.starts_with(&start_of_line), "{out}");
    let out = fixture.ok(&["unlink", "HEAD", linked.as_str()]);
    let start_of_line = format!("withdrawn  {}  from ", linked.as_str());
    assert!(out.starts_with(&start_of_line), "{out}");
    let ran = fixture.run(&["transcript", linked.as_str()]);
    assert!(
        ran.status == 2 && ran.err.contains("never captured"),
        "{ran:?}"
    );
}

// REQ-QUERY-010, REQ-NFR-007: the agent's own ID, whole or in part, may be that of a session that only a link names. Nobody
// sees that one, so the captured session is not taken for it.
#[test]
fn an_own_id_names_nothing_in_a_register_over_the_limits() {
    let fixture = Fixture::with_store("sha1");
    fixture.record("codex:run_4242", "A prompt", 1);
    fixture.ok(&["link", "HEAD", "my-agent:run_4242"]);
    fixture.overfill();
    let long = "0".repeat(65);
    for name in ["run_4242", "run_4242-x", &long] {
        for arguments in [
            &["unlink", "HEAD", name][..],
            &["link", "HEAD~1", name],
            &["transcript", name],
            &["private", name],
            &["allow", name],
        ] {
            let before = fixture.everything();
            let err = fixture.refused(arguments);
            assert!(
                err.contains("the register is too large for its links to be read")
                    && err.contains("Give the key of the session, such as my-agent:run_42"),
                "{err}"
            );
            assert_eq!(fixture.everything(), before, "{arguments:?}");
        }
    }
    let out = fixture.ok(&["transcript", "codex:run_4242"]);
    assert!(out.contains("A prompt"), "{out}");
}

// REQ-LINK-009, REQ-NFR-007: a whole ID that only an unread link may explain is not said to name nothing.
#[test]
fn a_whole_id_in_a_register_over_the_limits() {
    const PURGED: &str = "codex:purged";
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD", LINKED]);
    fixture.add(vec![tombstone(PURGED, None)]);
    fixture.overfill();
    let [linked, purged] = [LINKED, PURGED].map(|name| key(name).id().as_str().to_string());
    for command in [
        &["transcript", &linked][..],
        &["link", "HEAD", &linked],
        &["unlink", "HEAD", &linked],
    ] {
        let refs = fixture.refs();
        assert_eq!(
            fixture.refused(command),
            format!(
                "gitregister: no captured or purged session has the ID '{linked}', and the register is too large to look for it among the links. Give the key of the session, such as my-agent:run_42.\n"
            )
        );
        assert_eq!(fixture.refs(), refs);
    }
    let out = fixture.ok(&["link", "HEAD~1", &purged]);
    assert!(out.starts_with("linked  codex:purged  to "), "{out}");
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
